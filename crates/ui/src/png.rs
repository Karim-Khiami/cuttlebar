//! Paints a whole frame into a PNG file, without a window.
//!
//! The compositor's glass can't be captured without a window, so it is imitated
//! with the wallpaper and the same colors. The picture proves layout, text and
//! colors. The live blur and the movement have to be seen on the screen.

use std::collections::HashMap;
use std::path::Path;

use bar_core::color::Color;
use bar_core::frame::{Content, Frame, ImageId, Node, Picture};
use bar_core::layout::{DipRect, to_pixels};
use windows::Win32::Foundation::{E_INVALIDARG, GENERIC_WRITE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_BORDER_MODE_HARD, D2D1_COMPOSITE_MODE_SOURCE_OVER,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_MAP_OPTIONS_READ, D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER,
    D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT, ID2D1Bitmap1, ID2D1DeviceContext,
    ID2D1Image,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Result};
use windows_numerics::{Matrix3x2, Vector2};

use crate::device::{Device, bitmap_properties};
use crate::paint::{Brush, Fonts, bitmap, inside, rect};

/// Measured on screen: about what Windows does behind a window.
const BACKDROP_BLUR: f32 = 26.0;

/// What a frame needs besides itself.
pub struct Surroundings<'a> {
    /// Covers the whole monitor.
    pub wallpaper: Option<&'a Picture>,
    pub images: &'a HashMap<ImageId, Picture>,
    pub dpi: u32,
    /// Without a wallpaper: the picture can be laid on something else.
    pub clear: bool,
}

/// Paints the part `crop` of the frame. COM must be running on this thread.
pub fn save_png(frame: &Frame, crop: DipRect, around: &Surroundings, file: &Path) -> Result<()> {
    let device = Device::new()?;
    let fonts = Fonts::new()?;
    let dpi = around.dpi as f32;
    let size = D2D_SIZE_U {
        width: to_pixels(crop.width, around.dpi) as u32,
        height: to_pixels(crop.height, around.dpi) as u32,
    };
    let context = device.context()?;
    // SAFETY: all objects live in this function and on this thread. BeginDraw and
    // EndDraw are paired, and the bitmap is unmapped before it is dropped.
    let pixels = unsafe {
        let target = context.CreateBitmap(
            size,
            None,
            0,
            &bitmap_properties(D2D1_BITMAP_OPTIONS_TARGET, dpi),
        )?;
        context.SetTarget(&target);
        context.SetDpi(dpi, dpi);
        context.BeginDraw();
        let drawn = paint(&context, &fonts, frame, crop, around);
        context.EndDraw(None, None)?;
        drawn?;

        let options = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let copy = context.CreateBitmap(size, None, 0, &bitmap_properties(options, dpi))?;
        copy.CopyFromBitmap(None, &target, None)?;
        let mapped = copy.Map(D2D1_MAP_OPTIONS_READ)?;
        let mut pixels = Vec::with_capacity((size.width * size.height * 4) as usize);
        for row in 0..size.height {
            let start = mapped.bits.add((row * mapped.pitch) as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(start, size.width as usize * 4));
        }
        copy.Unmap()?;
        pixels
    };
    write(&Picture { width: size.width, height: size.height, pixels }, file, dpi as f64)
}

fn paint(
    context: &ID2D1DeviceContext,
    fonts: &Fonts,
    frame: &Frame,
    crop: DipRect,
    around: &Surroundings,
) -> Result<()> {
    let brush = Brush { context, fonts };
    let monitor = around.wallpaper.map(|w| {
        let dips = |pixels: u32| pixels as f32 * 96.0 / around.dpi as f32;
        DipRect::new(0.0, 0.0, dips(w.width), dips(w.height))
    });
    let shift = Matrix3x2::translation(-crop.x, -crop.y);
    // SAFETY: called between BeginDraw and EndDraw. All values live through
    // their calls, and layers are popped in the same function.
    unsafe {
        context.SetTransform(&shift);
        let back = Color::rgb(0x3A4652).alpha(if around.clear { 0.0 } else { 1.0 });
        context.Clear(Some(&crate::paint::color(back)));
        let mut blurred = None;
        if let (Some(picture), Some(place)) = (around.wallpaper, monitor) {
            let picture = bitmap(context, picture, around.dpi as f32)?;
            context.DrawBitmap(
                &picture,
                Some(&rect(place)),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            blurred = Some(blur(context, &picture)?);
        }
        for node in frame.nodes.iter().filter(|n| n.opacity > 0.0) {
            context.SetTransform(&(scaled(node) * shift));
            match &node.content {
                Content::Glass(glass) => {
                    brush.shadow(glass, node.rect)?;
                    if around.clear {
                        // A shadow is only around the glass, not under it.
                        context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                        let nothing = Color::rgb(0).alpha(0.0);
                        let erased = brush.fill(node.rect, glass.radius, nothing);
                        context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                        erased?;
                    }
                    if let Some(blurred) = &blurred {
                        inside(context, node.rect, glass.radius, || {
                            context.DrawImage(
                                blurred,
                                Some(&Vector2::default()),
                                None,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                D2D1_COMPOSITE_MODE_SOURCE_OVER,
                            );
                        })?;
                    }
                    brush.glass(glass, node.rect)?;
                }
                Content::Image(id) => {
                    if let Some(picture) = around.images.get(id) {
                        brush.image(picture, node.rect, 0.0)?;
                    }
                }
                Content::Cover { image, radius } => {
                    if let Some(picture) = around.images.get(image) {
                        brush.image(picture, node.rect, *radius)?;
                    }
                }
                other => brush.content(other, node.rect)?,
            }
        }
    }
    Ok(())
}

fn scaled(node: &Node) -> Matrix3x2 {
    let r = node.rect;
    let foot = Vector2 { x: r.x + r.width / 2.0, y: r.y + r.height };
    Matrix3x2::scale_around(node.scale, node.scale, foot)
}

/// # Safety
/// The context must be drawing.
unsafe fn blur(context: &ID2D1DeviceContext, wallpaper: &ID2D1Bitmap1) -> Result<ID2D1Image> {
    // SAFETY: all objects are alive, and the values have the documented types.
    unsafe {
        let effect = context.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        effect.SetInput(0, wallpaper, true);
        effect.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &BACKDROP_BLUR.to_ne_bytes(),
        )?;
        effect.SetValue(
            D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
            D2D1_PROPERTY_TYPE_ENUM,
            &D2D1_BORDER_MODE_HARD.0.to_ne_bytes(),
        )?;
        effect.GetOutput()
    }
}

fn write(picture: &Picture, file: &Path, dpi: f64) -> Result<()> {
    let name = HSTRING::from(file.to_str().ok_or(E_INVALIDARG)?);
    // SAFETY: COM is running on this thread, and all pointers refer to values
    // that live through their call.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmapFromMemory(
            picture.width,
            picture.height,
            &GUID_WICPixelFormat32bppPBGRA,
            picture.width * 4,
            &picture.pixels,
        )?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&name, GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_INVALIDARG)?;
        frame.Initialize(None)?;
        frame.SetSize(picture.width, picture.height)?;
        frame.SetResolution(dpi, dpi)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}
