//! Pictures in a size that Windows keeps no list of. They are asked for on the worker and put together on the UI thread.
use super::Entry;
use crate::image::{self, Pixels};
use std::collections::BTreeMap;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// While another thread is the first to ask the shell for a picture, there may be no list yet.
pub(super) fn windows_list(kind: u32) -> Result<IImageList> {
    let mut tries = 0;
    loop {
        match unsafe { SHGetImageList::<IImageList>(kind as i32) } {
            Err(e) if e.code() == E_OUTOFMEMORY && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            r => return r,
        }
    }
}
/// The one of Windows with pictures of exactly this size.
pub(super) fn of_windows(px: i32) -> Option<IImageList> {
    [SHIL_LARGE, SHIL_EXTRALARGE].into_iter().find_map(|kind| unsafe {
        let list = windows_list(kind).ok()?;
        let (mut w, mut h) = (0, 0);
        list.GetIconSize(&mut w, &mut h).ok()?;
        ((w, h) == (px, px)).then_some(list)
    })
}

/// The icon of this one, never its content: that may have to be fetched from far away.
pub(super) unsafe fn picture(item: *const ITEMIDLIST, px: i32) -> Option<Arc<Pixels>> {
    unsafe {
        let maker: IShellItemImageFactory = SHCreateItemFromIDList(item).ok()?;
        let bitmap = Owned::new(maker.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?);
        image::from_hbitmap(*bitmap).filter(|p| p.bgra.as_chunks::<4>().0.iter().any(|q| q[3] != 0)).map(Arc::new)
    }
}

unsafe fn icon(p: &Pixels) -> Option<Owned<HICON>> {
    unsafe {
        // Icons do not have the alpha multiplied in.
        let mut bits = p.bgra.clone();
        for q in bits.as_chunks_mut::<4>().0.iter_mut().filter(|q| q[3] != 0) {
            let a = q[3] as u32;
            for c in &mut q[..3] {
                *c = (*c as u32 * 255 / a).min(255) as u8;
            }
        }
        let (w, h) = (p.w as i32, p.h as i32);
        let color = Owned::new(CreateBitmap(w, h, 1, 32, Some(bits.as_ptr().cast())));
        // Without alpha the mask says what shows through. A set bit does.
        let row = (w as usize).div_ceil(16) * 2;
        let mut clear = vec![0u8; row * h as usize];
        for (n, _) in bits.as_chunks::<4>().0.iter().enumerate().filter(|(_, q)| q[3] == 0) {
            clear[n / w as usize * row + n % w as usize / 8] |= 0x80 >> (n % w as usize % 8);
        }
        let mask = Owned::new(CreateBitmap(w, h, 1, 1, Some(clear.as_ptr().cast())));
        CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmColor: *color, hbmMask: *mask, ..Default::default() }).ok().map(|i| Owned::new(i))
    }
}

pub(super) struct Own(pub HIMAGELIST);
impl Drop for Own {
    fn drop(&mut self) {
        let _ = unsafe { ImageList_Destroy(Some(self.0)) };
    }
}
/// The picture of each entry at the number of its row, and the signs on top of them behind.
pub(super) fn list<'a>(px: i32, entries: impl Iterator<Item = &'a Entry>, windows: &IImageList) -> Option<Own> {
    unsafe {
        let own = Own(ImageList_Create(px, px, ILC_COLOR32 | ILC_MASK, 0, 16));
        if own.0.is_invalid() {
            return None;
        }
        let theirs = |n: i32| windows.GetIcon(n, ILD_TRANSPARENT.0).ok().map(|i| Owned::new(i));
        let mut signs = BTreeMap::new();
        for e in entries {
            let i = e.art.as_ref().and_then(|p| icon(p)).or_else(|| theirs(e.image))?;
            if ImageList_ReplaceIcon(own.0, -1, *i) < 0 {
                return None;
            }
            if e.sign > 0 {
                signs.insert(e.sign, ());
            }
        }
        for sign in signs.into_keys() {
            if let Some(i) = windows.GetOverlayImage(sign).ok().and_then(theirs) {
                let n = ImageList_ReplaceIcon(own.0, -1, *i);
                let _ = ImageList_SetOverlayImage(own.0, n, sign);
            }
        }
        Some(own)
    }
}
