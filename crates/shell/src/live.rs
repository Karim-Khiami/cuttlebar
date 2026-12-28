//! The bar on the screen: windows and stages for every monitor.

use std::rc::Rc;

use bar_core::frame::{Frame, ImageId, NodeId, Picture};
use bar_core::layout::{DipRect, PixelRect, to_pixels};
use bar_core::state::{Screen, State};
use bar_platform::desk::Desk;
use bar_platform::log;
use bar_platform::overlay::Overlay;
use bar_platform::previews::Previews;
use bar_ui::{Fonts, Graphics, Stage};

struct Monitor {
    screen: Screen,
    // Dropped in this order: what is shown first, then its window.
    stage: Stage,
    overlay: Overlay,
}

/// The widgets behind all windows.
struct Widgets {
    screen: usize,
    shown: Frame,
    stage: Stage,
    window: Desk,
}

pub struct Live {
    monitors: Vec<Monitor>,
    widgets: Option<Widgets>,
    previews: Previews,
    graphics: Graphics,
}

impl Live {
    pub fn new(fonts: Rc<Fonts>, screens: &[Screen]) -> Result<Self, String> {
        let graphics = Graphics::new(fonts).map_err(|e| format!("drawing: {e}"))?;
        let previews = Previews::create()?;
        let mut live = Self { monitors: Vec::new(), widgets: None, previews, graphics };
        live.set_screens(screens)?;
        Ok(live)
    }

    /// New windows if a monitor came, went or changed its size.
    pub fn set_screens(&mut self, screens: &[Screen]) -> Result<(), String> {
        let shape = |s: &Screen| (s.whole, s.dpi);
        if self.monitors.iter().map(|m| shape(&m.screen)).eq(screens.iter().map(shape)) {
            return Ok(());
        }
        self.widgets = None;
        self.monitors.clear();
        for (number, screen) in screens.iter().enumerate() {
            let overlay = Overlay::create(number, screen.whole, screen.dpi)?;
            let stage = Stage::new(&self.graphics, overlay.glass(), screen.dpi)
                .map_err(|e| format!("a monitor's stage: {e}"))?;
            self.monitors.push(Monitor { screen: *screen, stage, overlay });
        }
        Ok(())
    }

    /// Brings every monitor to what the state wants to show.
    pub fn redraw(&mut self, state: &State) {
        if let Err(e) = self.try_redraw(state) {
            log::write(&format!("drawing failed: {e}"));
            if self.graphics.is_lost() {
                self.start_again(state);
            }
        }
    }

    fn try_redraw(&mut self, state: &State) -> Result<(), String> {
        let mut live = (PixelRect::default(), Vec::new());
        for (number, monitor) in self.monitors.iter_mut().enumerate() {
            let Some(view) = state.view(number) else {
                monitor.overlay.show(false);
                continue;
            };
            let shown = monitor.stage.show(&mut self.graphics, &view.frame, state.animations());
            shown.map_err(|e| e.to_string())?;
            let dpi = monitor.screen.dpi;
            let pixels = |r: &DipRect| {
                let (x, y) = (to_pixels(r.x, dpi), to_pixels(r.y, dpi));
                let (right, bottom) =
                    (to_pixels(r.x + r.width, dpi), to_pixels(r.y + r.height, dpi));
                PixelRect { x, y, width: right - x, height: bottom - y }
            };
            let input: Vec<_> = view.input.iter().map(pixels).collect();
            monitor.overlay.set_input(&input);
            monitor.overlay.show(true);
            if !view.live.is_empty() {
                let places = view.live.iter().map(|l| (l.window, pixels(&l.rect)));
                live = (monitor.screen.whole, places.collect());
            }
        }
        self.previews.set(live.0, &live.1);
        self.show_widgets(state)
    }

    fn show_widgets(&mut self, state: &State) -> Result<(), String> {
        let Some((screen, frame)) = state.desk() else {
            self.widgets = None;
            return Ok(());
        };
        if self.widgets.as_ref().is_none_or(|w| w.screen != screen) {
            let Some(monitor) = self.monitors.get(screen) else { return Ok(()) };
            let window = Desk::create(monitor.screen.whole)?;
            let stage = Stage::new(&self.graphics, window.glass(), monitor.screen.dpi)
                .map_err(|e| format!("the stage for the widgets: {e}"))?;
            self.widgets = Some(Widgets { screen, shown: Frame::default(), stage, window });
        }
        if let Some(widgets) = self.widgets.as_mut().filter(|w| w.shown != frame) {
            let shown = widgets.stage.show(&mut self.graphics, &frame, state.animations());
            shown.map_err(|e| e.to_string())?;
            widgets.window.show(true);
            widgets.shown = frame;
        }
        Ok(())
    }

    pub fn lay_widgets(&self, desktop: Option<isize>) {
        if let Some(widgets) = &self.widgets {
            widgets.window.lay(desktop);
        }
    }

    /// Windows reset the graphics card, and everything made with it is gone.
    fn start_again(&mut self, state: &State) {
        let screens: Vec<_> = self.monitors.iter().map(|m| m.screen).collect();
        self.widgets = None;
        self.monitors.clear();
        let done = self.graphics.renew().map_err(|e| e.to_string());
        let done = done.and_then(|()| self.set_screens(&screens));
        let done = done.and_then(|()| self.try_redraw(state));
        log::write(&match done {
            Ok(()) => "the graphics device was made again".into(),
            Err(why) => format!("making the graphics device again: {why}"),
        });
    }

    pub fn hop(&mut self, id: NodeId) {
        for monitor in &mut self.monitors {
            if let Err(e) = monitor.stage.hop(&self.graphics, id) {
                log::write(&format!("hopping: {e}"));
            }
        }
    }

    pub fn set_image(&mut self, id: ImageId, picture: Picture, replaces: Option<ImageId>) {
        self.graphics.set_image(id, picture, replaces);
    }

    pub fn forget(&mut self, id: ImageId) {
        self.graphics.forget(id);
    }
}
