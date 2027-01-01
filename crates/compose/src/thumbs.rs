//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_motion::curve::pieces;
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

/// The part of a shared picture that is the window as it is seen. Its size leaves the invisible edges out, which are there to
/// be grabbed, but the picture itself begins with them: taken from its corner, all of it would be a few pixels off.
fn part(source: HWND, size: SIZE) -> RECT {
    let (x, y) = unsafe { edges(source, size) }.unwrap_or_default();
    RECT { left: x, top: y, right: x + size.cx, bottom: y + size.cy }
}
/// How wide the invisible edges are on the left and at the top, in pixels of the picture.
unsafe fn edges(h: HWND, size: SIZE) -> Option<(i32, i32)> {
    unsafe {
        if !IsIconic(h).as_bool() {
            let (mut all, mut seen) = (RECT::default(), RECT::default());
            GetWindowRect(h, &mut all).ok()?;
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as _, size_of::<RECT>() as u32).ok()?;
            // Windows stretches the picture of a program that knows nothing of the scale.
            let k = size.cx as f32 / (seen.right - seen.left).max(1) as f32;
            let edge = |d: i32| (d.max(0) as f32 * k).round() as i32;
            return Some((edge(seen.left - all.left), edge(seen.top - all.top)));
        }
        // A minimised one is somewhere else, and its picture is from before.
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(h, &mut p).ok()?;
        if GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0 {
            return None;
        }
        let dpi = GetDpiForWindow(h).max(96);
        let frame = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
            // All of the frame is beyond the edges of the screen then, at the top as well.
            return Some((frame, frame));
        }
        // The same on both sides. At the top there is none.
        let edge = (p.rcNormalPosition.right - p.rcNormalPosition.left - size.cx) / 2;
        Some((edge.clamp(0, frame), 0))
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![] }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    /// Whether any of these windows is on show.
    pub fn any(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.iter().any(|p| list.iter().any(|l| l.0 == p.source))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.tree = None;
            }
        }
    }
    /// Let the picture of a window move across ours, in `rows` strips that may go their own ways. `pose` says where a
    /// strip is after so many seconds, for a picture of this size. Outside `clip` nothing of it is seen. It stays where
    /// it ends until `land`. `None` if the window has no picture, or Windows no longer has what this is made of.
    pub fn fly(&mut self, source: isize, radius: f32, clip: Rect, rows: usize, secs: f32, pose: impl Fn((f32, f32), usize, f32) -> Pose) -> Option<Flying> {
        let make = shared()?;
        let win = self.win;
        let t = self.tree()?;
        let src = HWND(source as _);
        let mut ids = vec![];
        let made = unsafe {
            (|| -> Result<IDCompositionVisual2> {
                let plain = DwmRegisterThumbnail(win, src)?;
                let size = DwmQueryThumbnailSourceSize(plain);
                let _ = DwmUnregisterThumbnail(plain);
                let size = size?;
                if size.cx <= 0 || size.cy <= 0 {
                    return Err(E_FAIL.into());
                }
                let (w, h) = (size.cx as f32, size.cy as f32);
                let all = t.dev.CreateVisual()?;
                all.SetClip2(&D2D_RECT_F { left: clip.x, top: clip.y, right: clip.right(), bottom: clip.bottom() })?;
                let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: part(src, size),
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                for i in 0..rows {
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    make(win, src, 2, &p, t.dev.as_raw(), &mut v, &mut id).ok()?;
                    ids.push(id);
                    if v.is_null() {
                        return Err(E_FAIL.into());
                    }
                    let v: IDCompositionVisual2 = IUnknown::from_raw(v).cast()?;
                    let page = t.dev.CreateVisual()?;
                    page.AddVisual(&v, false, None)?;
                    if rows == 1 {
                        page.SetClip(&rounded(&t.dev, (w, h), radius)?)?;
                    } else {
                        // They overlap by a hair, or the desktop would shine through the joints.
                        let (top, bottom) = (h * i as f32 / rows as f32, h * (i + 1) as f32 / rows as f32 + 1.0);
                        page.SetClip2(&D2D_RECT_F { left: 0.0, top, right: w, bottom: bottom.min(h) })?;
                    }
                    let m = t.dev.CreateMatrixTransform()?;
                    let at = |t: f32| pose((w, h), i, t);
                    let element = |row: i32, column: i32, f: &dyn Fn(f32) -> f32| match along(&t.dev, f, secs)? {
                        Along::Still(x) => m.SetMatrixElement2(row, column, x),
                        Along::Moves(a) => m.SetMatrixElement(row, column, &a),
                    };
                    element(0, 0, &|t| at(t).scale.0)?;
                    element(1, 1, &|t| at(t).scale.1)?;
                    element(2, 0, &|t| at(t).x)?;
                    element(2, 1, &|t| at(t).y)?;
                    page.SetTransform(&m)?;
                    if let Along::Moves(a) = along(&t.dev, &|t| at(t).opacity, secs)? {
                        let g = t.dev.CreateEffectGroup()?;
                        g.SetOpacity(&a)?;
                        page.SetEffect(&g)?;
                    }
                    all.AddVisual(&page, false, None)?;
                }
                t.host.AddVisual(&all, false, None)?;
                t.dev.Commit()?;
                Ok(all)
            })()
        };
        match made {
            Ok(all) => Some(Flying { ids, all }),
            Err(_) => {
                ids.into_iter().for_each(|id| drop(unsafe { DwmUnregisterThumbnail(id) }));
                None
            }
        }
    }
    /// It is not needed any more.
    pub fn land(&mut self, f: Flying) {
        unsafe {
            for id in f.ids {
                let _ = DwmUnregisterThumbnail(id);
            }
            if let Some(t) = &self.tree {
                let _ = t.host.RemoveVisual(&f.all).and_then(|()| t.dev.Commit());
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round(), (h * k).round());
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    const ENABLE_3D: u32 = 0x400_0000;
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: whole,
                        rcSource: part(source, size),
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok(page) = place(t, &v, q, k, (w, h), radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: src, at, fills: q, k, id, page: Some(page) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, at, fills: q, k, id: plain, page: None };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// Where a moving picture is, as a whole or one strip of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub scale: (f32, f32),
    pub opacity: f32,
}

/// The picture of a window on its way. `Thumbs::land` takes it off the screen.
pub struct Flying {
    ids: Vec<isize>,
    all: IDCompositionVisual2,
}

enum Along {
    Still(f32),
    Moves(IDCompositionAnimation),
}
fn along(dev: &IDCompositionDesktopDevice, f: &dyn Fn(f32) -> f32, secs: f32) -> Result<Along> {
    let first = f(0.0);
    let p = pieces(f, secs, 1.0 / 60.0);
    let end = f(secs);
    if end == first && p.iter().all(|p| p.c == [first, 0.0, 0.0, 0.0]) {
        return Ok(Along::Still(first));
    }
    unsafe {
        let a = dev.CreateAnimation()?;
        for p in &p {
            a.AddCubic(p.at as f64, p.c[0], p.c[1], p.c[2], p.c[3])?;
        }
        a.End(secs as f64, end)?;
        Ok(Along::Moves(a))
    }
}

/// The corners of a window, in its own pixels.
fn rounded(dev: &IDCompositionDesktopDevice, size: (f32, f32), q: f32) -> Result<IDCompositionRectangleClip> {
    unsafe {
        let clip = dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;
        Ok(clip)
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = rounded(&t.dev, size, radius / k)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
