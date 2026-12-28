//! What all monitors share: the compositor, the graphics device, and pictures
//! that were painted once and are used many times.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use bar_core::frame::{Glass, ImageId, Picture};
use bar_core::layout::DipRect;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionDrawingSurface, CompositionGraphicsDevice,
    CompositionNineGridBrush, CompositionStretch, CompositionSurfaceBrush, Compositor,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_U, D2D1_COMPOSITE_MODE_SOURCE_COPY};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_OPTIONS_TARGET, D2D1_INTERPOLATION_MODE_LINEAR,
    ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositorInterop,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

use crate::device::{Device, bitmap_properties};
use crate::paint::{Brush, Fonts, SHADOW_BLUR, SHADOW_MARGIN, rect};

pub struct Graphics {
    device: Device,
    surfaces: CompositionGraphicsDevice,
    pub(crate) compositor: Compositor,
    /// The blurred picture of whatever is behind the window.
    pub(crate) backdrop: CompositionBackdropBrush,
    fonts: Rc<Fonts>,
    images: HashMap<ImageId, Picture>,
    /// Rounded shapes, painted once and stretched in the middle. The key says
    /// everything that can be seen in them.
    shapes: HashMap<String, CompositionNineGridBrush>,
    started: Instant,
    /// The compositor needs it on this thread. It ends with the process.
    _queue: DispatcherQueueController,
}

/// More shapes than one look needs. Changing colors leaves old ones behind.
const MOST_SHAPES: usize = 80;

