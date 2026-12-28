//! What a bar style is made of. A style is only data, so all of them share the
//! same layout and painting code.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StyleName {
    Tide,
    #[default]
    Pebble,
    Deck,
    Harbor,
    Shore,
    Buoys,
    Drift,
    Skiff,
}

impl StyleName {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tide => "Tide",
            Self::Pebble => "Pebble",
            Self::Deck => "Deck",
            Self::Harbor => "Harbor",
            Self::Shore => "Shore",
            Self::Buoys => "Buoys",
            Self::Drift => "Drift",
            Self::Skiff => "Skiff",
        }
    }

    /// For the settings file and the command line.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Tide => "tide",
            Self::Pebble => "pebble",
            Self::Deck => "deck",
            Self::Harbor => "harbor",
            Self::Shore => "shore",
            Self::Buoys => "buoys",
            Self::Drift => "drift",
            Self::Skiff => "skiff",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Style::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// Which parts of the bar have glass of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Start, the apps, the pill and the clock are apart.
    Islands,
    /// All of them share one island.
    Joined,
    /// One piece of glass from edge to edge.
    Full,
    /// Every app has an island of its own.
    Bubbles,
    /// The apps have none. They lie on the wallpaper.
    Free,
}

/// How the bar shows which apps are open and which one is in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A dot under open apps, a longer line under the active one.
    Line,
    /// Open apps sit on a round tile, the active one has a ring.
    Ring,
    /// The active app gets a wide tile with its name.
    Name,
    /// The active app is lit from above, open ones have a small light.
    Lamp,
}

/// The user's own choice for something that the style decides otherwise. Each
/// kind of choice has a first value that leaves it to the style.
macro_rules! choices {
    ($($(#[$doc:meta])* $name:ident { $($value:ident $key:literal $word:literal,)* })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            #[default]
            $($value,)*
        }

        impl $name {
            /// The value in the settings file and the word in the window.
            pub const WORDS: &'static [(&'static str, &'static str)] = &[$(($key, $word),)*];
        }
    )*};
}

choices! {
    /// How open apps are marked.
    Marks {
        Auto "auto" "Auto",
        Line "line" "Line",
        Ring "ring" "Ring",
        Lamp "lamp" "Lamp",
        Name "name" "Name",
    }
    Corners {
        Auto "auto" "Auto",
        Round "round" "Round",
        Soft "soft" "Soft",
        Sharp "sharp" "Sharp",
    }
    /// How much shines through the bar.
    Haze {
        Auto "auto" "Auto",
        Clear "clear" "Clear",
        Milky "milky" "Milky",
        Solid "solid" "Solid",
    }
    /// Where the bar is on the lower edge of the screen.
    Place {
        Center "center" "Center",
        Left "left" "Left",
        Right "right" "Right",
    }
    /// The sign on the Start button.
    Sign {
        Moon "moon" "Moon",
        Wave "wave" "Wave",
        Drop "drop" "Drop",
        Tiles "tiles" "Tiles",
    }
}

/// Sizes in dips at a scale of 100%.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub name: StyleName,
    pub form: Form,
    pub mark: Mark,
    pub place: Place,
    pub sign: Sign,
    pub height: f32,
    pub radius: f32,
    /// Between two islands.
    pub gap: f32,
    /// Between the bar and the edge of the screen.
    pub edge: f32,
    pub icon: f32,
    /// Width that one app takes.
    pub slot: f32,
    /// Inside an island, before the first and after the last slot.
    pub padding: f32,
    pub text: f32,
    /// How much of the glass is color. The rest is the blurred background.
    pub tint: f32,
    /// How much an icon grows under the pointer.
    pub growth: f32,
}

/// What most styles have in common.
const BASE: Style = Style {
    name: StyleName::Pebble,
    form: Form::Islands,
    mark: Mark::Ring,
    place: Place::Center,
    sign: Sign::Moon,
    height: 54.0,
    radius: 27.0,
    gap: 10.0,
    edge: 12.0,
    icon: 26.0,
    slot: 48.0,
    padding: 4.0,
    text: 13.0,
    tint: 0.72,
    growth: 0.18,
};

impl Style {
    pub const ALL: [StyleName; 8] = [
        StyleName::Tide,
        StyleName::Pebble,
        StyleName::Deck,
        StyleName::Harbor,
        StyleName::Shore,
        StyleName::Buoys,
        StyleName::Drift,
        StyleName::Skiff,
    ];

