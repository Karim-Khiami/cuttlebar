//! The island in the middle: the song, the volume and the timer. A click opens
//! a panel with the player, the volume and a timer.

use crate::canvas::{Canvas, Hit};
use crate::color::Palette;
use crate::frame::{Align, Content, ImageId, Measure, Node, NodeId};
use crate::glyph::Glyph;
use crate::layout::DipRect;
use crate::state::Command;
use crate::style::Style;

/// What another program plays, as Windows tells it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_skip: bool,
    pub can_go_back: bool,
    pub can_seek: bool,
    /// Both in seconds. The length is 0 for a live stream.
    pub position: f32,
    pub length: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    /// From 0 to 1.
    pub level: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaRequest {
    PlayPause,
    Next,
    Previous,
    /// Seconds from the start.
    Seek(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SoundRequest {
    Volume(f32),
    Mute(bool),
    /// Say which apps play sound, until told to stop.
    WatchApps(bool),
    /// For one app, by the path of its program.
    AppVolume(String, f32),
    AppMute(String, bool),
    /// Louder or quieter by a part of the whole, for an app that can have several
    /// programs. The answer is `Event::AppVolume`.
    Turn {
        app: u64,
        programs: Vec<String>,
        by: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Timer {
    #[default]
    Off,
    /// The time in milliseconds when it ends.
    Runs(u64),
    /// Milliseconds that are left.
    Paused(u64),
    Done,
}

/// How busy the PC is. Rounded, so that small changes draw nothing new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Load {
    /// In percent.
    pub processor: u8,
    pub memory: u8,
    /// Bytes per second that come in.
    pub down: u64,
}

/// What the island shows right now.
#[derive(Debug, Clone, PartialEq)]
pub enum Face {
    Idle,
    Song { title: String, artist: String, playing: bool, cover: Option<ImageId> },
    Timer { left: String, paused: bool },
    Done,
    Load { processor: u8, memory: u8 },
}

#[derive(Default)]
pub struct Pill {
    song: Option<Song>,
    /// When `song` was read, in milliseconds.
    read: u64,
    cover: Option<ImageId>,
    volume: Option<Volume>,
    /// Seconds for which the island still shows the volume.
    flash: u32,
    timer: Timer,
    /// Where the pointer holds the song's position, from 0 to 1.
    seeking: Option<f32>,
    load: Option<Load>,
    /// The island shows the load while there is nothing else.
    pub shows_load: bool,
}

/// Width and height of the panel.
pub const PANEL: (f32, f32) = (340.0, 272.0);
const MINUTES: [u32; 4] = [5, 15, 25, 50];

impl Pill {
    pub fn set_song(&mut self, song: Option<Song>, now: u64) {
        if song.is_none() {
            self.cover = None;
        }
        (self.song, self.read) = (song, now);
    }

    /// Returns the picture that is no longer needed.
    pub fn set_cover(&mut self, cover: Option<ImageId>) -> Option<ImageId> {
        std::mem::replace(&mut self.cover, cover)
    }

    /// `flash` shows it for a moment in the island.
    pub fn set_volume(&mut self, volume: Volume, flash: bool) {
        self.volume = Some(volume);
        if flash {
            self.flash = 2;
        }
    }

    pub fn opened(&mut self) {
        (self.flash, self.seeking) = (0, None);
        self.quiet();
    }

    /// An older timer ends without a sound.
    pub fn start_timer(&mut self, seconds: u32, now: u64) {
        self.timer = Timer::Runs(now + u64::from(seconds) * 1000);
    }

    pub fn has_timer(&self) -> bool {
        self.timer != Timer::Off
    }

    /// Ends "Time's up". True if there was something to end.
    pub fn quiet(&mut self) -> bool {
        let done = self.timer == Timer::Done;
        if done {
            self.timer = Timer::Off;
        }
        done
    }

    /// Does something change every second?
    pub fn ticks(&self, open: bool) -> bool {
        self.flash > 0
            || matches!(self.timer, Timer::Runs(_))
            || open && self.song.as_ref().is_some_and(|s| s.playing && s.length > 0.0)
    }

    pub fn second(&mut self, now: u64) -> Vec<Command> {
        self.flash = self.flash.saturating_sub(1);
        match self.timer {
            Timer::Runs(end) if now >= end => {
                self.timer = Timer::Done;
                vec![Command::Chime]
            }
            _ => vec![],
        }
    }

    fn position(&self, now: u64) -> f32 {
        let Some(song) = &self.song else { return 0.0 };
        let passed = if song.playing { now.saturating_sub(self.read) as f32 / 1000.0 } else { 0.0 };
        (song.position + passed).clamp(0.0, song.length.max(0.0))
    }

    fn time_left(&self, now: u64) -> Option<String> {
        let left = match self.timer {
            Timer::Runs(end) => end.saturating_sub(now),
            Timer::Paused(left) => left,
            Timer::Off | Timer::Done => return None,
        };
        Some(minutes(left.div_ceil(1000)))
    }

    pub fn face(&self, now: u64) -> Face {
        if self.timer == Timer::Done {
            return Face::Done;
        }
        if let Some(left) = self.time_left(now) {
            return Face::Timer { left, paused: matches!(self.timer, Timer::Paused(_)) };
        }
        match &self.song {
            Some(song) if !song.title.is_empty() => Face::Song {
                title: song.title.clone(),
                artist: song.artist.clone(),
                playing: song.playing,
                cover: self.cover,
            },
            _ => match self.load.filter(|_| self.shows_load) {
                Some(Load { processor, memory, .. }) => Face::Load { processor, memory },
                None => Face::Idle,
            },
        }
    }

    pub fn set_load(&mut self, load: Load) {
        self.load = Some(load);
    }

    /// The load is on the screen. `open` is about the panel.
    pub fn needs_load(&self, open: bool) -> bool {
        let empty = self.song.as_ref().is_none_or(|s| s.title.is_empty());
        open || self.shows_load && empty && self.timer == Timer::Off
    }

    /// The volume takes the place of the face for a moment, in the same width.
    /// So the icons next to it stay where they are.
    pub fn flashing(&self) -> Option<Volume> {
        self.volume.filter(|_| self.flash > 0)
    }

    pub fn act(&mut self, hit: &Hit, now: u64) -> Vec<Command> {
        match hit {
            Hit::PlayPause => vec![Command::Media(MediaRequest::PlayPause)],
            Hit::NextSong => vec![Command::Media(MediaRequest::Next)],
            Hit::PreviousSong => vec![Command::Media(MediaRequest::Previous)],
            Hit::Position => match (self.seeking.take(), &mut self.song) {
                (Some(part), Some(song)) => {
                    song.position = part * song.length;
                    self.read = now;
                    vec![Command::Media(MediaRequest::Seek(song.position))]
                }
                _ => vec![],
            },
            Hit::Mute => match &mut self.volume {
                Some(volume) => {
                    volume.muted = !volume.muted;
                    vec![Command::Sound(SoundRequest::Mute(volume.muted))]
                }
                None => vec![],
            },
            Hit::StartTimer(minutes) => {
                self.start_timer(minutes * 60, now);
                vec![]
            }
            Hit::PauseTimer => {
                self.timer = match self.timer {
                    Timer::Runs(end) => Timer::Paused(end.saturating_sub(now)),
                    Timer::Paused(left) => Timer::Runs(now + left),
                    other => other,
                };
                vec![]
            }
            Hit::StopTimer => {
                self.timer = Timer::Off;
                vec![]
            }
            _ => vec![],
        }
    }

    /// The pointer moved with the button down. `value` goes from 0 to 1.
    pub fn slide(&mut self, hit: &Hit, value: f32) -> Vec<Command> {
        match (hit, &mut self.volume) {
            (Hit::Volume, Some(volume)) => {
                let level = (value * 100.0).round() / 100.0;
                if volume.level == level && !volume.muted {
                    return vec![];
                }
                let was_muted = std::mem::replace(&mut volume.muted, false);
                volume.level = level;
                let mut commands = vec![Command::Sound(SoundRequest::Volume(level))];
                if was_muted {
                    commands.push(Command::Sound(SoundRequest::Mute(false)));
                }
                commands
            }
            (Hit::Position, _) => {
                self.seeking = Some(value);
                vec![]
            }
            _ => vec![],
        }
    }

    /// The wheel over the pill changes the volume, two percent per notch.
    pub fn turn(&mut self, turns: f32) -> Vec<Command> {
        let Some(volume) = self.volume else { return vec![] };
        self.flash = 2;
        let level = if volume.muted { 0.0 } else { volume.level };
        self.slide(&Hit::Volume, (level + turns * 0.02).clamp(0.0, 1.0))
    }

    pub fn volume(&self) -> Option<Volume> {
        self.volume
    }

    pub fn panel(&self, canvas: &mut Canvas, now: u64) {
        self.player(canvas, now);
        self.volume_row(canvas);
        self.load_row(canvas);
        self.timer_row(canvas, now);
    }

    fn load_row(&self, canvas: &mut Canvas) {
        let palette = canvas.palette;
        let sign = canvas.at(22.0, 191.0, 18.0, 18.0);
        canvas.glyph("load", sign, Glyph::Chart, palette.muted);
        let load = self.load.unwrap_or_default();
        let parts = [
            (56.0, 76.0, format!("CPU {}%", load.processor)),
            (132.0, 96.0, format!("Memory {}%", load.memory)),
            (228.0, 92.0, format!("↓ {}", speed(load.down))),
        ];
        for (index, (x, width, text)) in parts.into_iter().enumerate() {
            let place = canvas.at(x, 190.0, width, 20.0);
            let id = ("load", index);
            canvas.text(id, place, &text, 11.5, false, Align::Left, palette.muted);
        }
    }

    fn player(&self, canvas: &mut Canvas, now: u64) {
        let palette = canvas.palette;
        let picture = canvas.at(20.0, 20.0, 76.0, 76.0);
        match self.cover {
            Some(image) => canvas.cover("cover", picture, image, 16.0),
            None => {
                canvas.fill("no cover", picture, 16.0, palette.lift);
                canvas.glyph("wave", picture.centered(34.0, 34.0), Glyph::Wave, palette.muted);
            }
        }
        let nothing = Song { title: "Nothing is playing".into(), ..Default::default() };
        let song = self.song.as_ref().unwrap_or(&nothing);
        let left = Align::Left;
        let title = canvas.at(110.0, 24.0, PLAYER - 90.0, 24.0);
        canvas.text(("title", &song.title), title, &song.title, 15.0, true, left, palette.text);
        let artist = canvas.at(110.0, 47.0, PLAYER - 90.0, 20.0);
        let known = !song.artist.is_empty();
        if known {
            let id = ("artist", &song.artist);
            canvas.text(id, artist, &song.artist, 13.0, false, left, palette.muted);
        }

        let has_song = self.song.is_some();
        let button = |canvas: &Canvas, x: f32| canvas.at(110.0 + x, 68.0, 32.0, 32.0);
        let previous = button(canvas, -6.0);
        canvas.button(Hit::PreviousSong, previous, Glyph::Previous, song.can_go_back);
        let play = if song.playing { Glyph::Pause } else { Glyph::Play };
        let middle = button(canvas, 32.0);
        canvas.button(Hit::PlayPause, middle, play, has_song);
        let next = button(canvas, 70.0);
        canvas.button(Hit::NextSong, next, Glyph::Next, song.can_skip);

        let part = if song.length > 0.0 { self.position(now) / song.length } else { 0.0 };
        let part = self.seeking.unwrap_or(part);
        let line = canvas.at(20.0, 108.0, PLAYER, 16.0);
        canvas.slider(Hit::Position, line, part, song.can_seek && song.length > 0.0);
        if song.length > 0.0 {
            let place = canvas.at(20.0, 124.0, PLAYER, 16.0);
            let at = minutes((part * song.length) as u64);
            canvas.text("at", place, &at, 11.0, false, left, palette.muted);
            let length = minutes(song.length as u64);
            canvas.text("length", place, &length, 11.0, false, Align::Right, palette.muted);
        }
    }

    fn volume_row(&self, canvas: &mut Canvas) {
        let volume = self.volume.unwrap_or(Volume { level: 0.0, muted: true });
        let glyph = speaker(volume);
        let known = self.volume.is_some();
        let button = canvas.at(14.0, 152.0, 34.0, 34.0);
        canvas.button(Hit::Mute, button, glyph, known);
        let line = canvas.at(56.0, 160.0, PLAYER - 76.0, 18.0);
        let level = if volume.muted { 0.0 } else { volume.level };
        canvas.slider(Hit::Volume, line, level, known);
        let place = canvas.at(PLAYER - 16.0, 159.0, 36.0, 20.0);
        let percent = format!("{:.0}", volume.level * 100.0);
        let color = canvas.palette.muted;
        canvas.text("percent", place, &percent, 12.0, false, Align::Right, color);
    }

    fn timer_row(&self, canvas: &mut Canvas, now: u64) {
        let palette = canvas.palette;
        let sign = canvas.at(20.5, 226.0, 21.0, 21.0);
        canvas.glyph("timer", sign, Glyph::Timer, palette.muted);
        if let Some(left) = self.time_left(now) {
            let place = canvas.at(54.0, 216.0, 130.0, 40.0);
            canvas.text("left", place, &left, 26.0, true, Align::Left, palette.text);
            let paused = matches!(self.timer, Timer::Paused(_));
            let glyph = if paused { Glyph::Play } else { Glyph::Pause };
            let pause = canvas.at(PLAYER - 60.0, 218.0, 36.0, 36.0);
            canvas.button(Hit::PauseTimer, pause, glyph, true);
            let stop = canvas.at(PLAYER - 18.0, 218.0, 36.0, 36.0);
            canvas.button(Hit::StopTimer, stop, Glyph::Cross, true);
            return;
        }
        let width = (PLAYER - 36.0 - 3.0 * 8.0) / MINUTES.len() as f32;
        for (index, count) in MINUTES.into_iter().enumerate() {
            let x = 56.0 + index as f32 * (width + 8.0);
            let chip = canvas.at(x, 220.0, width, 32.0);
            canvas.chip(Hit::StartTimer(count), chip, &format!("{count} min"), false);
        }
    }
}

/// Width of the lines inside the panel.
const PLAYER: f32 = 300.0;

pub fn speaker(volume: Volume) -> Glyph {
    if volume.muted || volume.level == 0.0 { Glyph::SpeakerOff } else { Glyph::Speaker }
}

/// `4:07`, or `1:02:30` from an hour on.
fn minutes(seconds: u64) -> String {
    let (hours, rest) = (seconds / 3600, seconds % 3600);
    match hours {
        0 => format!("{}:{:02}", rest / 60, rest % 60),
        _ => format!("{hours}:{:02}:{:02}", rest / 60, rest % 60),
    }
}

fn speed(bytes: u64) -> String {
    match bytes {
        0..1_000 => "0 KB/s".into(),
        1_000..1_000_000 => format!("{} KB/s", bytes / 1_000),
        _ => format!("{:.1} MB/s", bytes as f64 / 1e6),
    }
}

impl Face {
    pub fn width(&self, style: &Style, measure: &dyn Measure) -> f32 {
        let height = style.height;
        let most = height * 3.0;
        let text = match self {
            Self::Idle => return (height * 1.6).ceil(),
            Self::Song { title, artist, .. } => {
                let title = measure.width(title, style.text, true);
                let below = if style.is_tall() { artist.as_str() } else { "" };
                title.max(measure.width(below, style.text - 1.5, false)).min(most) + height * 0.1
            }
            // The same width for all digits, so the bar doesn't move each second.
            Self::Timer { left, .. } => {
                let widest: String =
                    left.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
                measure.width(&widest, style.text + 1.5, true)
            }
            Self::Done => measure.width(DONE, style.text, true),
            // Always the same width, also for a busy PC.
            Self::Load { .. } => measure.width("CPU 100%", style.text, true) + height * 0.25,
        };
        (text + height * 1.25).ceil()
    }

    pub fn nodes(&self, rect: DipRect, style: &Style, palette: &Palette, out: &mut Vec<Node>) {
        let size = rect.height * 0.64;
        let edge = (rect.height - size) / 2.0;
        let sign = DipRect::new(rect.x + edge, rect.y + edge, size, size);
        let left = sign.x + size + rect.height * 0.17;
        let text = DipRect::new(left, rect.y, rect.x + rect.width - left - edge, rect.height);
        let mut add = |id: &str, rect, content| {
            out.push(Node::new(NodeId::of(("pill", id)), rect, content));
        };
        let glyph = |glyph, color| Content::Glyph { glyph, color };
        let line = |text: &str, larger: f32, bold, color| Content::Text {
            text: text.into(),
            size: style.text + larger,
            bold,
            align: Align::Left,
            color,
        };
        match self {
            Self::Idle => {
                let place = rect.centered(size * 0.8, size * 0.8);
                add("idle", place, glyph(Glyph::Wave, palette.muted));
            }
            Self::Song { title, artist, playing, cover } => {
                match cover {
                    Some(image) => {
                        add("cover", sign, Content::Cover { image: *image, radius: size / 2.0 });
                    }
                    None => {
                        let back = Content::Fill { radius: size / 2.0, color: palette.lift };
                        add("no cover", sign, back);
                        let place = sign.centered(size * 0.6, size * 0.6);
                        add("wave", place, glyph(Glyph::Wave, palette.text));
                    }
                }
                let color = if *playing { palette.text } else { palette.muted };
                if style.is_tall() && !artist.is_empty() {
                    let height = style.text * 1.35;
                    let top = text.y + text.height / 2.0 - height;
                    let upper = DipRect { y: top, height, ..text };
                    let lower = DipRect { y: top + height, height, ..text };
                    add("title", upper, line(title, 0.0, true, color));
                    add("artist", lower, line(artist, -1.5, false, palette.muted));
                } else {
                    add("title", text, line(title, 0.0, true, color));
                }
            }
            Self::Timer { left, paused } => {
                let place = sign.centered(size * 0.68, size * 0.68);
                add("timer", place, glyph(Glyph::Timer, palette.accent));
                let color = if *paused { palette.muted } else { palette.text };
                add("left", text, line(left, 1.5, true, color));
            }
            Self::Load { processor, memory } => {
                let place = sign.centered(size * 0.6, size * 0.6);
                add("chart", place, glyph(Glyph::Chart, palette.accent));
                let (upper, lower) = (format!("CPU {processor}%"), format!("Memory {memory}%"));
                if style.is_tall() {
                    let height = style.text * 1.35;
                    let top = text.y + text.height / 2.0 - height;
                    let above = DipRect { y: top, height, ..text };
                    let below = DipRect { y: top + height, height, ..text };
                    add("processor", above, line(&upper, 0.0, true, palette.text));
                    add("memory", below, line(&lower, -1.5, false, palette.muted));
                } else {
                    add("processor", text, line(&upper, 0.0, true, palette.text));
                }
            }
            Self::Done => {
                let place = sign.centered(size * 0.68, size * 0.68);
                add("bell", place, glyph(Glyph::Bell, palette.accent));
                add("done", text, line(DONE, 0.0, true, palette.text));
            }
        }
    }
}

const DONE: &str = "Time's up";

impl Volume {
    /// In the island, as wide as it happens to be.
    pub fn nodes(&self, rect: DipRect, palette: &Palette, out: &mut Vec<Node>) {
        let size = rect.height * 0.44;
        let edge = rect.height * 0.28;
        let mut add = |id: &str, rect, content| {
            out.push(Node::new(NodeId::of(("pill volume", id)), rect, content));
        };
        let place = DipRect::new(rect.x + edge, rect.y, size, rect.height).centered(size, size);
        add("speaker", place, Content::Glyph { glyph: speaker(*self), color: palette.text });
        let left = place.x + size + rect.height * 0.12;
        let room = DipRect::new(left, rect.y, rect.x + rect.width - left - edge, rect.height);
        let line = room.centered(room.width, 5.0);
        add("line", line, Content::Fill { radius: 2.5, color: palette.text.alpha(0.18) });
        let level = if self.muted { 0.0 } else { self.level };
        let width = (line.width * level.clamp(0.0, 1.0)).max(5.0);
        let done = Content::Fill { radius: 2.5, color: palette.accent };
        add("level", DipRect { width, ..line }, done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Touch;
    use crate::frame::Estimate;

    fn song(playing: bool) -> Song {
        Song {
            title: "A long evening by the sea".into(),
            artist: "Nobody".into(),
            playing,
            can_skip: true,
            can_go_back: true,
            can_seek: true,
            position: 30.0,
            length: 200.0,
        }
    }

    fn with_panel(pill: &Pill, touch: Touch, now: u64, check: impl Fn(&Canvas)) {
        let palette = Palette::sample(true);
        let rect = DipRect::new(100.0, 100.0, PANEL.0, PANEL.1);
        let mut canvas = Canvas::new("pill", rect, None, &palette, &Estimate, touch);
        pill.panel(&mut canvas, now);
        check(&canvas);
    }

    #[test]
    fn the_position_moves_only_while_it_plays() {
        let mut pill = Pill::default();
        pill.set_song(Some(song(true)), 1000);
        assert_eq!(pill.position(11_000), 40.0);
        assert_eq!(pill.position(900_000), 200.0);
        pill.set_song(Some(song(false)), 1000);
        assert_eq!(pill.position(11_000), 30.0);
        assert!(!pill.ticks(true));
    }

    #[test]
    fn a_timer_can_pause_and_ends_with_a_sound() {
        let mut pill = Pill::default();
        assert_eq!(pill.face(0), Face::Idle);
        pill.act(&Hit::StartTimer(5), 1000);
        assert!(pill.ticks(false));
        assert_eq!(pill.time_left(61_000).as_deref(), Some("4:00"));
        pill.act(&Hit::PauseTimer, 61_000);
        assert!(!pill.ticks(false));
        assert_eq!(pill.time_left(999_000).as_deref(), Some("4:00"));
        pill.act(&Hit::PauseTimer, 100_000);
        assert_eq!(pill.second(339_999), vec![]);
        assert_eq!(pill.second(340_000), vec![Command::Chime]);
        assert_eq!(pill.face(0), Face::Done);
        assert_eq!(pill.second(341_000), vec![]);
        assert!(pill.quiet() && !pill.quiet());
    }

    #[test]
    fn the_volume_is_shown_for_two_seconds() {
        let mut pill = Pill::default();
        pill.set_volume(Volume { level: 0.3, muted: false }, false);
        assert_eq!(pill.flashing(), None);
        pill.set_volume(Volume { level: 0.4, muted: false }, true);
        assert!(pill.flashing().is_some() && pill.ticks(false));
        pill.second(0);
        pill.second(0);
        assert!(pill.flashing().is_none() && !pill.ticks(false));
    }

    #[test]
    fn sliding_the_volume_also_ends_mute() {
        let mut pill = Pill::default();
        assert_eq!(pill.slide(&Hit::Volume, 0.5), vec![]);
        pill.set_volume(Volume { level: 0.3, muted: true }, false);
        let commands = pill.slide(&Hit::Volume, 0.504);
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0], Command::Sound(SoundRequest::Volume(0.5)));
        assert_eq!(pill.slide(&Hit::Volume, 0.5), vec![]);
    }

    #[test]
    fn a_song_is_only_moved_when_the_button_is_released() {
        let mut pill = Pill::default();
        pill.set_song(Some(song(false)), 0);
        assert_eq!(pill.slide(&Hit::Position, 0.5), vec![]);
        let commands = pill.act(&Hit::Position, 0);
        assert_eq!(commands, vec![Command::Media(MediaRequest::Seek(100.0))]);
        assert_eq!(pill.position(0), 100.0);
    }

    #[test]
    fn the_panel_fits_and_its_ids_are_unique() {
        let mut pill = Pill::default();
        for step in 0..3 {
            match step {
                1 => {
                    pill.set_song(Some(song(true)), 0);
                    pill.set_volume(Volume { level: 1.0, muted: false }, false);
                }
                2 => drop(pill.act(&Hit::StartTimer(50), 0)),
                _ => {}
            }
            let touch = Touch { over: Some(Hit::Volume), held: None };
            with_panel(&pill, touch, 5000, |canvas| {
                let mut ids: Vec<_> = canvas.nodes.iter().map(|n| n.id).collect();
                ids.sort();
                ids.dedup();
                assert_eq!(ids.len(), canvas.nodes.len());
                for node in &canvas.nodes {
                    let (r, all) = (node.rect, canvas.rect);
                    assert!(r.x >= all.x && r.x + r.width <= all.x + all.width + 0.01, "{node:?}");
                    assert!(r.y >= all.y && r.y + r.height <= all.y + all.height, "{node:?}");
                }
            });
        }
    }

    #[test]
    fn a_slider_gives_its_value_and_buttons_without_a_song_do_nothing() {
        let mut pill = Pill::default();
        with_panel(&pill, Touch::default(), 0, |canvas| {
            assert!(canvas.value_at(&Hit::Volume, 0.0).is_none());
            assert!(canvas.hit_at(100.0 + 160.0, 100.0 + 84.0).is_none());
        });
        pill.set_song(Some(song(true)), 0);
        pill.set_volume(Volume { level: 1.0, muted: false }, false);
        with_panel(&pill, Touch::default(), 0, |canvas| {
            assert_eq!(canvas.value_at(&Hit::Volume, 0.0), Some(0.0));
            assert_eq!(canvas.value_at(&Hit::Volume, 9000.0), Some(1.0));
            assert_eq!(canvas.hit_at(100.0 + 158.0, 100.0 + 84.0), Some(&Hit::PlayPause));
        });
    }

    #[test]
    fn the_load_is_read_only_while_it_is_shown() {
        let mut pill = Pill::default();
        assert!(!pill.needs_load(false) && pill.needs_load(true));
        pill.shows_load = true;
        assert!(pill.needs_load(false));
        pill.set_load(Load { processor: 7, memory: 41, ..Default::default() });
        assert_eq!(pill.face(0), Face::Load { processor: 7, memory: 41 });
        pill.set_song(Some(song(true)), 0);
        assert!(!pill.needs_load(false));
        assert_eq!((speed(999).as_str(), speed(2_340_000).as_str()), ("0 KB/s", "2.3 MB/s"));
    }

    #[test]
    fn times_are_written_like_a_clock() {
        assert_eq!((minutes(7).as_str(), minutes(247).as_str()), ("0:07", "4:07"));
        assert_eq!(minutes(3750), "1:02:30");
    }
}
