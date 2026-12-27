//! A picture described as data. `ui` shows it live with the compositor, or
//! paints it into a PNG.
//!
//! A frame says where everything should end up. How it gets there is the job of
//! the springs in `ui`, which recognise a node by its id.

use std::hash::{Hash, Hasher};

use crate::color::Color;
use crate::glyph::Glyph;
use crate::layout::DipRect;

/// Stays the same for the same thing from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

impl NodeId {
    /// FNV-1a, so an id is the same in every run and on every PC.
    pub fn of(thing: impl Hash) -> Self {
        struct Fnv(u64);
        impl Hasher for Fnv {
            fn finish(&self) -> u64 {
                self.0
            }
            fn write(&mut self, bytes: &[u8]) {
                for byte in bytes {
                    self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
                }
            }
        }
        let mut hasher = Fnv(0xCBF2_9CE4_8422_2325);
        thing.hash(&mut hasher);
        Self(hasher.finish())
    }
}

/// Names a picture that was handed to `ui` earlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageId(pub u64);

/// Pixels in the order blue, green, red, alpha, with the colors already
/// multiplied by alpha. No gaps between the rows.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The surface of an island. With `tint.a == 1` nothing shines through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glass {
    pub radius: f32,
    /// At the upper edge. It changes to `low` on the way down.
    pub tint: Color,
    pub low: Color,
    /// The thin light along the upper edge, which fades out to the lower one.
    pub edge: Color,
    pub shadow: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Glass(Glass),
    Fill {
        radius: f32,
        color: Color,
    },
    Ring {
        radius: f32,
        width: f32,
        color: Color,
    },
    Text {
        text: String,
        size: f32,
        bold: bool,
        align: Align,
        color: Color,
    },
    Image(ImageId),
    /// A picture that fills the whole place, with round corners.
    Cover {
        image: ImageId,
        radius: f32,
    },
    Glyph {
        glyph: Glyph,
        color: Color,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: NodeId,
    /// In dips from the monitor's upper left corner.
    pub rect: DipRect,
    /// Around the middle of the lower edge, so icons grow upwards.
    pub scale: f32,
    pub opacity: f32,
    /// Where it comes from when it is new. Otherwise it only fades in.
    pub from: Option<DipRect>,
    /// Changes at once, for things that have to keep up with typing.
    pub still: bool,
    pub content: Content,
}

impl Node {
    pub fn new(id: NodeId, rect: DipRect, content: Content) -> Self {
        Self { id, rect, scale: 1.0, opacity: 1.0, from: None, still: false, content }
    }
}

/// Back to front.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    pub nodes: Vec<Node>,
}

/// Text sizes come from the painter, because only it knows the fonts.
pub trait Measure {
    /// Width in dips of a single line.
    fn width(&self, text: &str, size: f32, bold: bool) -> f32;
}

/// Good enough for tests: every letter is a bit wider than half its height.
#[cfg(test)]
pub struct Estimate;

#[cfg(test)]
impl Measure for Estimate {
    fn width(&self, text: &str, size: f32, _: bool) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }
}
