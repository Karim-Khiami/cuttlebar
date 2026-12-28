//! Files that somebody drags over the bar from another program.
//!
//! `RegisterDragDrop` counts a reference to the object (Microsoft Learn), so it
//! lives until `RevokeDragDrop`. The thread has to be started with
//! `OleInitialize` and needs a message loop, which the bar's thread has.

use std::cell::{Cell, OnceCell};

use bar_core::state::Event;
use windows::Win32::Foundation::{HWND, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget,
    IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, implement};

use crate::log;
use crate::overlay::dips;
use crate::window::push;

thread_local! {
    static OLE: OnceCell<bool> = const { OnceCell::new() };
    /// What is under the pointer can open files.
    static CATCHES: Cell<bool> = const { Cell::new(false) };
    /// What is being dragged has files in it.
    static HAS_FILES: Cell<bool> = const { Cell::new(false) };
    /// The last place, because the same one comes many times.
    static LAST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

/// Whether files can be let go where the pointer is.
pub fn catches(on: bool) {
    CATCHES.set(on);
}

/// `window` belongs to this thread.
pub(crate) fn listen(window: HWND) {
    let ready = OLE.with(|ole| {
        *ole.get_or_init(|| {
            // SAFETY: the thread of the bar's windows runs until the process
            // ends, so nothing has to undo this.
            let started = unsafe { OleInitialize(None) };
            started.inspect_err(|e| log::write(&format!("dragging files: {e}"))).is_ok()
        })
    });
    if !ready {
        return;
    }
    let target: IDropTarget = Target(window.0 as isize).into();
    // SAFETY: the window belongs to this thread, which has a message loop.
    // Windows keeps the object alive until `stop`.
    if let Err(e) = unsafe { RegisterDragDrop(window, &target) } {
        log::write(&format!("dragging files: {e}"));
    }
}

/// Before the window is destroyed.
pub(crate) fn stop(window: HWND) {
    // SAFETY: an error means that `listen` didn't work.
    let _ = unsafe { RevokeDragDrop(window) };
}

/// The window that it listens for. Windows calls it on the thread of the window.
#[implement(IDropTarget)]
struct Target(isize);

impl Target {
    /// The monitor and the place on it.
    fn place(&self, at: &POINTL) -> (usize, f32, f32) {
        let window = HWND(self.0 as *mut _);
        let mut place = POINT { x: at.x, y: at.y };
        // SAFETY: the window belongs to this thread, and `place` is ours.
        let _ = unsafe { ScreenToClient(window, &mut place) };
        dips(window, place)
    }

    fn moved(&self, at: &POINTL, first: bool) {
        if LAST.replace((at.x, at.y)) != (at.x, at.y) || first {
            let (screen, x, y) = self.place(at);
            push(Event::Carried { screen, x, y });
        }
    }

    /// Writes into `effect` what would happen. Before, it has what is allowed.
    fn answer(&self, effect: *mut DROPEFFECT) {
        // SAFETY: Windows passes a number that is valid for reading and writing.
        let Some(effect) = (unsafe { effect.as_mut() }) else { return };
        let wanted = [DROPEFFECT_COPY, DROPEFFECT_LINK].into_iter().find(|e| effect.contains(*e));
        let takes = HAS_FILES.get() && CATCHES.get();
        *effect = wanted.filter(|_| takes).unwrap_or(DROPEFFECT_NONE);
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // SAFETY: the object is alive during the call, and so is the format.
        let has = |data: &IDataObject| unsafe { data.QueryGetData(&FILES) } == S_OK;
        HAS_FILES.set(data.as_ref().is_some_and(has));
        CATCHES.set(false);
        self.moved(at, true);
        self.answer(effect);
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.moved(at, false);
        self.answer(effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        push(Event::CarriedAway);
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let files = data.as_ref().map(files_in).unwrap_or_default();
        self.answer(effect);
        let (screen, x, y) = self.place(at);
        push(match files.is_empty() {
            true => Event::CarriedAway,
            false => Event::Dropped { screen, x, y, files },
        });
        Ok(())
    }
}

/// How Windows passes a list of files.
const FILES: FORMATETC = FORMATETC {
    cfFormat: CF_HDROP.0,
    ptd: std::ptr::null_mut(),
    dwAspect: DVASPECT_CONTENT.0,
    lindex: -1,
    tymed: TYMED_HGLOBAL.0 as u32,
};

fn files_in(data: &IDataObject) -> Vec<String> {
    // SAFETY: the object is alive during the call. With this format, the answer
    // is a list of files, which stays valid until `ReleaseStgMedium`. The buffer
    // has room for the name and the zero at its end.
    unsafe {
        let Ok(mut medium) = data.GetData(&FILES) else { return vec![] };
        let list = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(list, u32::MAX, None);
        let files = (0..count).filter_map(|index| {
            let mut name = vec![0u16; DragQueryFileW(list, index, None) as usize + 1];
            let length = DragQueryFileW(list, index, Some(&mut name)) as usize;
            (length > 0).then(|| String::from_utf16_lossy(&name[..length]))
        });
        let files = files.collect();
        ReleaseStgMedium(&mut medium);
        files
    }
}
