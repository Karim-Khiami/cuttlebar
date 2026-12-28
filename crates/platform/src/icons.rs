//! App icons. Loading one can take a while, so this runs on a worker thread.

use bar_core::frame::Picture;
use windows::Win32::Foundation::{LPARAM, SIZE, WPARAM};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GCLP_HICON, GetClassLongPtrW, HICON, ICON_BIG, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_GETICON,
};
use windows::core::PCWSTR;

use crate::{HWND, picture, wide};

/// The icon of anything the shell can name: a shortcut, a program, or an app as
/// `shell:AppsFolder\...`.
///
/// Asks for the largest version, because Windows makes jagged edges when it has
/// to shrink an icon itself.
pub fn of_item(name: &str) -> Option<Picture> {
    let name = wide(name);
    // SAFETY: the callers have COM running on their thread. The name ends with
    // a zero and lives through the call.
    let item: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.ok()?;
    let load = |size| {
        let how = SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK;
        // SAFETY: the item is alive, and `from_bitmap` deletes the bitmap.
        let bitmap = unsafe { item.GetImage(SIZE { cx: size, cy: size }, how) };
        picture::from_bitmap(bitmap.ok()?)
    };
    let large = load(256)?;
    // An old icon without a large version comes back tiny, in a corner or in the
    // middle of an empty square.
    if picture::filled_part(&large) < 0.45 { load(48).or(Some(large)) } else { Some(large) }
}

/// A picture of a file's content if it has one, or its icon. At most `size`
/// pixels wide and high.
pub fn preview(name: &str, size: u32) -> Option<Picture> {
    // For an app this would be its small icon, blown up.
    if name.starts_with("shell:") {
        return of_item(name).map(|p| picture::at_most(p, size));
    }
    let name = wide(name);
    // SAFETY: as in `of_item`.
    let bitmap = unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        let size = SIZE { cx: size as i32, cy: size as i32 };
        item.GetImage(size, SIIGBF_RESIZETOFIT).ok()?
    };
    picture::from_bitmap(bitmap)
}

/// The icon that a window shows in its title bar.
pub fn of_window(window: isize) -> Option<Picture> {
    let window = HWND(window as *mut _);
    let mut answer = 0;
    // SAFETY: works for any value, also for a window that is gone. A hanging
    // window costs at most 200 ms on this worker thread.
    let icon = unsafe {
        SendMessageTimeoutW(
            window,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            200,
            Some(&mut answer),
        );
        if answer == 0 { GetClassLongPtrW(window, GCLP_HICON) } else { answer }
    };
    (icon != 0).then(|| picture::from_icon(HICON(icon as *mut _)))?
}
