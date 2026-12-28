//! Colors, all the colors of a theme, and the accent color taken from the wallpaper.

use crate::theme::Colors;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// `0xRRGGBB`, fully opaque.
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    /// This color painted over an opaque one.
    pub fn over(self, below: Self) -> Self {
        let mix = |top: f32, low: f32| top * self.a + low * (1.0 - self.a);
        Self { r: mix(self.r, below.r), g: mix(self.g, below.g), b: mix(self.b, below.b), a: 1.0 }
    }

    /// Relative luminance as WCAG defines it.
    pub fn luminance(self) -> f32 {
        let linear =
            |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// From 1 (the same) to 21 (black on white). Text needs 4.5, shapes need 3.
    pub fn contrast(self, other: Self) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Hue in turns, saturation and lightness, all from 0 to 1.
    fn hsl(self) -> (f32, f32, f32) {
        let (max, min) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (light, range) = ((max + min) / 2.0, max - min);
        if range < 1e-5 {
            return (0.0, 0.0, light);
        }
        let hue = if max == self.r {
            (self.g - self.b) / range
        } else if max == self.g {
            (self.b - self.r) / range + 2.0
        } else {
            (self.r - self.g) / range + 4.0
        };
        ((hue / 6.0).rem_euclid(1.0), range / (1.0 - (2.0 * light - 1.0).abs()), light)
    }

    fn from_hsl(hue: f32, saturation: f32, light: f32) -> Self {
        let chroma = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
        let part = |shift: f32| {
            let k = (hue + shift).rem_euclid(1.0) * 6.0;
            light - chroma / 2.0 + chroma * (2.0 - (k - 3.0).abs()).clamp(0.0, 1.0)
        };
        // The formula peaks at half a turn, so each channel is shifted there.
        Self { r: part(0.5), g: part(0.5 - 1.0 / 3.0), b: part(0.5 - 2.0 / 3.0), a: 1.0 }
    }
}

/// Used when the wallpaper has no color worth taking.
pub const DEFAULT_ACCENT: Color = Color::rgb(0x5BB8B0);

/// The strongest color of a picture, given as a small list of its pixels.
pub fn accent_of(pixels: &[[u8; 3]]) -> Color {
    const BUCKETS: usize = 24;
    let mut sums = [[0.0f32; 4]; BUCKETS];
    for [r, g, b] in pixels {
        let color = Color::rgb(u32::from_be_bytes([0, *r, *g, *b]));
        let (hue, saturation, light) = color.hsl();
        // Vivid colors of medium lightness count most, gray and black nothing.
        let weight = saturation * saturation * (1.0 - (2.0 * light - 1.0).abs());
        let sum = &mut sums[(hue * BUCKETS as f32) as usize % BUCKETS];
        for (total, part) in sum.iter_mut().zip([color.r, color.g, color.b, 1.0]) {
            *total += part * weight;
        }
    }
    let best = sums.iter().max_by(|a, b| a[3].total_cmp(&b[3])).expect("there are buckets");
    if best[3] <= pixels.len() as f32 * 0.005 {
        return DEFAULT_ACCENT;
    }
    Color { r: best[0] / best[3], g: best[1] / best[3], b: best[2] / best[3], a: 1.0 }
}

/// All colors of one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Color of the glass itself at its upper edge, without its transparency.
    pub base: Color,
    /// And at its lower edge.
    pub low: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// For an empty battery.
    pub warning: Color,
    /// Laid over the glass to lift or darken a part of it.
    pub lift: Color,
    pub edge: Color,
    pub shadow: Color,
    /// From the theme: how much less shines through than the style wants.
    pub depth: f32,
    /// With less color than this, the text would be hard to read over a white or
    /// a black window.
    pub least: f32,
    /// Nothing shines through, because the user turned transparency off.
    pub solid: bool,
}

impl Palette {
    /// For tests of everything else.
    #[cfg(test)]
    pub fn sample(dark: bool) -> Self {
        crate::theme::Theme::Auto.palette(dark, None, DEFAULT_ACCENT)
    }

