//! Shows a `Frame`: live with the Windows compositor, or as a PNG file.

mod device;
mod graphics;
mod paint;
mod png;
mod stage;

pub use graphics::Graphics;
pub use paint::Fonts;
pub use png::{Surroundings, save_png};
pub use stage::Stage;
