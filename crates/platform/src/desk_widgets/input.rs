use super::*;
use shellite_look::menu as styled_menu;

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

unsafe extern "system" fn overlay_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn create_overlay(w: i32, h: i32, sx: i32, sy: i32) -> HWND {
    unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return HWND::default() };
        let class = w!("ShelliteWidgetDragOverlay");
        let wc = WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            w!(""),
            WS_POPUP,
            sx,
            sy,
            w.max(1),
            h.max(1),
            None,
            None,
            Some(hi.into()),
            None,
        ) else {
            return HWND::default();
        };
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    }
}

fn handle_styled_menu_msg(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if !MENU_OPEN.get() {
        return None;
    }
    match m {
        WM_INITMENUPOPUP => {
            let (face, look) = desk_menu::dressed();
            let signs = MENU_SIGNS.with_borrow(|s| s.clone());
            styled_menu::opened(HMENU(w.0 as _), look, &face, |id| signs.iter().find(|s| s.0 == id).map(|s| s.1));
            Some(LRESULT(0))
        }
        WM_MEASUREITEM | WM_DRAWITEM | WM_MENUCHAR => styled_menu::message(m, w, l),
        WM_EXITMENULOOP => {
            MENU_OPEN.set(false);
            styled_menu::closed();
            Some(LRESULT(0))
        }
        _ => None,
    }
}

/// What the rectangle has just reached or left, by its number, and whether it is inside now. The first time that is everything.
fn crossed(was: Option<Area>, now: Area, items: &[Area]) -> impl Iterator<Item = (usize, bool)> + '_ {
    items.iter().enumerate().map(move |(n, a)| (n, a.overlaps(now), was.map(|w| a.overlaps(w)))).filter(|(_, now, was)| *was != Some(*now)).map(|(n, now, _)| (n, now))
}

