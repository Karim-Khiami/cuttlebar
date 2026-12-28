//! The graphics device. Everything made with it is lost when Windows resets the
//! graphics card, so it all has to be easy to throw away and make again.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1CreateDevice, ID2D1Device, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{Interface, Result};

pub struct Device {
    d3d: ID3D11Device,
    pub(crate) d2d: ID2D1Device,
}

impl Device {
    /// Paints with the processor (WARP, a part of Windows). The bar only paints
    /// a few small pictures now and then, and the compositor moves them with the
    /// graphics card. Loading the card's driver into this process as well took
    /// 0.15 s at the start and 40 MB, and the result looked the same.
    pub fn new() -> Result<Self> {
        let d3d = create(D3D_DRIVER_TYPE_WARP).or_else(|_| create(D3D_DRIVER_TYPE_HARDWARE))?;
        // SAFETY: the device is alive, and `None` asks for the default properties.
        let d2d = unsafe { D2D1CreateDevice(&d3d.cast::<IDXGIDevice>()?, None) }?;
        Ok(Self { d3d, d2d })
    }

    pub fn is_lost(&self) -> bool {
        // SAFETY: only asks for the state of a device that we hold.
        unsafe { self.d3d.GetDeviceRemovedReason() }.is_err()
    }

    /// For drawing into bitmaps of our own.
    pub(crate) fn context(&self) -> Result<ID2D1DeviceContext> {
        // SAFETY: the device is alive.
        unsafe { self.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }
    }
}

fn create(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    // SAFETY: `device` is valid for writing, and a hardware or WARP device needs
    // no software module.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(windows::core::Error::empty)
}

pub(crate) fn bitmap_properties(options: D2D1_BITMAP_OPTIONS, dpi: f32) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: options,
        ..Default::default()
    }
}
