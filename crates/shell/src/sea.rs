//! A picture of the sea in the evening, made of a few curves. `--plain` puts it
//! behind the views, so pictures for others don't show the user's wallpaper.

use bar_core::color::Color;
use bar_core::frame::Picture;

/// From the back to the front: height of the water, height of its waves, how
/// many of them there are, and where they begin.
const WAVES: [(f32, f32, f32, f32, u32); 6] = [
    (0.50, 0.006, 5.0, 0.4, 0x8C6F7E),
    (0.57, 0.012, 3.6, 2.1, 0x5F6A84),
    (0.65, 0.018, 2.7, 4.0, 0x3E6483),
    (0.74, 0.022, 2.1, 1.2, 0x28566F),
    (0.83, 0.024, 1.6, 3.3, 0x1A4358),
    (0.92, 0.022, 1.3, 5.2, 0x10303F),
];

pub fn picture(width: u32, height: u32) -> Picture {
    let (wide, high) = (width as f32, height as f32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    // One wave line for each column, because it is the same for all rows.
    let lines: Vec<[f32; 6]> = (0..width)
        .map(|x| {
            let x = x as f32 / wide * std::f32::consts::TAU;
            WAVES.map(|(level, size, count, start, _)| {
                let long = (x * count + start).sin();
                let short = (x * count * 2.3 + start * 1.7).sin() * 0.35;
                (level + size * (long + short)) * high
            })
        })
        .collect();
    let sun = (wide * 0.68, high * 0.40, high * 0.075);
    for y in 0..height {
        let y = y as f32;
        let mut sky = mix(Color::rgb(0x24375C), Color::rgb(0xD98E73), (y / high / 0.42).min(1.0));
        sky = mix(sky, Color::rgb(0xF4C08A), ((y / high - 0.36) / 0.14).clamp(0.0, 1.0));
        for (x, line) in lines.iter().enumerate() {
            let away = (x as f32 - sun.0).hypot(y - sun.1);
            let glow = (1.0 - away / (high * 0.55)).max(0.0).powi(2) * 0.55;
            let mut color = mix(sky, Color::rgb(0xFFD9A0), glow);
            color = mix(color, Color::rgb(0xFFF1D6), (sun.2 - away + 0.5).clamp(0.0, 1.0));
            for (top, (.., water)) in line.iter().zip(WAVES) {
                let depth = y - top;
                // The light on a wave is on its upper edge.
                let light = (1.0 - depth / (high * 0.05)).clamp(0.0, 1.0) * 0.16;
                let water = mix(Color::rgb(water), Color::rgb(0xFFE3C2), light);
                color = mix(color, water, (depth + 0.5).clamp(0.0, 1.0));
            }
            let byte = |part: f32| (part * 255.0).round() as u8;
            pixels.extend([byte(color.b), byte(color.g), byte(color.r), 255]);
        }
    }
    Picture { width, height, pixels }
}

fn mix(from: Color, to: Color, part: f32) -> Color {
    to.alpha(part).over(from)
}

/// Some of its pixels, for the accent color.
pub fn sample(picture: &Picture) -> Vec<[u8; 3]> {
    picture.pixels.as_chunks::<4>().0.iter().step_by(97).map(|p| [p[2], p[1], p[0]]).collect()
}