impl App {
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
        let grab = self.cells.get(&id).map(|a| (p.0 - a.x, p.1 - a.y)).unwrap_or((0, 0));
        self.repaint_all_tiles();
        if id != 0 {
            self.focus(id);
        } else {
            unsafe {
                let _ = SetFocus(Some(if self.demo { self.root } else { self.list }));
            }
        }
        self.gesture = Some(Gesture { id, start: p, grab, guide: None, guide_state: paint::DropState::Empty, ghost_win: HWND::default(), guide_win: HWND::default(), ghost_dpi: 0, initial, modified });
        let capture_win = if self.companion && id != 0 { self.controls.iter().find(|c| matches!(c.part, Part::Tile(i) if i == id)).map(|c| c.h).unwrap_or(self.root) } else { self.root };
        unsafe {
            SetCapture(capture_win);
        }
    }

    fn update_drag_visuals(&mut self, cursor: Point, target: Area, state: paint::DropState, target_changed: bool) {
        let Some(id) = self.gesture.as_ref().map(|g| g.id) else { return };
        if id == 0 {
            return;
        }
        let pad = paint::GHOST_PAD;
        let grab = self.gesture.as_ref().unwrap().grab;
        let (gsx, gsy) = self.to_screen((cursor.0 - grab.0 - pad, cursor.1 - grab.1 - pad));
        let (tsx, tsy) = self.to_screen((target.x, target.y));

        // Lazily create and render the floating translucent drag preview once (or when monitor DPI changes).
        let need_ghost_paint = self.gesture.as_ref().is_some_and(|g| g.ghost_win.is_invalid() || g.ghost_dpi != target.dpi);
        if need_ghost_paint {
            let gw = target.w + pad * 2;
            let gh = target.h + pad * 2;
            let ghost_win = {
                let g = self.gesture.as_mut().unwrap();
                if g.ghost_win.is_invalid() {
                    g.ghost_win = create_overlay(gw, gh, gsx, gsy);
                }
                g.ghost_dpi = target.dpi;
                g.ghost_win
            };
            if !ghost_win.is_invalid() {
                let name = self.name(id);
                let spec = self.tile_draw(id, target, &name, false);
                if let Some(d2d) = self.d2d.as_mut() {
                    d2d.present_layered(ghost_win, (gsx, gsy), (gw, gh), 236, |d| d.draw_drag_ghost(&spec, pad));
                }
            }
        } else if let Some(ghost_win) = self.gesture.as_ref().map(|g| g.ghost_win).filter(|h| !h.is_invalid()) {
            unsafe {
                let _ = SetWindowPos(ghost_win, Some(HWND_TOPMOST), gsx, gsy, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }

        // Update the rounded frosted target-cell snap guide whenever the target cell or drop validity changes.
        let need_guide = target_changed || self.gesture.as_ref().is_some_and(|g| g.guide_win.is_invalid());
        if need_guide {
            let guide_win = {
                let g = self.gesture.as_mut().unwrap();
                if g.guide_win.is_invalid() {
                    g.guide_win = create_overlay(target.w, target.h, tsx, tsy);
                }
                g.guide_win
            };
            let accent = self.look.accent;
            let light = self.look.light;
            if !guide_win.is_invalid() {
                if let Some(d2d) = self.d2d.as_mut() {
                    d2d.present_layered(guide_win, (tsx, tsy), (target.w, target.h), 255, |d| d.draw_drop_guide(target.w, target.h, target.dpi, state, accent, light));
                }
                if let Some(ghost_win) = self.gesture.as_ref().map(|g| g.ghost_win).filter(|h| !h.is_invalid()) {
                    unsafe {
                        // Keep the floating preview directly above the target guide.
                        let _ = SetWindowPos(guide_win, Some(ghost_win), tsx, tsy, target.w, target.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    }
                }
            }
        }
    }

    fn update_marquee_overlay(&mut self, r: Area) {
        if desk_select::drawn() && !self.contrast {
            desk_select::show_in(self.root, RECT { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h });
            return;
        }
        let (sx, sy) = self.to_screen((r.x, r.y));
        let guide_win = {
            let Some(g) = self.gesture.as_mut() else { return };
            if g.guide_win.is_invalid() {
                g.guide_win = create_overlay(r.w.max(2), r.h.max(2), sx, sy);
            }
            g.guide_win
        };
        let accent = self.look.accent;
        let light = self.look.light;
        if !guide_win.is_invalid() {
            if let Some(d2d) = self.d2d.as_mut() {
                d2d.present_layered(guide_win, (sx, sy), (r.w.max(2), r.h.max(2)), 255, |d| d.draw_drop_guide(r.w.max(2), r.h.max(2), r.dpi, paint::DropState::Empty, accent, light));
            }
        }
    }

    pub(super) fn drag(&mut self, p: Point) {
        let Some((id, start, was_active, old_guide, old_state)) = self.gesture.as_ref().map(|g| (g.id, g.start, g.guide.is_some(), g.guide, g.guide_state)) else { return };
        if !was_active && (p.0 - start.0).abs() < 5 && (p.1 - start.1).abs() < 5 {
            return;
        }
        if id == 0 {
            let r = Area { x: start.0.min(p.0), y: start.1.min(p.1), w: (p.0 - start.0).abs().max(2), h: (p.1 - start.1).abs().max(2), dpi: self.dpi };
            let (initial, modified) = {
                let g = self.gesture.as_mut().unwrap();
                g.guide = Some(r);
                (g.initial.clone(), g.modified)
            };
            let before = std::mem::replace(&mut self.selected, initial);
            for (&tile_id, area) in &self.cells {
                if area.overlaps(r) {
                    self.selected.insert(tile_id);
                }
            }
            for (i, inside) in crossed(old_guide, r, &self.occupied) {
                if !modified || inside {
                    self.select_file(i, inside);
                }
            }
            // The mouse moves a hundred times a second, and a tile is a few milliseconds of work.
            for id in before.symmetric_difference(&self.selected).copied().collect::<Vec<_>>() {
                self.repaint_tile(id);
            }
            self.update_marquee_overlay(r);
            return;
        }

        let Some(screen) = self.areas.iter().find(|a| a.contains(p)).copied() else { return };
        let target = screen.cell_for(p, self.data.tile_size(id), self.data.tile_label(id));
        let state = if self.occupied.iter().any(|b| target.overlaps(*b)) {
            paint::DropState::Blocked
        } else {
            let hits = self.cells.iter().filter(|(&other, r)| other != id && r.overlaps(target)).count();
            if hits > 1 {
                paint::DropState::Blocked
            } else if hits == 1 {
                paint::DropState::Swap
            } else {
                paint::DropState::Empty
            }
        };
        let target_changed = old_guide != Some(target) || old_state != state;
        if let Some(g) = &mut self.gesture {
            g.guide = Some(target);
            g.guide_state = state;
        }
        if !was_active {
            // Dim original tile cleanly once drag begins.
            self.repaint_tile(id);
        }
        self.update_drag_visuals(p, target, state, target_changed);
    }

    pub(super) fn finish(&mut self, p: Option<Point>) {
        self.destroy_drag_overlays();
        let Some(g) = self.gesture.take() else { return };
        if g.id == 0 {
            desk_select::show(None);
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        let Some(p) = p else {
            self.selected = g.initial;
            self.repaint_all_tiles();
            return;
        };
        if g.id == 0 {
            return;
        }
        if g.guide.is_some() {
            let mut moved = false;
            if let Some(screen) = self.areas.iter().find(|s| s.contains(p)).copied() {
                let target = screen.cell_for(p, self.data.tile_size(g.id), self.data.tile_label(g.id));
                if let Some(cells) = widgets::drop_at(&self.cells, g.id, target, &self.occupied) {
                    self.data.cells.entry(self.key.clone()).or_default().extend(cells);
                    self.save();
                    self.reflow();
                    self.focus(g.id);
                    moved = true;
                }
            }
            if !moved {
                self.repaint_tile(g.id);
            }
        } else if !g.modified && g.id > 3 && self.cells.get(&g.id).is_some_and(|r| r.contains(p)) {
            self.open(g.id, false, false);
        } else {
            self.repaint_tile(g.id);
        }
    }

    pub(super) fn remove(&mut self, id: u32) {
        self.close();
        self.data.remove(id);
        self.selected.remove(&id);
        self.save();
        self.reflow();
    }

    fn set_widget_size(&mut self, id: u32, size: TileSize) {
        if let Some(acc) = self.data.accounts.get_mut(&id) {
            acc.size = Some(size);
            self.save();
            self.reflow();
            self.focus(id);
        }
    }

    fn set_widget_style(&mut self, id: u32, style: TileStyle) {
        if let Some(acc) = self.data.accounts.get_mut(&id) {
            acc.style = Some(style);
            self.save();
            self.repaint_tile(id);
        }
    }

    fn toggle_widget_label(&mut self, id: u32) {
        let next = !self.data.tile_label(id);
        if let Some(acc) = self.data.accounts.get_mut(&id) {
            acc.show_label = Some(next);
            self.save();
            self.reflow();
            self.focus(id);
        }
    }

    pub(super) fn context(&mut self, id: u32, l: LPARAM, owner: HWND) {
        self.close();
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let mut signs: Vec<(u32, char)> = Vec::new();
            if id == 0 {
                self.menu(m);
            } else {
                let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Open")));
                signs.push((1, '\u{E8A7}'));
                if id > 3 {
                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                    // Size submenu (per widget)
                    if let Ok(sz_sub) = CreatePopupMenu() {
                        let cur_sz = self.data.tile_size(id);
                        for (idx, sz) in TileSize::ALL.iter().enumerate() {
                            let flags = MF_STRING | if *sz == cur_sz { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
                            let _ = AppendMenuW(sz_sub, flags, SIZE_BASE + idx, &HSTRING::from(sz.label()));
                        }
                        let _ = AppendMenuW(m, MF_POPUP, sz_sub.0 as _, &HSTRING::from(tr("Size")));
                        signs.push((sz_sub.0 as u32, '\u{E740}'));
                    }
                    // Style submenu (per widget)
                    if let Ok(st_sub) = CreatePopupMenu() {
                        let cur_st = self.data.tile_style(id);
                        for (idx, st) in TileStyle::ALL.iter().enumerate() {
                            let flags = MF_STRING | if *st == cur_st { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
                            let _ = AppendMenuW(st_sub, flags, STYLE_BASE + idx, &HSTRING::from(st.label()));
                        }
                        let _ = AppendMenuW(m, MF_POPUP, st_sub.0 as _, &HSTRING::from(tr("Style")));
                        signs.push((st_sub.0 as u32, '\u{E771}'));
                    }
                    // Show name toggle (per widget)
                    let label_flags = MF_STRING | if self.data.tile_label(id) { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
                    let _ = AppendMenuW(m, label_flags, LABEL_TOGGLE, &HSTRING::from(tr("Show name")));
                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);

                    // Individual widget visibility + Add widget submenu
                    self.populate_widget_menu(m, &mut signs);

                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Close widget")));
                    signs.push((2, '\u{E711}'));
                    if self.data.accounts.get(&id).is_some_and(|a| a.linked) {
                        let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Unlink account")));
                        signs.push((3, '\u{E77A}'));
                    }
                }
            }
            let (mut x, mut y) = point(l);
            if l.0 == -1 {
                let p = self.cells.get(&id).map(|a| a.center()).unwrap_or((30, 30));
                (x, y) = self.to_screen(p);
            }
            let host_hwnd = if owner.is_invalid() { self.root } else { owner };
            let _ = SetForegroundWindow(host_hwnd);
            MENU_SIGNS.set(signs);
            MENU_OPEN.set(true);
            let selected = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, host_hwnd, None).0;
            if MENU_OPEN.replace(false) {
                styled_menu::closed();
            }
            let _ = DestroyMenu(m);
            match selected as usize {
                0 => {}
                1 => self.open(id, false, false),
                2 => self.remove(id),
                3 => self.unlink(id, false),
                n if (SIZE_BASE..SIZE_BASE + TileSize::ALL.len()).contains(&n) => self.set_widget_size(id, TileSize::ALL[n - SIZE_BASE]),
                n if (STYLE_BASE..STYLE_BASE + TileStyle::ALL.len()).contains(&n) => self.set_widget_style(id, TileStyle::ALL[n - STYLE_BASE]),
                LABEL_TOGGLE => self.toggle_widget_label(id),
                n => self.command(n),
            }
        }
    }

    fn panel_hit(&self, lx: i32, ly: i32) -> Option<Action> {
        let a = self.panel_area()?;
        let pad = paint::PANEL_PAD;
        let dx = lx - pad + a.x;
        let dy = ly - pad + a.y;
        self.panel_buttons.iter().rev().find(|b| b.action != Action::Nothing && b.area.contains((dx, dy))).map(|b| b.action)
    }

    fn panel_key(&mut self, key: VIRTUAL_KEY) -> bool {
        if key == VK_ESCAPE {
            if self.detail().is_some() {
                self.invoke(Action::Back);
            } else {
                self.invoke(Action::Close);
            }
            return true;
        }
        let actions: Vec<Action> = self.panel_buttons.iter().filter(|b| b.action != Action::Nothing).map(|b| b.action).collect();
        if actions.is_empty() {
            return false;
        }
        if key == VK_RETURN || key == VK_SPACE {
            if let Some(a) = self.panel_focus {
                self.invoke(a);
                return true;
            }
        }
        if key == VK_TAB || matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) {
            let back = if key == VK_TAB { held(VK_SHIFT) } else { matches!(key, VK_UP | VK_LEFT) };
            let next = match self.panel_focus.and_then(|f| actions.iter().position(|&a| a == f)) {
                Some(i) if back => (i + actions.len() - 1) % actions.len(),
                Some(i) => (i + 1) % actions.len(),
                None if back => actions.len() - 1,
                None => 0,
            };
            self.panel_focus = Some(actions[next]);
            self.repaint_panel();
            return true;
        }
        false
    }

    fn key(&mut self, h: HWND, key: VIRTUAL_KEY) -> bool {
        if key == VK_ESCAPE {
            if self.gesture.is_some() {
                self.finish(None);
            } else if self.panel.id != 0 {
                self.invoke(Action::Close);
            } else {
                self.selected.clear();
                self.repaint_all_tiles();
            }
            return true;
        }
        let current = self.controls.iter().find(|c| c.h == h);
        let id = match current.map(|c| &c.part) {
            Some(Part::Tile(id)) => *id,
            _ => 0,
        };
        if key == VK_APPS || key == VK_F10 && held(VK_SHIFT) {
            self.context(id, LPARAM(-1), h);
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
                    Part::Button(_) => self.panel.id != 0,
                    _ => false,
                })
                .collect();
            if candidates.is_empty() {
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
            if !self.demo && !self.companion && id > 0 && key == VK_TAB && next == 0 {
                unsafe {
                    let _ = SetFocus(Some(self.list));
                }
                return true;
            }
            let dest_h = candidates[next].h;
            let dest_tile = match candidates[next].part {
                Part::Tile(i) => Some(i),
                _ => None,
            };
            if let Some(i) = dest_tile {
                if !held(VK_CONTROL) {
                    if !held(VK_SHIFT) {
                        self.selected.clear();
                    }
                    self.selected.insert(i);
                    self.repaint_all_tiles();
                }
            }
            unsafe {
                let _ = SetFocus(Some(dest_h));
            }
            return true;
        }
        false
    }

    fn paint_child(&mut self, h: HWND) -> bool {
        let Some((is_tile, tile_id, area, btn_action)) = self.controls.iter().find(|c| c.h == h).map(|c| match &c.part {
            Part::Tile(id) => (true, *id, c.area, None),
            Part::Button(b) => (false, 0, c.area, Some(b.action)),
            _ => (false, 0, c.area, None),
        }) else {
            return false;
        };
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let _ = SetViewportOrgEx(dc, -area.x, -area.y, None);
            let focus = GetFocus() == h;
            if is_tile {
                self.background(dc);
                self.paint_tile_dc(dc, tile_id, area, focus);
            } else if let Some(a) = self.panel_area() {
                self.background(dc);
                let focused = if focus { btn_action } else { None };
                let buttons = self.panel_buttons.clone();
                self.paint_panel_dc(dc, a, &buttons, focused);
            }
            let _ = EndPaint(h, &ps);
        }
        true
    }
}