    pub const fn get(name: StyleName) -> Self {
        match name {
            // Large icons in soft islands.
            StyleName::Tide => Self {
                name,
                mark: Mark::Line,
                height: 62.0,
                radius: 21.0,
                gap: 8.0,
                edge: 10.0,
                icon: 40.0,
                slot: 52.0,
                padding: 7.0,
                tint: 0.62,
                growth: 0.24,
                ..BASE
            },
            StyleName::Pebble => BASE,
            // Flat, with names.
            StyleName::Deck => Self {
                name,
                mark: Mark::Name,
                height: 46.0,
                radius: 13.0,
                gap: 6.0,
                edge: 6.0,
                slot: 40.0,
                padding: 5.0,
                text: 12.5,
                tint: 0.86,
                growth: 0.12,
                ..BASE
            },
            // Everything lies in one place.
            StyleName::Harbor => Self {
                name,
                form: Form::Joined,
                mark: Mark::Lamp,
                height: 58.0,
                radius: 19.0,
                gap: 15.0,
                edge: 10.0,
                icon: 32.0,
                slot: 48.0,
                padding: 5.0,
                tint: 0.68,
                ..BASE
            },
            // The whole lower edge.
            StyleName::Shore => Self {
                name,
                form: Form::Full,
                mark: Mark::Lamp,
                height: 48.0,
                radius: 11.0,
                gap: 10.0,
                edge: 0.0,
                icon: 28.0,
                slot: 46.0,
                text: 12.5,
                tint: 0.78,
                growth: 0.12,
                ..BASE
            },
            // Every app floats by itself.
            StyleName::Buoys => Self {
                name,
                form: Form::Bubbles,
                height: 50.0,
                radius: 25.0,
                gap: 8.0,
                icon: 28.0,
                slot: 58.0,
                padding: 0.0,
                tint: 0.66,
                growth: 0.2,
                ..BASE
            },
            // Only icons.
            StyleName::Drift => Self {
                name,
                form: Form::Free,
                mark: Mark::Line,
                height: 56.0,
                radius: 28.0,
                gap: 12.0,
                edge: 9.0,
                icon: 40.0,
                slot: 54.0,
                padding: 0.0,
                tint: 0.7,
                growth: 0.24,
                ..BASE
            },
            // As small as it gets.
            StyleName::Skiff => Self {
                name,
                mark: Mark::Line,
                height: 38.0,
                radius: 13.0,
                gap: 6.0,
                edge: 5.0,
                icon: 22.0,
                slot: 35.0,
                text: 12.0,
                tint: 0.8,
                growth: 0.14,
                ..BASE
            },
        }
    }

    /// With what the user decided instead.
    pub fn with(self, marks: Marks, corners: Corners, haze: Haze) -> Self {
        let mark = match marks {
            Marks::Auto => self.mark,
            Marks::Line => Mark::Line,
            Marks::Ring => Mark::Ring,
            Marks::Lamp => Mark::Lamp,
            Marks::Name => Mark::Name,
        };
        let radius = match corners {
            Corners::Auto => self.radius,
            Corners::Round => self.height / 2.0,
            Corners::Soft => self.height * 0.28,
            Corners::Sharp => 3.0,
        };
        let tint = match haze {
            Haze::Auto => self.tint,
            // The theme raises this until its text can be read.
            Haze::Clear => 0.0,
            Haze::Milky => 0.88,
            Haze::Solid => 1.0,
        };
        Self { mark, radius, tint, ..self }
    }

    /// The corners of something inside an island, so that both run in parallel.
    pub fn inner_radius(&self, height: f32) -> f32 {
        (self.radius - (self.height - height) / 2.0).clamp(2.0_f32.min(height / 2.0), height / 2.0)
    }

    /// Everything larger or smaller, for the size setting and for narrow screens.
    pub fn scaled(self, by: f32) -> Self {
        Self {
            height: self.height * by,
            radius: self.radius * by,
            gap: self.gap * by,
            edge: self.edge * by,
            icon: self.icon * by,
            slot: self.slot * by,
            padding: self.padding * by,
            text: (self.text * by).max(10.0),
            ..self
        }
    }

    /// Tall enough for two lines of text.
    pub fn is_tall(&self) -> bool {
        self.height >= self.text * 3.8
    }

    /// Height of the strip that maximized windows leave free.
    pub fn reserved(&self) -> f32 {
        self.height + 2.0 * self.edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grown_icon_does_not_cover_its_neighbor() {
        for name in Style::ALL {
            let style = Style::get(name);
            assert!(style.icon * (1.0 + style.growth) <= style.slot, "{name:?}");
            assert!(style.icon < style.height);
            assert_eq!(style.name, name);
            assert_eq!(StyleName::parse(name.key()), Some(name));
            assert_eq!(toml::Value::try_from(name).unwrap().as_str(), Some(name.key()));
        }
    }

    #[test]
    fn the_file_and_the_window_use_the_same_words() {
        let as_text = |value: toml::Value| value.as_str().unwrap().to_string();
        let keys =
            |words: &[(&str, &str)]| words.iter().map(|w| w.0.to_string()).collect::<Vec<_>>();
        let marks = [Marks::Auto, Marks::Line, Marks::Ring, Marks::Lamp, Marks::Name];
        assert_eq!(
            marks.map(|m| as_text(toml::Value::try_from(m).unwrap())).to_vec(),
            keys(Marks::WORDS)
        );
        let signs = [Sign::Moon, Sign::Wave, Sign::Drop, Sign::Tiles];
        assert_eq!(
            signs.map(|s| as_text(toml::Value::try_from(s).unwrap())).to_vec(),
            keys(Sign::WORDS)
        );
    }

    #[test]
    fn a_choice_changes_only_what_it_is_about() {
        for name in Style::ALL {
            let style = Style::get(name);
            assert_eq!(style.with(Marks::Auto, Corners::Auto, Haze::Auto), style);
            let other = style.with(Marks::Name, Corners::Sharp, Haze::Solid);
            assert_eq!((other.mark, other.radius, other.tint), (Mark::Name, 3.0, 1.0));
            assert_eq!((other.height, other.form), (style.height, style.form));
            for corners in [Corners::Auto, Corners::Round, Corners::Soft, Corners::Sharp] {
                let style = style.with(Marks::Auto, corners, Haze::Auto);
                for height in [4.0, 20.0, style.height - 8.0] {
                    assert!((0.0..=height / 2.0).contains(&style.inner_radius(height)));
                }
            }
        }
    }
}
