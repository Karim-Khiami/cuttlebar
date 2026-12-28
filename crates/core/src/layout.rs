//! Sizes and positions. "Dip" sizes don't depend on scaling, pixel sizes do.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    /// Is the middle of the other one in here?
    pub fn holds(&self, other: Self) -> bool {
        let (x, y) = (other.x + other.width / 2, other.y + other.height / 2);
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DipRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl DipRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// A rectangle of this size in the middle of this one.
    pub fn centered(&self, width: f32, height: f32) -> Self {
        let x = self.x + (self.width - width) / 2.0;
        Self::new(x, self.y + (self.height - height) / 2.0, width, height)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// 96 is 100% scaling.
pub fn to_pixels(dip: f32, dpi: u32) -> i32 {
    (dip * dpi as f32 / 96.0).round() as i32
}

pub fn to_dip(pixels: i32, dpi: u32) -> f32 {
    pixels as f32 * 96.0 / dpi as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_goes_both_ways() {
        assert_eq!(to_pixels(48.0, 120), 60);
        assert_eq!(to_dip(60, 120), 48.0);
        assert_eq!(to_pixels(10.0, 168), 18);
    }

    #[test]
    fn hit_test_includes_the_first_edge_only() {
        let r = DipRect::new(10.0, 10.0, 20.0, 20.0);
        assert!(r.contains(10.0, 10.0));
        assert!(!r.contains(30.0, 15.0));
    }
}