pub(super) unsafe extern "system" fn layered_tile_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = handle_styled_menu_msg(m, w, l) {
        return r;
    }
    unsafe {
        match m {
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                p.hwndInsertAfter = HWND_BOTTOM;
                p.flags &= !SWP_NOZORDER;
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => {
                with(|app| {
                    if app.gesture.is_some() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let p = app.to_client((pt.x, pt.y));
                        app.drag(p);
                        return;
                    }
                    if let Some(id) = app.controls.iter().find(|c| c.h == h).and_then(|c| match c.part {
                        Part::Tile(id) => Some(id),
                        _ => None,
                    }) {
                        if app.hover_tile != Some(id) {
                            let prev = app.hover_tile.replace(id);
                            if let Some(old) = prev {
                                app.repaint_tile(old);
                            }
                            app.repaint_tile(id);
                        }
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() });
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                with(|app| {
                    if app.gesture.is_some() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let p = app.to_client((pt.x, pt.y));
                        app.finish(Some(p));
                    }
                });
                return LRESULT(0);
            }
            WM_RBUTTONDOWN => {
                if with(|app| {
                    if app.gesture.is_some() {
                        app.finish(None);
                        true
                    } else {
                        false
                    }
                }) == Some(true)
                {
                    return LRESULT(0);
                }
            }
            WM_CAPTURECHANGED => {
                with(|app| {
                    if app.gesture.is_some() {
                        app.finish(None);
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with(|app| {
                    if let Some(old) = app.hover_tile.take() {
                        app.repaint_tile(old);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (lx, ly) = point(l);
                let mut pt = POINT { x: lx, y: ly };
                let _ = ClientToScreen(h, &mut pt);
                with(|app| {
                    if let Some(id) = app.controls.iter().find(|c| c.h == h).and_then(|c| match c.part {
                        Part::Tile(id) => Some(id),
                        _ => None,
                    }) {
                        let p = app.to_client((pt.x, pt.y));
                        app.start(id, p);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                with(|app| {
                    if let Some(id) = app.controls.iter().find(|c| c.h == h).and_then(|c| match c.part {
                        Part::Tile(id) => Some(id),
                        _ => None,
                    }) {
                        app.open(id, false, false);
                    }
                });
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (lx, ly) = point(l);
                let mut pt = POINT { x: lx, y: ly };
                let _ = ClientToScreen(h, &mut pt);
                with(|app| {
                    if let Some(id) = app.controls.iter().find(|c| c.h == h).and_then(|c| match c.part {
                        Part::Tile(id) => Some(id),
                        _ => None,
                    }) {
                        app.context(id, LPARAM((pt.x as u16 as isize) | ((pt.y as u16 as isize) << 16)), h);
                    }
                });
                return LRESULT(0);
            }
            WM_CONTEXTMENU => {
                with(|app| {
                    if let Some(id) = app.controls.iter().find(|c| c.h == h).and_then(|c| match c.part {
                        Part::Tile(id) => Some(id),
                        _ => None,
                    }) {
                        app.context(id, l, h);
                    }
                });
                return LRESULT(0);
            }
            WM_KEYDOWN if with(|app| app.key(h, VIRTUAL_KEY(w.0 as _))) == Some(true) => {
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

pub(super) unsafe extern "system" fn layered_panel_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE if (w.0 & 0xffff) == WA_INACTIVE as usize => {
                with(|app| {
                    if app.panel_win == h {
                        app.close();
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (lx, ly) = point(l);
                with(|app| {
                    let hit = app.panel_hit(lx, ly);
                    if app.hot != hit {
                        app.hot = hit;
                        app.repaint_panel();
                    }
                    let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() });
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                with(|app| {
                    if app.hot.take().is_some() || app.pressed_action.take().is_some() {
                        app.repaint_panel();
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (lx, ly) = point(l);
                with(|app| {
                    app.pressed_action = app.panel_hit(lx, ly);
                    app.repaint_panel();
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (lx, ly) = point(l);
                with(|app| {
                    let up = app.panel_hit(lx, ly);
                    let pressed = app.pressed_action.take();
                    if pressed.is_some() && pressed == up {
                        app.invoke(up.unwrap());
                    } else {
                        app.repaint_panel();
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((w.0 >> 16) as i16) as f32 / 120.0;
                with(|app| {
                    if app.detail().is_some() {
                        app.panel.scroll = (app.panel.scroll - delta * 42.0).max(0.0);
                        app.repaint_panel();
                    }
                });
                return LRESULT(0);
            }
            WM_KEYDOWN if with(|app| app.panel_key(VIRTUAL_KEY(w.0 as _))) == Some(true) => {
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}

pub(super) unsafe extern "system" fn child(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if let Some(r) = handle_styled_menu_msg(m, w, l) {
        return r;
    }
    unsafe {
        let used = with(|app| {
            let Some(c) = app.controls.iter().find(|c| c.h == h) else { return false };
            let id = if let Part::Tile(id) = c.part { id } else { 0 };
            let area = c.area;
            let btn = match &c.part {
                Part::Button(b) => Some(b.action),
                _ => None,
            };
            match m {
                WM_PAINT => return app.paint_child(h),
                WM_ERASEBKGND => return true,
                WM_KEYDOWN => return app.key(h, VIRTUAL_KEY(w.0 as _)),
                WM_SETFOCUS | WM_KILLFOCUS => {
                    redraw(h);
                    return false;
                }
                WM_LBUTTONDOWN if id > 0 => {
                    let (x, y) = point(l);
                    app.start(id, (x + area.x, y + area.y));
                }
                WM_LBUTTONDBLCLK if id > 0 => app.open(id, false, false),
                WM_CONTEXTMENU if id > 0 => app.context(id, l, h),
                WM_MOUSEMOVE | WM_MOUSELEAVE if id > 0 => {
                    let next = (m == WM_MOUSEMOVE).then_some(id);
                    if app.hover_tile != next {
                        let prev = app.hover_tile;
                        app.hover_tile = next;
                        if let Some(old) = prev {
                            app.repaint_tile(old);
                        }
                        app.repaint_tile(id);
                    }
                    if m == WM_MOUSEMOVE {
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() });
                    }
                    return false;
                }
                WM_MOUSEMOVE | WM_MOUSELEAVE if btn.is_some() => {
                    let hot = (m == WM_MOUSEMOVE).then_some(btn.unwrap());
                    if app.hot != hot {
                        app.hot = hot;
                        redraw(h);
                        let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as _, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() });
                    }
                    return false;
                }
                WM_MOUSEWHEEL if app.detail().is_some() => {
                    let delta = ((w.0 >> 16) as i16) as f32 / 120.0;
                    app.panel.scroll = (app.panel.scroll - delta * 42.0).max(0.0);
                    app.repaint_panel();
                    return true;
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
                        a.repaint_all_tiles();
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
    if let Some(r) = handle_styled_menu_msg(m, w, l) {
        return r;
    }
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
                CMD => a.process_commands(),
                WM_TIMER if w.0 == RECONCILE => {
                    let _ = KillTimer(Some(h), RECONCILE);
                    a.sync(false);
                }
                WM_SIZE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
                    a.sync(false);
                    return false;
                }
                WM_WTSSESSION_CHANGE if w.0 as u32 == WTS_SESSION_LOCK => a.close(),
                // The button of a rectangle was let go where nobody told this window.
                WM_MOUSEMOVE if a.gesture.as_ref().is_some_and(|g| g.id == 0) && w.0 & 1 == 0 => a.finish(Some(point(l))),
                WM_MOUSEMOVE if a.gesture.is_some() => {
                    let p = if a.companion {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        a.to_client((pt.x, pt.y))
                    } else {
                        point(l)
                    };
                    a.drag(p);
                }
                WM_LBUTTONUP if a.gesture.is_some() => {
                    let p = if a.companion {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        a.to_client((pt.x, pt.y))
                    } else {
                        point(l)
                    };
                    a.finish(Some(p));
                }
                WM_RBUTTONDOWN if a.gesture.is_some() => a.finish(None),
                WM_CAPTURECHANGED if a.gesture.is_some() => a.finish(None),
                WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize && a.gesture.is_some() => a.finish(None),
                WM_LBUTTONDOWN if a.demo => a.start(0, point(l)),
                // The list is hidden along with its icons, so the double click that brings them back comes here.
                WM_LBUTTONDBLCLK if a.demo || a.data.hidden => a.toggle(),
                WM_CONTEXTMENU if a.demo => a.context(0, l, h),
                WM_COMMAND => {
                    let target = HWND(l.0 as _);
                    if let Some(action) = a.controls.iter().find(|c| c.h == target).and_then(|c| match &c.part {
                        Part::Button(b) => Some(b.action),
                        _ => None,
                    }) {
                        a.invoke(action);
                    } else {
                        return false;
                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_only_touches_what_it_reaches_or_leaves() {
        let at = |x, w| Area { x, y: 0, w, h: 10, dpi: 96 };
        let items = [at(0, 10), at(20, 10), at(40, 10)];
        let touched = |was, now| crossed(was, now, &items).collect::<Vec<_>>();
        assert_eq!(touched(None, at(0, 15)), [(0, true), (1, false), (2, false)], "nobody knows yet what was chosen before");
        assert_eq!(touched(Some(at(0, 15)), at(0, 18)), [], "moving between two icons changes nothing");
        assert_eq!(touched(Some(at(0, 18)), at(0, 45)), [(1, true), (2, true)]);
        assert_eq!(touched(Some(at(0, 45)), at(12, 15)), [(0, false), (2, false)]);
    }
}