    /// `accent` may be any color. It is made lighter or darker until it can be seen.
    pub fn of(colors: &Colors, accent: Color) -> Self {
        let Colors { dark, base, low, text, depth, .. } = *colors;
        let accent = readable(accent, [base, low], dark);
        let (black, white) = (Color::rgb(0x0B0E12), Color::rgb(0xFFFFFF));
        let on_accent =
            if accent.contrast(black) >= accent.contrast(white) { black } else { white };
        Self {
            dark,
            base,
            low,
            text,
            muted: text.alpha(0.72),
            accent,
            on_accent,
            warning: if dark { Color::rgb(0xFF8A65) } else { Color::rgb(0xAE3810) },
            lift: if dark { white.alpha(0.12) } else { black.alpha(0.08) },
            edge: if dark { white.alpha(0.30) } else { white.alpha(0.95) },
            shadow: Color::rgb(0x000000).alpha(if dark { 0.42 } else { 0.24 }),
            depth,
            least: least_tint(text, [base, low], if dark { white } else { Color::rgb(0) }),
            solid: false,
        }
    }

    /// How much of the glass is color, if a style asks for `wanted`.
    pub fn tint(&self, wanted: f32) -> f32 {
        let tint = wanted + (1.0 - wanted) * self.depth;
        if self.solid { 1.0 } else { tint.max(self.least) }
    }
}

fn least_tint(text: Color, glass: [Color; 2], behind: Color) -> f32 {
    let steps = (0..=100).map(|percent| percent as f32 / 100.0);
    let good = |tint: f32| glass.iter().all(|c| text.contrast(c.alpha(tint).over(behind)) >= 4.5);
    steps.into_iter().find(|tint| good(*tint)).unwrap_or(1.0)
}

fn readable(color: Color, below: [Color; 2], dark: bool) -> Color {
    let (hue, saturation, mut light) = color.hsl();
    let mut best = color.alpha(1.0);
    // At most 50 steps, because lightness ends at 0 and 1.
    let hard_to_see = |c: Color| below.iter().any(|b| c.contrast(*b) < 4.5);
    while hard_to_see(best) && (0.0..=1.0).contains(&light) {
        light += if dark { 0.02 } else { -0.02 };
        best = Color::from_hsl(hue, saturation, light.clamp(0.0, 1.0));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn hsl_and_back() {
        for hex in [0x5BB8B0, 0xFF0000, 0x00FF00, 0x0000FF, 0x808080, 0x123456, 0xFFFFFF, 0xC03A7B]
        {
            let color = Color::rgb(hex);
            let (h, s, l) = color.hsl();
            let back = Color::from_hsl(h, s, l);
            for (a, b) in [(color.r, back.r), (color.g, back.g), (color.b, back.b)] {
                assert!((a - b).abs() < 0.01, "{hex:06X} became {back:?}");
            }
        }
    }

    #[test]
    fn contrast_of_black_and_white() {
        let ratio = Color::rgb(0).contrast(Color::rgb(0xFFFFFF));
        assert!((ratio - 21.0).abs() < 0.01);
    }

    #[test]
    fn a_small_vivid_part_beats_a_gray_picture() {
        let mut pixels = vec![[90, 92, 95]; 900];
        pixels.extend([[230, 90, 30]; 100]);
        let accent = accent_of(&pixels);
        assert!(accent.r > 0.8 && accent.b < 0.3, "{accent:?}");
    }

    #[test]
    fn a_picture_without_color_gives_the_default() {
        assert_eq!(accent_of(&[[120, 120, 120]; 50]), DEFAULT_ACCENT);
        assert_eq!(accent_of(&[]), DEFAULT_ACCENT);
    }

    #[test]
    fn every_accent_can_be_seen_in_both_themes() {
        for hex in [0x000000, 0xFFFFFF, 0x0000FF, 0xFFFF00, 0x401010, 0xD0F0FF, 0x777777] {
            for dark in [true, false] {
                let p = Theme::Auto.palette(dark, None, Color::rgb(hex));
                assert!(p.accent.contrast(p.base) >= 4.4, "{hex:06X} dark={dark}");
                assert!(p.on_accent.contrast(p.accent) >= 4.4, "{hex:06X} dark={dark}");
                assert!(p.muted.over(p.base).contrast(p.base) >= 4.5);
            }
        }
    }
}
