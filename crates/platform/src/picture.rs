//! Pixels from image files and from Windows' own icon formats.

use std::path::Path;

use bar_core::frame::Picture;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder, IWICBitmapSource,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::core::PCWSTR;

use crate::{Result, wide};

fn factory() -> windows::core::Result<IWICImagingFactory> {
    // SAFETY: the callers have COM running on their thread.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// An image file, scaled so that it fills `width` x `height`, with the rest cut
/// off evenly. The same way Windows shows a wallpaper with "Fill".
pub fn load_filling(file: &Path, width: u32, height: u32) -> Result<Picture> {
    let name = wide(file.to_str().ok_or("the path is not valid text")?);
    let load = || -> windows::core::Result<Picture> {
        let wic = factory()?;
        // SAFETY: COM runs on this thread, and the name lives through the call.
        let decoder = unsafe {
            wic.CreateDecoderFromFilename(
                PCWSTR(name.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
        }?;
        filling(&wic, &decoder, width, height)
    };
    load().map_err(|e| format!("reading {}: {e}", file.display()))
}

/// The same for an image that another program hands over.
pub(crate) fn read_filling(
    stream: &IStream,
    width: u32,
    height: u32,
) -> windows::core::Result<Picture> {
    let wic = factory()?;
    // SAFETY: COM runs on this thread. Without a vendor, any decoder may be used.
    let decoder = unsafe {
        wic.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
    }?;
    filling(&wic, &decoder, width, height)
}

fn filling(
    wic: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    width: u32,
    height: u32,
) -> windows::core::Result<Picture> {
    // SAFETY: COM runs on this thread. All pointers refer to values that live
    // through their call, and the part that is cut out lies inside the image.
    unsafe {
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let scale = (width as f64 / w.max(1) as f64).max(height as f64 / h.max(1) as f64);
        let large = |n: u32, least: u32| ((n as f64 * scale).round() as u32).max(least);
        let (w, h) = (large(w, width), large(h, height));
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
        let cut = WICRect {
            X: ((w - width) / 2) as i32,
            Y: ((h - height) / 2) as i32,
            Width: width as i32,
            Height: height as i32,
        };
        copy(wic, &scaler, &cut)
    }
}

/// How much of the width or height isn't empty, whichever is more. From 0 to 1.
/// The edge doesn't count, because Windows draws a thin frame around old icons.
pub(crate) fn filled_part(picture: &Picture) -> f32 {
    let (mut left, mut right, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
    for (index, pixel) in (0..).zip(picture.pixels.chunks(4)) {
        let (x, y) = (index % picture.width, index / picture.width);
        let edge = picture.width / 32;
        let inside = |n: u32, all: u32| n >= edge && n < all - edge;
        if pixel[3] > 8 && inside(x, picture.width) && inside(y, picture.height) {
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
        }
    }
    let part = |first: u32, last: u32, all: u32| last.saturating_sub(first) as f32 / all as f32;
    part(left, right, picture.width).max(part(top, bottom, picture.height))
}

/// Makes a large picture smaller, so it doesn't take more memory than it needs.
pub(crate) fn at_most(picture: Picture, size: u32) -> Picture {
    let larger = picture.width.max(picture.height);
    if larger <= size {
        return picture;
    }
    let shrink = |n: u32| (n * size / larger).max(1);
    let (width, height) = (shrink(picture.width), shrink(picture.height));
    let make = || -> windows::core::Result<Picture> {
        // SAFETY: COM runs on this thread. The pixels cover all rows and live
        // through the call, which copies them.
        unsafe {
            let wic = factory()?;
            let whole = wic.CreateBitmapFromMemory(
                picture.width,
                picture.height,
                &GUID_WICPixelFormat32bppPBGRA,
                picture.width * 4,
                &picture.pixels,
            )?;
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&whole, width, height, WICBitmapInterpolationModeFant)?;
            let all = WICRect { X: 0, Y: 0, Width: width as i32, Height: height as i32 };
            copy(&wic, &scaler, &all)
        }
    };
    make().unwrap_or(picture)
}

/// # Safety
/// COM must be running on this thread, and `cut` must lie inside `source`.
unsafe fn copy<S>(
    wic: &IWICImagingFactory,
    source: S,
    cut: &WICRect,
) -> windows::core::Result<Picture>
where
    S: windows::core::Param<IWICBitmapSource>,
{
    let (width, height) = (cut.Width as u32, cut.Height as u32);
    let mut pixels = vec![0; (width * height * 4) as usize];
    // SAFETY: `pixels` has room for `height` rows of `width * 4` bytes.
    unsafe {
        let converter = wic.CreateFormatConverter()?;
        converter.Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.CopyPixels(cut, width * 4, &mut pixels)?;
    }
    Ok(Picture { width, height, pixels })
}

/// Reads and deletes a bitmap that Windows made for us.
pub(crate) fn from_bitmap(bitmap: HBITMAP) -> Option<Picture> {
    let mut info = BITMAP::default();
    // SAFETY: we own the bitmap. The buffer has room for all rows of 4 bytes per
    // pixel, and a negative height asks for the top row first.
    let picture = unsafe {
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast()));
        let (width, height) = (info.bmWidth.max(0) as u32, info.bmHeight.max(0) as u32);
        let mut format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &mut format,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        (rows as u32 == height && height > 0).then_some(Picture { width, height, pixels })
    };
    picture.map(|mut p| {
        // Old icons have no transparency at all and leave these bytes empty.
        if p.pixels.iter().skip(3).step_by(4).all(|a| *a == 0) {
            p.pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        p
    })
}

/// Reads an icon. The caller still owns it.
pub(crate) fn from_icon(icon: HICON) -> Option<Picture> {
    // SAFETY: COM runs on this thread, and the icon is valid during the call.
    unsafe {
        let wic = factory().ok()?;
        let bitmap = wic.CreateBitmapFromHICON(icon).ok()?;
        let (mut width, mut height) = (0, 0);
        bitmap.GetSize(&mut width, &mut height).ok()?;
        let all = WICRect { X: 0, Y: 0, Width: width as i32, Height: height as i32 };
        copy(&wic, &bitmap, &all).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_in_a_corner_fills_only_a_part() {
        let mut picture = Picture { width: 10, height: 10, pixels: vec![0; 400] };
        assert_eq!(filled_part(&picture), 0.0);
        for (x, y) in [(0, 0), (2, 1)] {
            picture.pixels[(y * 10 + x) * 4 + 3] = 255;
        }
        assert_eq!(filled_part(&picture), 0.3);
        picture.pixels[399] = 255;
        assert_eq!(filled_part(&picture), 1.0);
    }
}
