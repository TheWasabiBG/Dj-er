//! Links and folders dropped on the window. winit only takes files, so Djer registers its own drop target.

use eframe::egui::Context;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HGLOBAL, HWND, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, Result, implement};

#[derive(Default)]
pub struct Dropped {
    /// Something that can be dropped is above the window.
    pub hovering: bool,
    pub folders: Vec<PathBuf>,
    pub text: String,
}

#[implement(IDropTarget)]
struct Target {
    dropped: Arc<Mutex<Dropped>>,
    ctx: Context,
}

/// Needs a window that was made without winit's own drag and drop.
pub fn listen(window: isize, ctx: Context) -> Arc<Mutex<Dropped>> {
    let dropped = Arc::<Mutex<Dropped>>::default();
    let target: IDropTarget = Target { dropped: dropped.clone(), ctx }.into();
    // SAFETY: this runs on the thread that made the window. Windows keeps its own reference to the target.
    // If it fails, only dropping is missing.
    let _ = unsafe { OleInitialize(None).and_then(|()| RegisterDragDrop(HWND(window as _), &target)) };
    dropped
}

impl Target {
    fn change(&self, change: impl FnOnce(&mut Dropped)) {
        change(&mut self.dropped.lock().unwrap());
        self.ctx.request_repaint();
    }

    fn effect(&self) -> DROPEFFECT {
        if self.dropped.lock().unwrap().hovering { DROPEFFECT_COPY } else { DROPEFFECT_NONE }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let data = data.ok()?;
        // SAFETY: the format lives through the call.
        let has = |kind| unsafe { data.QueryGetData(&format(kind)) }.is_ok();
        self.change(|dropped| dropped.hovering = has(CF_UNICODETEXT) || has(CF_HDROP));
        // SAFETY: Windows passes a valid place for the answer.
        unsafe { *effect = self.effect() };
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: as above.
        unsafe { *effect = self.effect() };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.change(|dropped| dropped.hovering = false);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        // SAFETY: as above. The answer is never "move", which would delete the original.
        unsafe { *effect = self.effect() };
        let data = data.ok()?;
        let (folders, text) = (folders(data), text(data));
        self.change(|dropped| {
            dropped.hovering = false;
            // Some programs offer a folder's path as text too.
            if folders.is_empty() {
                dropped.text = text;
            }
            dropped.folders.extend(folders);
        });
        Ok(())
    }
}

fn format(kind: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC {
        cfFormat: kind.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Gets one kind of data, reads it, and gives it back.
fn read<T: Default>(data: &IDataObject, kind: CLIPBOARD_FORMAT, read: impl FnOnce(HGLOBAL) -> T) -> T {
    // SAFETY: GetData fills the medium with the kind that was asked for, and it is released only after the reading.
    unsafe {
        let Ok(mut medium): Result<STGMEDIUM> = data.GetData(&format(kind)) else { return T::default() };
        let value = if medium.tymed == TYMED_HGLOBAL.0 as u32 { read(medium.u.hGlobal) } else { T::default() };
        ReleaseStgMedium(&mut medium);
        value
    }
}

fn text(data: &IDataObject) -> String {
    read(data, CF_UNICODETEXT, |memory| {
        // SAFETY: the lock keeps the memory in place, and its own size limits the reading.
        unsafe {
            let start = GlobalLock(memory) as *const u16;
            if start.is_null() {
                return String::new();
            }
            let letters = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
            let text = String::from_utf16_lossy(letters.split(|letter| *letter == 0).next().unwrap_or_default());
            let _ = GlobalUnlock(memory);
            text
        }
    })
}

/// Files are left out.
fn folders(data: &IDataObject) -> Vec<PathBuf> {
    read(data, CF_HDROP, |memory| {
        let list = HDROP(memory.0);
        // SAFETY: the list is valid until the medium is released, and each buffer has room for the path and its end.
        let paths = unsafe {
            let count = DragQueryFileW(list, u32::MAX, None);
            (0..count).map(|index| {
                let mut path = vec![0; DragQueryFileW(list, index, None) as usize + 1];
                let length = DragQueryFileW(list, index, Some(&mut path)) as usize;
                PathBuf::from(String::from_utf16_lossy(&path[..length]))
            })
        };
        paths.filter(|path| path.is_dir()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc};
    use windows::Win32::UI::Shell::{DROPFILES, SHCreateDataObject};

    /// Puts bytes into a data object, the way another program does when a drag starts.
    fn give(data: &IDataObject, kind: CLIPBOARD_FORMAT, bytes: &[u8]) {
        // SAFETY: the memory has room for the bytes, and the data object frees it.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(memory).cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            let mut medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
            medium.u.hGlobal = memory;
            data.SetData(&format(kind), &medium, true).unwrap();
        }
    }

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn drop_on_window(data: &IDataObject) -> Dropped {
        let dropped = Arc::<Mutex<Dropped>>::default();
        let target: IDropTarget = Target { dropped: dropped.clone(), ctx: Context::default() }.into();
        let (keys, at, mut effect) = (MODIFIERKEYS_FLAGS(0), POINTL::default(), DROPEFFECT_NONE);
        // SAFETY: everything lives through the calls.
        unsafe {
            target.DragEnter(data, keys, at, &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            assert!(dropped.lock().unwrap().hovering);
            target.Drop(data, keys, at, &mut effect).unwrap();
        }
        std::mem::take(&mut dropped.lock().unwrap())
    }

    #[test]
    fn takes_links_and_folders() {
        // SAFETY: no arguments that have to live.
        let new = || unsafe {
            let _ = OleInitialize(None);
            SHCreateDataObject::<_, IDataObject>(None, None, None).unwrap()
        };
        let link = new();
        give(&link, CF_UNICODETEXT, &wide("https://youtu.be/abc\0"));
        let dropped = drop_on_window(&link);
        assert_eq!((dropped.text.as_str(), dropped.hovering), ("https://youtu.be/abc", false));

        let files = new();
        let mut bytes = vec![0; size_of::<DROPFILES>()];
        bytes[0] = size_of::<DROPFILES>() as u8; // Where the paths start.
        bytes[16] = 1; // The paths are UTF-16.
        bytes.extend(wide("C:\\Windows\0C:\\Windows\\win.ini\0\0"));
        give(&files, CF_HDROP, &bytes);
        assert_eq!(drop_on_window(&files).folders, [PathBuf::from("C:\\Windows")]);
    }
}
