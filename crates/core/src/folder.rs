//! The panel above a folder on the bar: its name, and the apps in it.

use crate::apps::App;
use crate::bar::badge;
use crate::canvas::{Canvas, Hit};
use crate::field::Field;
use crate::frame::{Align, Measure};
use crate::layout::DipRect;
use crate::pill::Volume;

const EDGE: f32 = 12.0;
const HEAD: f32 = 44.0;
const CELL: (f32, f32) = (88.0, 88.0);
const ICON: f32 = 40.0;
const COLUMNS: usize = 5;
/// Without this much, the name has no room.
const NARROWEST: usize = 2;
const NAME: f32 = 14.0;
/// The longest name, in letters.
pub const LONGEST: usize = 40;

/// Columns and rows.
fn grid(count: usize) -> (usize, usize) {
    // Up to five in a row, and then rows of about the same length.
    let rows = count.div_ceil(COLUMNS).max(1);
    (count.div_ceil(rows).max(NARROWEST), rows)
}

pub fn size(count: usize) -> (f32, f32) {
    let (columns, rows) = grid(count);
    (columns as f32 * CELL.0 + 2.0 * EDGE, HEAD + rows as f32 * CELL.1 + EDGE)
}

fn name_place(canvas: &Canvas) -> DipRect {
    canvas.at(EDGE + 10.0, 10.0, canvas.rect.width - 2.0 * EDGE - 20.0, 28.0)
}

/// `x` is measured from the panel's left edge.
pub fn point(field: &mut Field, x: f32, select: bool, measure: &dyn Measure) {
    field.point(x - EDGE - 10.0, select, NAME, measure);
}

pub fn follow(field: &mut Field, count: usize, measure: &dyn Measure) {
    field.follow(size(count).0 - 2.0 * EDGE - 22.0, NAME, measure);
}

/// With a `field`, the name is being changed. `front` is the window in front,
/// and `loud` the app whose volume is being changed.
pub fn panel(
    canvas: &mut Canvas,
    folder: &App,
    apps: &[&App],
    field: Option<&Field>,
    front: isize,
    loud: Option<(u64, Option<Volume>)>,
) {
    let palette = canvas.palette;
    let place = name_place(canvas);
    match field {
        Some(field) => {
            let back = place.centered(place.width + 16.0, place.height);
            canvas.fill("name back", back, 9.0, palette.text.alpha(0.09));
            field.show(canvas, "name", place, NAME, "Name of the folder", true);
        }
        None => {
            let over = canvas.is_over(&Hit::Text);
            if over {
                let back = place.centered(place.width + 16.0, place.height);
                canvas.fill("name back", back, 9.0, palette.lift);
            }
            canvas.text("title", place, &folder.name, NAME, true, Align::Left, palette.text);
        }
    }
    canvas.hit(place, Hit::Text);
    let (columns, _) = grid(apps.len());
    for (index, app) in apps.iter().enumerate() {
        let (column, row) = ((index % columns) as f32, (index / columns) as f32);
        let cell = canvas.at(EDGE + column * CELL.0, HEAD + row * CELL.1, CELL.0, CELL.1);
        let hit = Hit::App(app.id);
        if canvas.is_over(&hit) {
            let light = cell.centered(cell.width - 6.0, cell.height - 4.0);
            canvas.fill(("light", app.id), light, 14.0, palette.lift);
        }
        let middle = cell.x + cell.width / 2.0;
        let icon = DipRect::new(middle - ICON / 2.0, cell.y + 11.0, ICON, ICON);
        match app.image {
            Some(image) => canvas.cover(("icon", app.id), icon, image, 0.0),
            None => {
                canvas.fill(("blank", app.id), icon, ICON * 0.24, palette.lift);
                let letter = app.name.chars().next().unwrap_or(' ').to_uppercase().to_string();
                let id = ("letter", app.id);
                canvas.text(id, icon, &letter, 19.0, true, Align::Center, palette.text);
            }
        }
        for (part, rect, content) in badge(app.unread, icon, palette, canvas.measure) {
            canvas.add(("badge", app.id, part), rect, content);
        }
        let text = DipRect::new(cell.x + 6.0, icon.y + ICON + 5.0, cell.width - 12.0, 18.0);
        let volume = loud.filter(|(id, _)| *id == app.id).map(|(_, volume)| match volume {
            None => "No sound".into(),
            Some(v) if v.muted => "0%".into(),
            Some(v) => format!("{:.0}%", v.level * 100.0),
        });
        let (label, bold) = match &volume {
            Some(volume) => (volume, true),
            None => (&app.name, false),
        };
        canvas.text(("name", app.id), text, label, 12.0, bold, Align::Center, palette.text);
        if app.is_open() {
            let width = if app.is_active(front) { 16.0 } else { 5.0 };
            let line = DipRect::new(middle - width / 2.0, text.y + 19.0, width, 3.0);
            let strong = app.is_active(front) || app.is_calling();
            let color = if strong { palette.accent } else { palette.text.alpha(0.55) };
            canvas.fill(("mark", app.id), line, 1.5, color);
        }
        canvas.hit(cell, hit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_about_equally_long() {
        assert_eq!([0, 1, 2, 5, 6, 11].map(grid), [(2, 1), (2, 1), (2, 1), (5, 1), (3, 2), (4, 3)]);
        assert!(size(1).0 > 180.0);
    }
}
