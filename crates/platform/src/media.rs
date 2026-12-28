//! The song that another program plays. Windows collects this from every player
//! that supports the media keys, and tells us when something changes.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bar_core::frame::Picture;
use bar_core::pill::{MediaRequest, Song};
use bar_core::state::Event;
use windows::Foundation::{DateTime, TimeSpan, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;

use crate::com::Com;
use crate::window::Notifier;
use crate::{log, picture};

enum Note {
    Ask(MediaRequest),
    /// Another program plays now.
    Session,
    /// Title or picture.
    Properties,
    /// Playing, paused, or another position.
    State,
}

pub struct Media(Sender<Note>);

/// Enough for the panel on a monitor with 200% scaling.
const COVER: u32 = 160;

impl Media {
    pub fn start(notifier: Notifier) -> Self {
        let (sender, notes) = channel();
        let own = sender.clone();
        thread::spawn(move || {
            if let Err(why) = run(&notes, &own, &notifier) {
                log::write(&format!("music: {why}"));
            }
        });
        Self(sender)
    }

    pub fn ask(&self, request: MediaRequest) {
        let _ = self.0.send(Note::Ask(request));
    }
}

/// The thread lives as long as the process.
fn run(notes: &Receiver<Note>, own: &Sender<Note>, notifier: &Notifier) -> crate::Result<()> {
    let _com = Com::start_free()?;
    let connect = || -> windows::core::Result<Manager> {
        let manager = Manager::RequestAsync()?.join()?;
        let tell = own.clone();
        manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(Note::Session);
            Ok(())
        }))?;
        Ok(manager)
    };
    let manager = connect().map_err(|e| e.to_string())?;
    let mut session = attach(&manager, own);
    show(session.as_ref(), true, notifier);
    while let Ok(first) = notes.recv() {
        // Players often send several changes at once.
        if !matches!(first, Note::Ask(_)) {
            thread::sleep(Duration::from_millis(80));
        }
        let (mut changed, mut with_cover) = (false, false);
        for note in std::iter::once(first).chain(notes.try_iter()) {
            match note {
                Note::Ask(request) => {
                    if let Some(Err(e)) = session.as_ref().map(|s| carry_out(s, request)) {
                        log::write(&format!("music, {request:?}: {e}"));
                    }
                }
                Note::Session => {
                    session = attach(&manager, own);
                    (changed, with_cover) = (true, true);
                }
                Note::Properties => (changed, with_cover) = (true, true),
                Note::State => changed = true,
            }
        }
        if changed {
            show(session.as_ref(), with_cover, notifier);
        }
    }
    Ok(())
}

/// The session's events end with the session object.
fn attach(manager: &Manager, own: &Sender<Note>) -> Option<Session> {
    let session = manager.GetCurrentSession().ok()?;
    let listen = || -> windows::core::Result<()> {
        let tell = own.clone();
        session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(Note::Properties);
            Ok(())
        }))?;
        let tell = own.clone();
        session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(Note::State);
            Ok(())
        }))?;
        let tell = own.clone();
        session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(Note::State);
            Ok(())
        }))?;
        Ok(())
    };
    if let Err(e) = listen() {
        log::write(&format!("listening to the player: {e}"));
    }
    Some(session)
}

fn carry_out(session: &Session, request: MediaRequest) -> windows::core::Result<()> {
    match request {
        MediaRequest::PlayPause => session.TryTogglePlayPauseAsync()?,
        MediaRequest::Next => session.TrySkipNextAsync()?,
        MediaRequest::Previous => session.TrySkipPreviousAsync()?,
        MediaRequest::Seek(seconds) => {
            let start = session.GetTimelineProperties()?.StartTime()?.duration;
            session.TryChangePlaybackPositionAsync(start + (f64::from(seconds) * 1e7) as i64)?
        }
    };
    Ok(())
}

fn show(session: Option<&Session>, with_cover: bool, notifier: &Notifier) {
    let song = session.and_then(|s| read(s).ok());
    let has_song = song.is_some();
    notifier.send(Event::Song(song));
    if with_cover && has_song {
        notifier.send(Event::Cover(session.and_then(|s| cover(s).ok())));
    }
}

fn read(session: &Session) -> windows::core::Result<Song> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let timeline = session.GetTimelineProperties()?;
    let seconds = |t: TimeSpan| t.duration as f32 / 1e7;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let start = seconds(timeline.StartTime()?);
    let mut position = seconds(timeline.Position()?) - start;
    if playing {
        position += age(timeline.LastUpdatedTime()?);
    }
    Ok(Song {
        title: properties.Title()?.to_string_lossy(),
        artist: properties.Artist()?.to_string_lossy(),
        playing,
        can_skip: controls.IsNextEnabled()?,
        can_go_back: controls.IsPreviousEnabled()?,
        can_seek: controls.IsPlaybackPositionEnabled()?,
        position,
        length: seconds(timeline.EndTime()?) - start,
    })
}

/// Seconds since then. A player that never says when gives year 1601, and for
/// that the answer is 0.
fn age(then: DateTime) -> f32 {
    /// From 1601 to 1970, in units of 100 nanoseconds.
    const EPOCH: i64 = 116_444_736_000_000_000;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let passed = now.as_nanos() as i64 / 100 + EPOCH - then.universal_time;
    let seconds = passed as f32 / 1e7;
    if (0.0..86_400.0).contains(&seconds) { seconds } else { 0.0 }
}

fn cover(session: &Session) -> windows::core::Result<Picture> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
    // SAFETY: the stream is alive, and COM runs on this thread.
    let stream: IStream = unsafe { CreateStreamOverRandomAccessStream(&stream) }?;
    picture::read_filling(&stream, COVER, COVER)
}
