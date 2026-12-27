//! The app's own symbols: lines and curves on a grid of 24 by 24.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glyph {
    Play,
    Pause,
    Next,
    Previous,
    Speaker,
    SpeakerOff,
    Timer,
    Bell,
    Left,
    Right,
    Cross,
    Wave,
    Search,
    Gear,
    Equals,
    Power,
    Lock,
    Moon,
    Leave,
    Again,
    Wifi,
    WifiHalf,
    WifiWeak,
    WifiOff,
    Bluetooth,
    Sun,
    Cable,
    Cloud,
    Fog,
    Rain,
    Snow,
    Storm,
    Plus,
    Minus,
    Clip,
    Chart,
    Note,
    Grow,
    Shrink,
    Cup,
    Drop,
    Globe,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    /// Two control points and the end.
    Curve([f32; 6]),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub steps: Vec<Step>,
    pub filled: bool,
}

/// Thickness of every line. Filled shapes get it too, which rounds their corners.
pub const LINE: f32 = 1.8;
pub const GRID: f32 = 24.0;

impl Glyph {
    pub const ALL: [Self; 42] = [
        Self::Play,
        Self::Pause,
        Self::Next,
        Self::Previous,
        Self::Speaker,
        Self::SpeakerOff,
        Self::Timer,
        Self::Bell,
        Self::Left,
        Self::Right,
        Self::Cross,
        Self::Wave,
        Self::Search,
        Self::Gear,
        Self::Equals,
        Self::Power,
        Self::Lock,
        Self::Moon,
        Self::Leave,
        Self::Again,
        Self::Wifi,
        Self::WifiHalf,
        Self::WifiWeak,
        Self::WifiOff,
        Self::Bluetooth,
        Self::Sun,
        Self::Cable,
        Self::Cloud,
        Self::Fog,
        Self::Rain,
        Self::Snow,
        Self::Storm,
        Self::Plus,
        Self::Minus,
        Self::Clip,
        Self::Chart,
        Self::Note,
        Self::Grow,
        Self::Shrink,
        Self::Cup,
        Self::Drop,
        Self::Globe,
    ];

