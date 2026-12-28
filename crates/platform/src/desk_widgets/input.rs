use super::*;

fn point(l: LPARAM) -> Point {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}
fn redraw(h: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(h), None, false);
    }
}
fn held(k: VIRTUAL_KEY) -> bool {
    desk_menu::held(k)
}
impl App {
    fn redraw_tiles(&self) {
        for c in &self.controls {
            if matches!(c.part, Part::Tile(_)) {
                redraw(c.h);
            }
        }
    }
    fn select_file(&self, n: usize, yes: bool) {
        if self.list.is_invalid() {
            return;
        }
        let state = LVITEMW { stateMask: LVIS_SELECTED, state: if yes { LVIS_SELECTED } else { Default::default() }, ..Default::default() };
        unsafe {
            SendMessageW(self.list, LVM_SETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(&raw const state as _)));
        }
    }
    pub(super) fn start(&mut self, id: u32, p: Point) {
        self.close();
        let modified = held(VK_CONTROL) || held(VK_SHIFT);
        if !modified {
            self.selected.clear();
            self.select_file(usize::MAX, false);
        }
        let initial = self.selected.clone();
        if id != 0 && !self.selected.insert(id) && held(VK_CONTROL) {
            self.selected.remove(&id);
        }
        self.redraw_tiles();
        if id != 0 {
            self.focus(id)
        } else {
            unsafe {
                let _ = SetFocus(Some(if self.demo { self.root } else { self.list }));
            }
        }
        self.gesture = Some(Gesture { id, start: p, guide: None, initial, modified });
        unsafe {
            SetCapture(self.root);
        }
    }
    fn guide(&self, area: Area) {
        unsafe {
            let dc = GetDC(Some(self.root));
            let _ = DrawFocusRect(dc, &paint::rect(area));
            ReleaseDC(Some(self.root), dc);
        }
    }
    pub(super) fn drag(&mut self, p: Point) {
        let Some(g) = self.gesture.as_ref() else { return };
        let (x, y) = g.start;
        if g.guide.is_none() && (p.0 - x).abs() < 5 && (p.1 - y).abs() < 5 {
            return;
        }
        let r = if g.id == 0 {
            Area { x: x.min(p.0), y: y.min(p.1), w: (p.0 - x).abs(), h: (p.1 - y).abs(), dpi: self.dpi }
        } else {
            let Some(screen) = self.areas.iter().find(|a| a.contains(p)) else { return };
            screen.cell(p)
        };
        if g.guide == Some(r) {
            return;
        }
        if let Some(old) = g.guide {
            self.guide(old);
        }
        if g.id == 0 {
            self.selected = g.initial.clone();
            for (&id, area) in &self.cells {
                if area.overlaps(r) {
                    self.selected.insert(id);
                }
            }
            for (i, file) in self.occupied.iter().enumerate() {
                if !g.modified || file.overlaps(r) {
                    self.select_file(i, file.overlaps(r));
                }
            }
            self.redraw_tiles();
        }
        self.guide(r);
        if let Some(g) = &mut self.gesture {
            g.guide = Some(r);
        }
        if self.companion {
            self.update_region();
        }
    }
    pub(super) fn finish(&mut self, p: Option<Point>) {
        let Some(g) = self.gesture.take() else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        if let Some(old) = g.guide {
            self.guide(old);
        }
        if self.companion {
            self.update_region();
        }
        let Some(p) = p else {
            self.selected = g.initial;
            self.redraw_tiles();
            return;
        };
        if g.id == 0 {
            return;
        }
        if g.guide.is_some() {
            if let Some(screen) = self.areas.iter().find(|s| s.contains(p)) {
                if let Some(cells) = widgets::drop_at(&self.cells, g.id, screen.cell(p), &self.occupied) {
                    self.data.cells.entry(self.key.clone()).or_default().extend(cells);
                    self.save();
                    self.reflow();
                    self.focus(g.id);
                }
            }
        } else if !g.modified && g.id > 3 && self.cells.get(&g.id).is_some_and(|r| r.contains(p)) {
            self.open(g.id, false, false);
        }
    }
    pub(super) fn remove(&mut self, id: u32) {
        self.close();
        self.data.remove(id);
        self.selected.remove(&id);
        self.save();
        self.reflow();
    }
    fn context(&mut self, id: u32, l: LPARAM) {
        self.close();
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            if id == 0 {
                self.menu(m)
            } else {
                let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Open")));
                if id > 3 {
                    let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Remove from desktop")));
                    if self.data.accounts.get(&id).is_some_and(|a| a.linked) {
                        let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Unlink account")));
                    }
                    if self.companion {
                        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                        self.add_menu(m);
                    }
                }
            }
            let (mut x, mut y) = point(l);
            if l.0 == -1 {
                let (u, v) = self.cells.get(&id).map(|a| a.center()).unwrap_or((30, 30));
                let mut pt = POINT { x: u, y: v };
                let _ = ClientToScreen(self.root, &mut pt);
                (x, y) = (pt.x, pt.y);
            }
            let selected = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, self.root, None).0;
            let _ = DestroyMenu(m);
            match selected {
                0 => {}
                1 => self.open(id, false, false),
                2 => self.remove(id),
                3 => self.unlink(id, false),
                n => self.command(n as usize),
            }
        }
    }
    fn key(&mut self, h: HWND, key: VIRTUAL_KEY) -> bool {
        if key == VK_ESCAPE {
            if self.gesture.is_some() {
                self.finish(None);
            } else if self.panel.id != 0 {
                self.invoke(Action::Close);
            } else {
                self.selected.clear();
                self.redraw_tiles();
            }
            return true;
        }
        let current = self.controls.iter().find(|c| c.h == h);
        let id = match current.map(|c| &c.part) {
            Some(Part::Tile(id)) => *id,
            _ => 0,
        };
        if key == VK_APPS || key == VK_F10 && held(VK_SHIFT) {
            self.context(id, LPARAM(-1));
            return true;
        }
        if key == VK_RETURN || key == VK_SPACE {
            if id > 0 {
                self.open(id, false, false);
                return true;
            }
            if let Some(Part::Button(b)) = current.map(|c| &c.part) {
                self.invoke(b.action);
                return true;
            }
        }
        if key == VK_DELETE && id > 3 {
            self.remove(id);
            return true;
        }
        if key == VK_TAB || [VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN].contains(&key) {
            let mut candidates: Vec<_> = self
                .controls
                .iter()
                .filter(|c| match c.part {
                    Part::Tile(_) => self.panel.id == 0,
                    Part::Button(_) | Part::Body => self.panel.id != 0,
                    _ => false,
                })
                .collect();
            if candidates.is_empty() {
                return false;
            }
            if self.panel.id != 0 && matches!(current.map(|c| &c.part), Some(Part::Body)) && key != VK_TAB {
                return false;
            }
            let backwards = if key == VK_TAB { held(VK_SHIFT) } else { key == VK_LEFT || key == VK_UP };
            if backwards {
                candidates.reverse();
            }
            let mut next = candidates.iter().position(|c| c.h == h).map_or(0, |i| (i + 1) % candidates.len());
            if id != 0 && key != VK_TAB {
                let (x, y) = self.cells[&id].center();
                if let Some((i, _)) = candidates
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| {
                        let (u, v) = c.area.center();
                        let (dx, dy) = (u - x, v - y);
                        let (along, across) = if key == VK_LEFT || key == VK_RIGHT { (dx, dy) } else { (dy, dx) };
                        ((if backwards { -along } else { along }) > 0).then_some((i, along.abs() + 3 * across.abs()))
                    })
                    .min_by_key(|x| x.1)
                {
                    next = i;
                }
            }
            if !self.demo && id > 0 && key == VK_TAB && next == 0 {
                unsafe {
                    let _ = SetFocus(Some(self.list));
                }
                return true;
            }
            let dest = candidates[next];
            if let Part::Tile(i) = dest.part {
                if !held(VK_CONTROL) {
                    if !held(VK_SHIFT) {
                        self.selected.clear();
                    }
                    self.selected.insert(i);
                    self.redraw_tiles();
                }
            }
            unsafe {
                let _ = SetFocus(Some(dest.h));
            }
            return true;
        }
        false
    }
    fn paint_child(&mut self, h: HWND) -> bool {
        let Some(c) = self.controls.iter().find(|c| c.h == h) else { return false };
        if matches!(c.part, Part::Body) {
            return false;
        }
        let a = c.area;
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let _ = SetViewportOrgEx(dc, -a.x, -a.y, None);
            let focus = GetFocus() == h;
            match &c.part {
                Part::Tile(id) => {
                    let id = *id;
                    self.background(dc);
                    self.tile(dc, id, a, focus);
                }
                Part::Panel => {
                    self.background(dc);
                    self.panel(dc, a);
                }
                Part::Button(b) => {
                    paint::fill(dc, paint::rect(a), self.look.bg);
                    self.action(dc, b, focus);
                }
                Part::Body => {}
            }
            let _ = EndPaint(h, &ps);
        }
        true
    }
}
pub(super) unsafe extern "system" fn child(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        let used = with(|app| {
            let Some(c) = app.controls.iter().find(|c| c.h == h) else { return false };
            let id = if let Part::Tile(id) = c.part { id } else { 0 };
            match m {
                WM_PAINT => return app.paint_child(h),
                WM_ERASEBKGND if !matches!(c.part, Part::Body) => return true,
                WM_KEYDOWN => return app.key(h, VIRTUAL_KEY(w.0 as _)),
                WM_SETFOCUS | WM_KILLFOCUS => {
                    redraw(h);
                    return false;
                }
                WM_LBUTTONDOWN if id > 0 => {
                    let (x, y) = point(l);
                    app.start(id, (x + c.area.x, y + c.area.y));
                }
                WM_LBUTTONDBLCLK if id > 0 => app.open(id, false, false),
                WM_CONTEXTMENU if id > 0 => app.context(id, l),
                WM_MOUSEMOVE | WM_MOUSELEAVE if matches!(c.part, Part::Button(_)) => {
                    if let Part::Button(b) = &c.part {
                        let hot = (m == WM_MOUSEMOVE).then_some(b.action);
                        if app.hot != hot {
                            app.hot = hot;
                            redraw(h);
                            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() });
                        }
                    }
                    return false;
                }
                _ => return false,
            }
            true
        });
        if used == Some(true) {
            return LRESULT(0);
        }
        DefSubclassProc(h, m, w, l)
    }
}
pub(super) unsafe extern "system" fn list(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        match m {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                let (x, y) = point(l);
                let mut hit = LVHITTESTINFO { pt: POINT { x, y }, ..Default::default() };
                let empty = SendMessageW(h, LVM_HITTEST, None, Some(LPARAM(&raw mut hit as _))).0 < 0;
                let used = with(|a| {
                    if !a.loaded {
                        return false;
                    }
                    a.close();
                    if !held(VK_CONTROL) {
                        a.selected.clear();
                        a.redraw_tiles();
                    }
                    if empty && m == WM_LBUTTONDBLCLK {
                        a.toggle();
                        true
                    } else if empty && m == WM_LBUTTONDOWN && !a.cells.is_empty() {
                        a.start(0, (x, y));
                        true
                    } else {
                        false
                    }
                });
                if used == Some(true) {
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN if w.0 == VK_TAB.0 as usize || w.0 == VK_ESCAPE.0 as usize && with(|a| a.gesture.is_some()) == Some(true) => {
                if with(|a| a.key(h, VIRTUAL_KEY(w.0 as _))) == Some(true) {
                    return LRESULT(0);
                }
            }
            LVM_INSERTITEMW | LVM_DELETEITEM | LVM_DELETEALLITEMS | LVM_SETITEMCOUNT | LVM_SETWORKAREAS => changed(false),
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}
pub(super) unsafe extern "system" fn host(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_NCDESTROY {
            let _ = WTSUnRegisterSessionNotification(h);
            APP.set(None);
            return DefSubclassProc(h, m, w, l);
        }
        let used = with(|a| {
            match m {
                READY => a.replies(),
                SYNC => a.sync(true),
                SAVE => {
                    if a.dirty {
                        a.save();
                    }
                }
                RETHEME => a.apply_theme(w.0 != 0),
                WM_TIMER if w.0 == RECONCILE => {
                    let _ = KillTimer(Some(h), RECONCILE);
                    a.sync(false);
                }
                WM_SIZE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                    if a.loaded {
                        SetTimer(Some(h), RECONCILE, 300, None);
                    }
                    return None;
                }
                WM_WTSSESSION_CHANGE if w.0 == WTS_SESSION_LOCK as usize => {
                    a.finish(None);
                    a.close();
                }
                WM_ACTIVATEAPP if w.0 == 0 => {
                    if !a.panel.linking {
                        a.close();
                    }
                    return None;
                }
                WM_COMMAND if l.0 != 0 && w.0 >> 16 == 0 => {
                    let c = a.controls.iter().find(|c| c.h == HWND(l.0 as _))?;
                    match &c.part {
                        Part::Button(b) => a.invoke(b.action),
                        Part::Tile(id) => a.open(*id, false, false),
                        _ => return None,
                    }
                }
                WM_CTLCOLORSTATIC if a.controls.iter().any(|c| c.h == HWND(l.0 as _) && matches!(c.part, Part::Body)) => {
                    let dc = HDC(w.0 as _);
                    SetTextColor(dc, COLORREF(a.look.text));
                    SetBkColor(dc, COLORREF(a.look.bg));
                    SetDCBrushColor(dc, COLORREF(a.look.bg));
                    return Some(LRESULT(GetStockObject(DC_BRUSH).0 as _));
                }
                WM_LBUTTONDBLCLK if a.loaded => a.toggle(),
                WM_CONTEXTMENU if a.loaded => a.context(0, l),
                WM_LBUTTONDOWN if a.loaded => {
                    a.close();
                    if !a.data.hidden {
                        a.start(0, point(l));
                    }
                }
                WM_MOUSEMOVE if a.gesture.is_some() => a.drag(point(l)),
                WM_LBUTTONUP if a.gesture.is_some() => a.finish(Some(point(l))),
                WM_CANCELMODE | WM_CAPTURECHANGED if a.gesture.is_some() => a.finish(None),
                WM_KEYDOWN if a.key(h, VIRTUAL_KEY(w.0 as _)) => {}
                _ => return None,
            }
            Some(LRESULT(0))
        })
        .flatten();
        used.unwrap_or_else(|| DefSubclassProc(h, m, w, l))
    }
}
