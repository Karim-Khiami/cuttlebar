//! The themes. Like a style, a theme is only data: a few colors, from which
//! `Palette` works out all others.

use serde::{Deserialize, Serialize};

use crate::color::{Color, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Dark or light, as Windows is.
    #[default]
    Auto,
    Dark,
    Light,
    Midnight,
    Aurora,
    Ember,
    Blossom,
    Sand,
}

/// What a theme decides. The glass changes from `base` at its upper edge to
/// `low` at its lower one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    pub dark: bool,
    pub base: Color,
    pub low: Color,
    pub text: Color,
    /// `None` leaves the choice to the wallpaper.
    pub accent: Option<Color>,
    /// How much of what still shines through the glass is taken away, from 0 to 1.
    pub depth: f32,
}

const DARK: Colors = plain(true, 0x14181F, 0xF4F6FA);
const LIGHT: Colors = plain(false, 0xF6F8FA, 0x12161C);

const fn plain(dark: bool, base: u32, text: u32) -> Colors {
    let base = Color::rgb(base);
    Colors { dark, base, low: base, text: Color::rgb(text), accent: None, depth: 0.0 }
}

const fn own(dark: bool, depth: f32, [base, low, text, accent]: [u32; 4]) -> Colors {
    Colors {
        dark,
        base: Color::rgb(base),
        low: Color::rgb(low),
        text: Color::rgb(text),
        accent: Some(Color::rgb(accent)),
        depth,
    }
}

impl Theme {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::Dark,
        Self::Light,
        Self::Midnight,
        Self::Aurora,
        Self::Ember,
        Self::Blossom,
        Self::Sand,
    ];

    /// For people.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Midnight => "Midnight",
            Self::Aurora => "Aurora",
            Self::Ember => "Ember",
            Self::Blossom => "Blossom",
            Self::Sand => "Sand",
        }
    }

    /// For the settings file and the command line.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Midnight => "midnight",
            Self::Aurora => "aurora",
            Self::Ember => "ember",
            Self::Blossom => "blossom",
            Self::Sand => "sand",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The one after this, and after the last the first.
    pub fn next(self) -> Self {
        let place = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(place + 1) % Self::ALL.len()]
    }

    /// `dark` is what Auto means right now.
    pub const fn colors(self, dark: bool) -> Colors {
        match self {
            Self::Auto if dark => DARK,
            Self::Auto => LIGHT,
            Self::Dark => DARK,
            Self::Light => LIGHT,
            // Almost black, with a cold blue light.
            Self::Midnight => own(true, 0.6, [0x04060B, 0x0B1530, 0xEDF3FF, 0x74B8FF]),
            // Green light over a violet sky.
            Self::Aurora => own(true, 0.25, [0x052423, 0x1F1442, 0xFFFFFF, 0x62E8B4]),
            // Dark wood and a fire that is almost out.
            Self::Ember => own(true, 0.25, [0x1D1210, 0x35140C, 0xFFF6F0, 0xFF9C50]),
            // Cherry blossom.
            Self::Blossom => own(false, 0.25, [0xFFF0F4, 0xF1E3FA, 0x33141F, 0xB32F62]),
            // Dunes in the afternoon.
            Self::Sand => own(false, 0.25, [0xFCF5E8, 0xF2E0C5, 0x291D0E, 0x8F4A12]),
        }
    }

    /// `chosen` is the user's own accent color and beats the one of the theme.
    /// `wallpaper` is for themes without one.
    pub fn palette(self, dark: bool, chosen: Option<Color>, wallpaper: Color) -> Palette {
        let colors = self.colors(dark);
        Palette::of(&colors, chosen.or(colors.accent).unwrap_or(wallpaper))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::DEFAULT_ACCENT;
    use crate::style::{Corners, Haze, Marks, Style};

    fn all() -> impl Iterator<Item = (Theme, Palette)> {
        Theme::ALL.into_iter().flat_map(|theme| {
            [true, false].map(|dark| (theme, theme.palette(dark, None, DEFAULT_ACCENT)))
        })
    }

    #[test]
    fn the_file_and_the_code_use_the_same_names() {
        for theme in Theme::ALL {
            let written = toml::Value::try_from(theme).unwrap();
            assert_eq!(written.as_str(), Some(theme.key()));
            assert_eq!(Theme::parse(theme.key()), Some(theme));
        }
        assert_eq!(Theme::Sand.next(), Theme::Auto);
        assert_eq!(Theme::parse("Midnight "), None);
    }

    #[test]
    fn text_can_be_read_over_any_window_in_every_theme() {
        for (theme, palette) in all() {
            // The worst case is a white window under dark glass, and the reverse.
            let behind = Color::rgb(if palette.dark { 0xFFFFFF } else { 0x000000 });
            for haze in [Haze::Auto, Haze::Clear, Haze::Milky, Haze::Solid] {
                for name in Style::ALL {
                    let style = Style::get(name).with(Marks::Auto, Corners::Auto, haze);
                    for color in [palette.base, palette.low] {
                        let tint = palette.tint(style.tint);
                        let ratio = palette.text.contrast(color.alpha(tint).over(behind));
                        assert!(ratio >= 4.5, "{theme:?} {name:?} {haze:?}: {ratio}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_color_stands_out_at_both_edges_of_the_glass() {
        for (theme, p) in all() {
            for glass in [p.base, p.low] {
                let muted = p.muted.over(glass).contrast(glass);
                let (accent, warning) = (p.accent.contrast(glass), p.warning.contrast(glass));
                assert!(muted >= 4.5, "{theme:?} muted: {muted}");
                assert!(accent >= 4.4, "{theme:?} accent: {accent}");
                assert!(warning >= 4.4, "{theme:?} warning: {warning}");
            }
            assert!(p.on_accent.contrast(p.accent) >= 4.4, "{theme:?}");
        }
    }

    #[test]
    fn the_five_with_a_name_look_different() {
        let named = &Theme::ALL[3..];
        for (index, one) in named.iter().enumerate() {
            for other in &named[index + 1..] {
                let (a, b) = (one.colors(true), other.colors(true));
                let far = |a: Color, b: Color| {
                    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() > 0.15
                };
                let (a, b) = ((a.accent.unwrap(), a.low), (b.accent.unwrap(), b.low));
                assert!(far(a.0, b.0) && far(a.1, b.1), "{one:?} and {other:?}");
            }
        }
    }

    #[test]
    fn a_color_that_the_user_chose_beats_the_theme() {
        let blue = Color::rgb(0x4C8DFF);
        assert_eq!(Theme::Midnight.palette(true, Some(blue), DEFAULT_ACCENT).accent, blue);
        let own = Theme::Ember.palette(true, None, blue).accent;
        assert_eq!(own, Color::rgb(0xFF9C50));
        assert_eq!(Theme::Dark.palette(false, None, blue).accent, blue);
    }
}