    /// Shapes are separated by `;`, and `#` marks a filled one. `M` moves, `L`
    /// draws a line, `C` a curve, and `Z` closes the shape.
    const fn text(self) -> &'static str {
        match self {
            Self::Play => "#M8.5 6 L17.5 12 L8.5 18 Z",
            Self::Pause => {
                "#M8 6.5 L9.2 6.5 L9.2 17.5 L8 17.5 Z;#M14.8 6.5 L16 6.5 L16 17.5 L14.8 17.5 Z"
            }
            Self::Next => "#M6.5 7 L14 12 L6.5 17 Z;M17.5 6.8 L17.5 17.2",
            Self::Previous => "#M17.5 7 L10 12 L17.5 17 Z;M6.5 6.8 L6.5 17.2",
            Self::Speaker => {
                "#M4.5 10 L7.5 10 L11.5 6.5 L11.5 17.5 L7.5 14 L4.5 14 Z;\
                 M15 9.5 C16.4 11 16.4 13 15 14.5;M17.6 7 C20.4 9.8 20.4 14.2 17.6 17"
            }
            Self::SpeakerOff => {
                "#M4.5 10 L7.5 10 L11.5 6.5 L11.5 17.5 L7.5 14 L4.5 14 Z;\
                 M15.5 9.8 L19.9 14.2;M19.9 9.8 L15.5 14.2"
            }
            Self::Timer => {
                "M12 5.5 C15.87 5.5 19 8.63 19 12.5 C19 16.37 15.87 19.5 12 19.5 \
                 C8.13 19.5 5 16.37 5 12.5 C5 8.63 8.13 5.5 12 5.5 Z;\
                 M12 9 L12 12.5 L14.5 14;M10 3 L14 3"
            }
            Self::Bell => {
                "M6.5 16 C8 14.5 7.5 12 8 9.8 C8.6 7.3 10 6 12 6 C14 6 15.4 7.3 16 9.8 \
                 C16.5 12 16 14.5 17.5 16 Z;M10.5 18.8 C11.2 19.7 12.8 19.7 13.5 18.8"
            }
            Self::Left => "M14 7 L9 12 L14 17",
            Self::Right => "M10 7 L15 12 L10 17",
            Self::Cross => "M7 7 L17 17;M17 7 L7 17",
            Self::Wave => {
                "M3.5 10 C6 6.5 9 6.5 12 10 C15 13.5 18 13.5 20.5 10;\
                 M3.5 15.5 C6 12 9 12 12 15.5 C15 19 18 19 20.5 15.5"
            }
            Self::Search => {
                "M10.5 4.5 C13.81 4.5 16.5 7.19 16.5 10.5 C16.5 13.81 13.81 16.5 10.5 16.5 \
                 C7.19 16.5 4.5 13.81 4.5 10.5 C4.5 7.19 7.19 4.5 10.5 4.5 Z;M15 15 L19.5 19.5"
            }
            Self::Gear => {
                "M10.48 6.30 L10.66 4.21 L13.34 4.21 L13.52 6.30 L14.96 6.90 L16.56 5.55 \
                 L18.45 7.44 L17.10 9.04 L17.70 10.48 L19.79 10.66 L19.79 13.34 L17.70 13.52 \
                 L17.10 14.96 L18.45 16.56 L16.56 18.45 L14.96 17.10 L13.52 17.70 L13.34 19.79 \
                 L10.66 19.79 L10.48 17.70 L9.04 17.10 L7.44 18.45 L5.55 16.56 L6.90 14.96 \
                 L6.30 13.52 L4.21 13.34 L4.21 10.66 L6.30 10.48 L6.90 9.04 L5.55 7.44 L7.44 \
                 5.55 L9.04 6.90 Z;M12 9.4 C13.44 9.4 14.6 10.56 14.6 12 C14.6 13.44 13.44 \
                 14.6 12 14.6 C10.56 14.6 9.4 13.44 9.4 12 C9.4 10.56 10.56 9.4 12 9.4 Z"
            }
            Self::Equals => "M6.5 9.5 L17.5 9.5;M6.5 14.5 L17.5 14.5",
            Self::Power => {
                "M12 4 L12 11.5;M8 6.6 C5.8 7.9 4.6 10 4.6 12.4 C4.6 16.5 7.9 19.8 12 19.8 \
                 C16.1 19.8 19.4 16.5 19.4 12.4 C19.4 10 18.2 7.9 16 6.6"
            }
            Self::Lock => {
                "M7 11 L17 11 L17 19 L7 19 Z;M8.8 11 L8.8 8.4 C8.8 6.5 10.2 5 12 5 C13.8 5 \
                 15.2 6.5 15.2 8.4 L15.2 11"
            }
            Self::Moon => {
                "M18.8 14.4 C17.9 14.8 16.9 15 15.9 15 C12 15 8.9 11.9 8.9 8 C8.9 7 9.1 6 9.5 \
                 5.1 C6.6 6.2 4.6 9 4.6 12.2 C4.6 16.4 8 19.7 12.1 19.7 C15.1 19.7 17.7 17.5 \
                 18.8 14.4 Z"
            }
            Self::Leave => "M10 5 L6 5 L6 19 L10 19;M10 12 L19 12;M15.5 8.5 L19 12 L15.5 15.5",
            Self::Again => {
                "M18.6 9.5 C17.5 6.9 15 5.1 12 5.1 C8.2 5.1 5.1 8.2 5.1 12 C5.1 15.8 8.2 18.9 \
                 12 18.9 C15 18.9 17.5 17.1 18.6 14.5;M19 5.5 L19 9.8 L14.7 9.8"
            }
            Self::Wifi => {
                "#M12 17.6 C12.8 17.6 12.8 18.8 12 18.8 C11.2 18.8 11.2 17.6 12 17.6 Z;\
                 M8.61 14.61 C10.48 12.73 13.52 12.73 15.39 14.61;\
                 M5.64 11.64 C9.15 8.12 14.85 8.12 18.36 11.64;\
                 M2.67 8.67 C7.82 3.51 16.18 3.51 21.33 8.67"
            }
            Self::WifiHalf => {
                "#M12 17.6 C12.8 17.6 12.8 18.8 12 18.8 C11.2 18.8 11.2 17.6 12 17.6 Z;\
                 M8.61 14.61 C10.48 12.73 13.52 12.73 15.39 14.61;\
                 M5.64 11.64 C9.15 8.12 14.85 8.12 18.36 11.64"
            }
            Self::WifiWeak => {
                "#M12 17.6 C12.8 17.6 12.8 18.8 12 18.8 C11.2 18.8 11.2 17.6 12 17.6 Z;\
                 M8.61 14.61 C10.48 12.73 13.52 12.73 15.39 14.61"
            }
            Self::WifiOff => {
                "#M12 17.6 C12.8 17.6 12.8 18.8 12 18.8 C11.2 18.8 11.2 17.6 12 17.6 Z;\
                 M8.61 14.61 C10.48 12.73 13.52 12.73 15.39 14.61;\
                 M5.64 11.64 C9.15 8.12 14.85 8.12 18.36 11.64;M5 5 L19 19"
            }
            Self::Bluetooth => "M7.5 8 L16.5 16 L12 20 L12 4 L16.5 8 L7.5 16",
            Self::Sun => {
                "\
                 M12 8.2 C14.1 8.2 15.8 9.9 15.8 12 C15.8 14.1 14.1 15.8 12 15.8 C9.9 15.8 8.2 14.1 8.2 12 C8.2 9.9 9.9 8.2 12 8.2 Z;\
                 M18.40 12.00 L20.40 12.00;M16.53 16.53 L17.94 17.94;\
                 M12.00 18.40 L12.00 20.40;M7.47 16.53 L6.06 17.94;\
                 M5.60 12.00 L3.60 12.00;M7.47 7.47 L6.06 6.06;M12.00 5.60 L12.00 3.60;\
                 M16.53 7.47 L17.94 6.06"
            }
            Self::Cable => "M7 5 L17 5 L17 13 L7 13 Z;M10 5 L10 8;M14 5 L14 8;M12 13 L12 20",
            Self::Cloud => {
                "M7.5 17.5 C5 17.5 3.8 15.8 3.8 14 C3.8 12.1 5.2 10.7 7 10.6 C7.5 7.9 \
                 9.6 6.2 12.2 6.2 C14.9 6.2 16.9 8 17.3 10.4 C19.1 10.5 20.4 11.9 20.4 \
                 13.8 C20.4 15.9 18.9 17.5 16.7 17.5 Z"
            }
            Self::Fog => "M5 8 L19 8;M3.5 12 L16.5 12;M7.5 16 L20.5 16",
            Self::Rain => {
                "M7.5 14 C5 14 3.8 12.4 3.8 10.7 C3.8 8.9 5.2 7.6 7 7.5 C7.5 5 9.6 3.6 \
                 12.2 3.6 C14.9 3.6 16.9 5.2 17.3 7.4 C19.1 7.5 20.4 8.8 20.4 10.6 C20.4 \
                 12.6 18.9 14 16.7 14 Z;M8.5 17 L7.5 20;M12.5 17 L11.5 20;M16.5 17 L15.5 \
                 20"
            }
            Self::Snow => {
                "M7.5 14 C5 14 3.8 12.4 3.8 10.7 C3.8 8.9 5.2 7.6 7 7.5 C7.5 5 9.6 3.6 \
                 12.2 3.6 C14.9 3.6 16.9 5.2 17.3 7.4 C19.1 7.5 20.4 8.8 20.4 10.6 C20.4 \
                 12.6 18.9 14 16.7 14 Z;#M7 17.4 C7 16.85 7.45 16.4 8 16.4 C8.55 16.4 9 \
                 16.85 9 17.4 C9 17.95 8.55 18.4 8 18.4 C7.45 18.4 7 17.95 7 17.4 Z;#M11 \
                 20 C11 19.45 11.45 19 12 19 C12.55 19 13 19.45 13 20 C13 20.55 12.55 21 \
                 12 21 C11.45 21 11 20.55 11 20 Z;#M15 17.4 C15 16.85 15.45 16.4 16 16.4 \
                 C16.55 16.4 17 16.85 17 17.4 C17 17.95 16.55 18.4 16 18.4 C15.45 18.4 \
                 15 17.95 15 17.4 Z"
            }
            Self::Storm => {
                "M7.5 14 C5 14 3.8 12.4 3.8 10.7 C3.8 8.9 5.2 7.6 7 7.5 C7.5 5 9.6 3.6 \
                 12.2 3.6 C14.9 3.6 16.9 5.2 17.3 7.4 C19.1 7.5 20.4 8.8 20.4 10.6 C20.4 \
                 12.6 18.9 14 16.7 14 Z;M12.8 15 L10.6 18 L13.4 18 L11.4 21"
            }
            Self::Plus => "M12 6 L12 18;M6 12 L18 12",
            Self::Minus => "M6 12 L18 12",
            Self::Clip => {
                "M8 5.5 L6 5.5 L6 20 L18 20 L18 5.5 L16 5.5;M9 4 L15 4 L15 7 L9 7 Z;M9 \
                 11.5 L15 11.5;M9 15 L13 15"
            }
            Self::Chart => "M4.5 19.5 L19.5 19.5;M7 16 L7 12.5;M12 16 L12 6;M17 16 L17 9.5",
            // A page and a pen.
            Self::Note => {
                "M12 4.5 L5 4.5 L5 19.5 L18.5 19.5 L18.5 13;M9.5 14.5 L10.3 11.4 L18 3.7 L20.3 \
                 6 L12.6 13.7 Z"
            }
            // Two corners that point outwards, and inwards.
            Self::Grow => "M13.5 6 L18 6 L18 10.5;M10.5 18 L6 18 L6 13.5",
            Self::Shrink => "M13.5 6 L13.5 10.5 L18 10.5;M10.5 18 L10.5 13.5 L6 13.5",
            // Coffee keeps the PC awake.
            Self::Cup => {
                "M5.5 9.5 L15.5 9.5 L15.5 15 C15.5 17.4 13.7 19 11.5 19 L9.5 19 C7.3 19 5.5 17.4 \
                 5.5 15 Z;M15.5 11 L17 11 C19.4 11 19.4 15 17 15 L15.5 15;M8.7 4 L8.7 6.4;\
                 M12.3 4 L12.3 6.4"
            }
            Self::Drop => {
                "M12 4 C14.4 7.2 17.6 10.4 17.6 13.9 C17.6 17.1 15.1 19.6 12 19.6 C8.9 19.6 \
                 6.4 17.1 6.4 13.9 C6.4 10.4 9.6 7.2 12 4 Z;M9.4 14.2 C9.6 15.6 10.6 16.6 12 16.7"
            }
            Self::Globe => {
                "M12 4.5 C16.14 4.5 19.5 7.86 19.5 12 C19.5 16.14 16.14 19.5 12 19.5 C7.86 19.5 \
                 4.5 16.14 4.5 12 C4.5 7.86 7.86 4.5 12 4.5 Z;M4.5 12 L19.5 12;M12 4.5 C15.2 8 \
                 15.2 16 12 19.5;M12 4.5 C8.8 8 8.8 16 12 19.5"
            }
        }
    }

    pub fn shapes(self) -> Vec<Shape> {
        self.text()
            .split(';')
            .map(|shape| {
                let shape = shape.trim();
                let outline = shape.trim_start_matches('#');
                Shape { steps: steps(outline), filled: outline.len() != shape.len() }
            })
            .collect()
    }
}