impl Graphics {
    /// Once per process, on the thread that has the windows. Also starts COM.
    pub fn new(fonts: Rc<Fonts>) -> Result<Self> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        };
        // SAFETY: the structure has its size filled in, and this thread has no
        // queue yet.
        let queue = unsafe { CreateDispatcherQueueController(options) }?;
        let compositor = Compositor::new()?;
        let device = Device::new()?;
        Ok(Self {
            surfaces: surfaces(&compositor, &device)?,
            backdrop: compositor.CreateHostBackdropBrush()?,
            device,
            compositor,
            fonts,
            images: HashMap::new(),
            shapes: HashMap::new(),
            started: Instant::now(),
            _queue: queue,
        })
    }

    /// True after Windows has reset the graphics card. Then call `renew`, and
    /// make all stages again.
    pub fn is_lost(&self) -> bool {
        self.device.is_lost()
    }

    pub fn renew(&mut self) -> Result<()> {
        self.device = Device::new()?;
        self.surfaces = surfaces(&self.compositor, &self.device)?;
        self.shapes.clear();
        Ok(())
    }

    pub fn set_image(&mut self, id: ImageId, picture: Picture, replaces: Option<ImageId>) {
        if let Some(old) = replaces {
            self.images.remove(&old);
        }
        self.images.insert(id, picture);
    }

    pub fn forget(&mut self, id: ImageId) {
        self.images.remove(&id);
    }

    pub(crate) fn seconds(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// A surface of this many pixels. `paint` gets its area in dips.
    pub(crate) fn surface(
        &self,
        (width, height): (i32, i32),
        scale: f32,
        paint: impl FnOnce(&Brush, DipRect) -> Result<()>,
    ) -> Result<CompositionDrawingSurface> {
        let (width, height) = (width.max(1), height.max(1));
        let surface = self.surfaces.CreateDrawingSurface(
            Size { Width: width as f32, Height: height as f32 },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let drawing: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let area = DipRect::new(0.0, 0.0, width as f32 / scale, height as f32 / scale);
        let mut corner = POINT::default();
        // SAFETY: only one surface is drawn at a time, and EndDraw always
        // follows. The surface may be a part of a larger one, so everything is
        // moved to its corner and clipped to its area.
        unsafe {
            let context: ID2D1DeviceContext = drawing.BeginDraw(None, &mut corner)?;
            context.SetDpi(96.0 * scale, 96.0 * scale);
            context.SetTransform(&Matrix3x2::translation(
                corner.x as f32 / scale,
                corner.y as f32 / scale,
            ));
            context.PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED);
            context.Clear(None);
            let painted = paint(&Brush { context: &context, fonts: &self.fonts }, area);
            context.PopAxisAlignedClip();
            drawing.EndDraw()?;
            painted?;
        }
        Ok(surface)
    }

    /// Like `surface`, but only for painting it into one later. Effects need a
    /// drawing context of our own.
    fn bitmap(
        &self,
        (width, height): (i32, i32),
        scale: f32,
        paint: impl FnOnce(&Brush, DipRect) -> Result<()>,
    ) -> Result<ID2D1Bitmap1> {
        let context = self.device.context()?;
        let size = D2D_SIZE_U { width: width as u32, height: height as u32 };
        let properties = bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET, 96.0 * scale);
        let area = DipRect::new(0.0, 0.0, width as f32 / scale, height as f32 / scale);
        // SAFETY: all objects live in this function and on this thread, and
        // BeginDraw and EndDraw are paired.
        unsafe {
            let target = context.CreateBitmap(size, None, 0, &properties)?;
            context.SetTarget(&target);
            context.SetDpi(96.0 * scale, 96.0 * scale);
            context.BeginDraw();
            context.Clear(None);
            let painted = paint(&Brush { context: &context, fonts: &self.fonts }, area);
            context.EndDraw(None, None)?;
            painted?;
            Ok(target)
        }
    }

    pub(crate) fn brush(
        &self,
        surface: &CompositionDrawingSurface,
    ) -> Result<CompositionSurfaceBrush> {
        let brush = self.compositor.CreateSurfaceBrushWithSurface(surface)?;
        // One pixel of the surface is one pixel on the screen.
        brush.SetStretch(CompositionStretch::None)?;
        Ok(brush)
    }

    /// A picture in exactly this size, with round corners if `radius` isn't 0.
    pub(crate) fn image(
        &self,
        id: ImageId,
        size: (i32, i32),
        scale: f32,
        radius: f32,
    ) -> Result<Option<CompositionSurfaceBrush>> {
        let Some(picture) = self.images.get(&id) else { return Ok(None) };
        let surface =
            self.surface(size, scale, |brush, area| brush.image(picture, area, radius))?;
        self.brush(&surface).map(Some)
    }

    /// A shape whose left and right (and upper and lower) ends keep their size
    /// while the middle is stretched.
    fn shape(
        &mut self,
        key: String,
        size: (i32, i32),
        ends: (i32, i32),
        surface: impl FnOnce(&Self) -> Result<CompositionDrawingSurface>,
    ) -> Result<CompositionNineGridBrush> {
        let key = format!("{key} {size:?}");
        if let Some(known) = self.shapes.get(&key) {
            return Ok(known.clone());
        }
        if self.shapes.len() >= MOST_SHAPES {
            // Visuals hold on to the ones that they show.
            self.shapes.clear();
        }
        let source = self.compositor.CreateSurfaceBrushWithSurface(&surface(self)?)?;
        source.SetStretch(CompositionStretch::Fill)?;
        let brush = self.compositor.CreateNineGridBrush()?;
        brush.SetSource(&source)?;
        let (x, y) = (ends.0 as f32, ends.1 as f32);
        brush.SetInsetsWithValues(x, y, x, y)?;
        self.shapes.insert(key, brush.clone());
        Ok(brush)
    }

    /// A filled or outlined rounded shape that fits any size of at least twice
    /// its radius.
    pub(crate) fn rounded(
        &mut self,
        key: String,
        radius: f32,
        scale: f32,
        paint: impl FnOnce(&Brush, DipRect) -> Result<()>,
    ) -> Result<CompositionNineGridBrush> {
        let end = (radius * scale).ceil() as i32;
        let size = (2 * end + 1, 2 * end + 1);
        self.shape(key, size, (end, end), |this| this.surface(size, scale, paint))
    }

    /// The color and edge light of an island. Its light changes from top to
    /// bottom, so each height has its own.
    pub(crate) fn glass(
        &mut self,
        glass: &Glass,
        height: i32,
        scale: f32,
    ) -> Result<CompositionNineGridBrush> {
        let end = (glass.radius * scale).ceil() as i32;
        let size = (2 * end + 1, height);
        self.shape(format!("glass {scale} {glass:?}"), size, (end, 0), |this| {
            this.surface(size, scale, |brush, area| brush.glass(glass, area))
        })
    }

    /// The shadow of an island of this size. It is larger on each side by
    /// `shadow_margin`.
    pub(crate) fn shadow(
        &mut self,
        glass: &Glass,
        (width, height): (i32, i32),
        scale: f32,
    ) -> Result<CompositionNineGridBrush> {
        let margin = shadow_margin(scale);
        let end = margin + ((glass.radius + SHADOW_BLUR) * scale).ceil() as i32;
        let end = end.min(margin + width / 2);
        let size = (2 * end + 1, height + 2 * margin);
        let key = format!("shadow {scale} {} {:?}", glass.radius, glass.shadow);
        self.shape(key, size, (end, 0), |this| {
            let m = margin as f32 / scale;
            let picture = this.bitmap(size, scale, |brush, area| {
                let island = DipRect::new(m, m, area.width - 2.0 * m, area.height - 2.0 * m);
                brush.shadow(glass, island)
            })?;
            this.surface(size, scale, |brush, _| {
                // SAFETY: the context is drawing, and the bitmap belongs to the
                // same graphics device.
                unsafe {
                    brush.context.DrawImage(
                        &picture,
                        Some(&Vector2::default()),
                        None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_COPY,
                    );
                }
                Ok(())
            })
        })
    }
}

/// In pixels.
pub(crate) fn shadow_margin(scale: f32) -> i32 {
    (SHADOW_MARGIN * scale).ceil() as i32
}

fn surfaces(compositor: &Compositor, device: &Device) -> Result<CompositionGraphicsDevice> {
    let interop: ICompositorInterop = compositor.cast()?;
    // SAFETY: both objects are alive.
    unsafe { interop.CreateGraphicsDevice(&device.d2d) }
}