/// Only reads the constants above, and a test goes through all of them.
fn steps(text: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let end = rest[1..].find(|c: char| c.is_ascii_alphabetic()).map_or(rest.len(), |i| i + 1);
        let numbers: Vec<f32> =
            rest[1..end].split_whitespace().map(|n| n.parse().expect("a number")).collect();
        steps.push(match (letter, numbers.as_slice()) {
            ('M', &[x, y]) => Step::Move(x, y),
            ('L', &[x, y]) => Step::Line(x, y),
            ('C', &[a, b, c, d, e, f]) => Step::Curve([a, b, c, d, e, f]),
            ('Z', &[]) => Step::Close,
            _ => panic!("a glyph has a mistake at {rest}"),
        });
        rest = &rest[end..];
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_can_be_read_and_stays_on_the_grid() {
        for glyph in Glyph::ALL {
            let shapes = glyph.shapes();
            assert!(!shapes.is_empty());
            for shape in shapes {
                assert!(matches!(shape.steps[0], Step::Move(..)), "{glyph:?}");
                assert!(shape.steps.len() > 1);
                if shape.filled {
                    assert_eq!(shape.steps.last(), Some(&Step::Close), "{glyph:?}");
                }
                let numbers = shape.steps.iter().flat_map(|step| match *step {
                    Step::Move(x, y) | Step::Line(x, y) => vec![x, y],
                    Step::Curve(all) => all.to_vec(),
                    Step::Close => vec![],
                });
                let edge = LINE / 2.0;
                assert!(numbers.into_iter().all(|n| (edge..=GRID - edge).contains(&n)));
            }
        }
    }
}
