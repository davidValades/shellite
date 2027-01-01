#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
mod events;
pub(crate) use events::dispatch_loop_key;

pub(crate) unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if !desk() && m != WM_NULL && m == pins::changed_msg() { if wp != h as usize { ui::nav_refresh_pins(); } return 0; }
        if !desk() && m != WM_NULL && m == folders::changed_msg() { if wp != h as usize && !ui::searching() && folders::changed_is(lp, &cur_dir()) { reload_kept(h); } return 0; }
        if !desk() && m == WM_ACTIVATE {
            if (wp & 0xffff) != WA_INACTIVE as usize {
                ui::nav_refresh_pins();
                listing::git::refresh(h, &cur_dir());
            } else { ui::dismiss_tip(); }
        }
        if desk() && m != WM_NULL && m == desktop::shadow::changed_msg() {
            if wp != h as usize { desktop::shadow::sync_desktop(h, ST.with_borrow(|st| st.list), true); }
            return 0;
        }
        if desk() && m == WM_SETTINGCHANGE {
            desktop::shadow::sync_desktop(h, ST.with_borrow(|st| st.list), false);
        }
        if m != WM_NULL && m == icons_only::msg() {
            if icons_only::reload() { icons_only::apply(h); }
            return 0;
        }
        if m == WM_SETTINGCHANGE && icons_only::reload() { icons_only::apply(h); }
        // Explorer can run without topbar. Desktop labels have a separate Windows font.
        let style_changed = m == winrust_common::style::msg() || ownstyle::font_changed(m)
            || (m == WM_SETTINGCHANGE && (wp == SPI_SETNONCLIENTMETRICS as usize || (desk() && wp == SPI_SETICONTITLELOGFONT as usize)));
        let windows_changed = (m == WM_THEMECHANGED || (m == WM_SETTINGCHANGE && wp == 0))
            && winrust_common::style::refresh_windows_look();
        if style_changed || windows_changed {
            // the topbar switched the WinRust style or UI font: take it now (the desktop's list keeps its see-through colours)
            let other_language = style_changed && ownstyle::load();
            if style_changed { winrust_common::style::reload(); }
            if desk() {
                ui::dark_mode();
                desk_alpha::clear_label_cache(); fences::refresh_look();
                let list = ST.with_borrow(|st| st.list);
                if !list.is_null() {
                    if style_changed {
                        set_desktop_spacing(list);
                        place_desk_list(list);
                    }
                    InvalidateRect(list, ptr::null(), 1);
                }
                InvalidateRect(h, ptr::null(), 1);
            } else {
                rowicons::refresh_types(); thumbicons::clear_cache();
                ui::restyle(h);
                winrust_common::icons::apply_explorer(h);
                if other_language {
                    ui::nav_reworded();
                    ui::reword_columns(ST.with_borrow(|st| st.main_list));
                    crate::repos::reworded(h);
                    crate::wm::order(h, crate::wm::WM_UI, 7, 0); // the names of types and dates come with the list
                }
            }
            return 0;
        }
        if m == winrust_common::shortcuts::msg() {
            winrust_common::shortcuts::reload();
            return 0;
        }
        match m {
            WM_CREATE => on_create(h),
            WM_DPICHANGED => {
                let old = ui::sc(96) as isize;
                let dpi = (wp & 0xFFFF) as isize;
                if dpi == 0 || dpi == old { return 0; }
                let list = ST.with_borrow(|st| st.list);
                ui::set_dpi(dpi as u32);
                if desk() {
                    // The desktop spans the virtual screen, independently of the suggested window rectangle.
                    apply_icon_size(list);
                    place_desk_list(list);
                    InvalidateRect(list, ptr::null(), 1);
                } else {
                    rescale_thumbs();
                    ui::restyle(h); // re-measures the columns at the new DPI
                    let r = &*(lp as *const RECT);
                    SetWindowPos(h, ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                    let mut client = RECT::default();
                    GetClientRect(h, &mut client);
                    ui::layout_children(client.right, client.bottom);
                }
                0
            }
            // the bar came, went or changed size (it sets the work area), or the screen changed: the icon list follows
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE if desk() => {
                desk::work_area_changed();
                if m == WM_DISPLAYCHANGE {
                    reload_wall(); // monitors came, went or changed resolution: each one gets its picture again
                    let (vx, vy, vw, vh) = virt();
                    SetWindowPos(h, HWND_BOTTOM, vx, vy, vw, vh, SWP_NOACTIVATE); // WM_SIZE lays out
                    desk_alpha::invalidate_wallpaper(ST.with_borrow(|st| st.list));
                    InvalidateRect(h, ptr::null(), 1);
                } else if wp == SPI_SETDESKWALLPAPER as usize {
                    follow_wallpaper(h);
                } else if wp == SPI_SETWORKAREA as usize {
                    winrust_common::style::reload();
                    let list = ST.with_borrow(|st| st.list);
                    if !list.is_null() {
                        set_desktop_spacing(list);
                        place_desk_list(list);
                    }
                }
                0
            }
            // mouse buttons 4 / 5 (and keyboard media keys) arrive as APPCOMMAND_BROWSER_BACKWARD / _FORWARD
            0x0319 if !desk() && matches!((lp >> 16) & 0x7FF, 1 | 2) => { nav(h, (lp >> 16) & 0x7FF == 1); 1 }
            // the list reports its button downs here: middle click on a folder row opens it in a new tab
            WM_PARENTNOTIFY if !desk() && (wp & 0xFFFF) as u32 == WM_MBUTTONDOWN => {
                let list = ST.with_borrow(|st| st.list);
                let mut pt: POINT = std::mem::zeroed();
                GetCursorPos(&mut pt);
                if WindowFromPoint(pt) == list {
                    ScreenToClient(list, &mut pt);
                    let mut ht: LVHITTESTINFO = std::mem::zeroed();
                    ht.pt = pt;
                    let i = put(list, LVM_SUBITEMHITTEST, 0, &mut ht as *mut _ as isize);
                    let dir = ST.with_borrow(|st| usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| r.dir && !r.hdr).map(|r| crate::exact::row_path(&st.dir, &r.name)));
                    if let Some(d) = dir { tab_open(d); }
                }
                0
            }
            WM_SIZE => {
                let list = ST.with_borrow(|st| st.list);
                let (cw, ch) = ((lp & 0xFFFF) as i32, ((lp >> 16) & 0xFFFF) as i32);
                if desk() {
                    if wp == SIZE_MINIMIZED as usize { ShowWindow(h, SW_SHOWNOACTIVATE); return 0; } // else a lone "rs-desktop" title bar (#3423)
                    place_desk_list(list);
                    desk::size_workerw(cw, ch); desk::check_live(h, list);
                } else {
                    static WAS_MINIMIZED: AtomicBool = AtomicBool::new(false);
                    ui::layout_children(cw, ch);
                    InvalidateRect(h, ptr::null(), 0);
                    if wp == SIZE_MINIMIZED as usize {
                        KillTimer(h, 11);
                        WAS_MINIMIZED.store(true, Relaxed);
                    } else if WAS_MINIMIZED.swap(false, Relaxed) {
                        SetTimer(h, 11, 1500, None);
                        PostMessageW(h, WM_TIMER, 11, 0);
                        let dir = cur_dir();
                        if !dir.as_os_str().is_empty() { maybe_auto_calc_folder_sizes(h, &dir); }
                    }
                }
                0
            }
            WM_PAINT if !desk() => { ui::paint_status(h); 0 }
            WM_COPYDATA if !desk() => {
                let Some(c) = (lp as *const windows_sys::Win32::System::DataExchange::COPYDATASTRUCT).as_ref() else { return 0 };
                if (c.dwData != TAB_MAGIC && c.dwData != TAB_MOVE_MAGIC) || c.lpData.is_null() { return 0; }
                keep_open(h);
                let s: Vec<u16> = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize).as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                let s = String::from_utf16_lossy(&s);
                if c.dwData == TAB_MOVE_MAGIC {
                    let Some((slot, dir)) = parse_tab_move(&s) else { return 0 };
                    // later: a slow folder must not hold up the sender
                    let _ = wm::TAB_MOVE.post(h as isize, (slot, dir));
                    return 1;
                }
                // later: a slow folder must not hold up the sender
                let _ = wm::TAB.post(h as isize, s);
                1
            }
            WM_TAB_DRAG if !desk() => {
                let (sx, sy) = (wp as isize as i32, lp as i32);
                ui::remote_tab_drag(h, sx, sy).map_or(0, |slot| slot as isize + 1)
            }
            WM_TAB_DRAG_LEAVE if !desk() => { ui::clear_remote_tab_drag(h); 0 }
            WM_TAB_MOVE => {
                let Some((slot, dir)) = wm::TAB_MOVE.take(wp) else { return 0 };
                ui::clear_remote_tab_drag(h);
                tab_insert(h, slot, dir, true);
                if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
                winrust_common::fg::force(h);
                0
            }
            WM_TAB => {
                let Some(s) = wm::TAB.take(wp) else { return 0 };
                if let Some((dir, name)) = parse_tab(s.strip_suffix('\0').unwrap_or(&s)) {
                    tab_open_front(h, dir, move || if let Some(n) = name { select_row(&n) });
                    if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
                    winrust_common::fg::force(h); // a plain SetForegroundWindow is refused when the asking app is not in front (#272)
                }
                0
            }
            wm::WM_UI | WM_NAV | WM_GO if !wm::ordered(h, m, wp, lp) && !wm::only_shows(m, wp) => 0,
            wm::WM_UI => on_ui(h, wp, lp),
            // WM_DEVICECHANGE: a drive came or went (device tree changed, arrival, removal): debounce so bus resets don't stall (#186)
            0x0219 if !desk() && matches!(wp, 0x0007 | 0x8000 | 0x8004) => { SetTimer(h, 9, 400, None); 1 }
            WM_ERASEBKGND if desk() && desk::erase(wp as _, h) => 1,
            WM_WINDOWPOSCHANGING if desk() => { // the desktop never rises above other windows
                let wp = &mut *(lp as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
                wp.flags |= SWP_NOACTIVATE;
                0
            }
            WM_DRAWITEM | WM_MEASUREITEM if menu::message(h, m, lp) => 1,
            WM_INITMENUPOPUP => {
                let result = sh::menu_msg(m, wp, lp);
                sh::strip_system_zip(windows::Win32::UI::WindowsAndMessaging::HMENU(wp as _));
                if menu::themed_shell_active() { menu::init_shell_popup(wp as HMENU); }
                result.unwrap_or_else(|| DefWindowProcW(h, m, wp, lp))
            }
            WM_MENUCHAR if menu::themed_shell_active() => sh::menu_msg(m, wp, lp).filter(|&r| r != 0)
                .or_else(|| menu::menu_char(lp as HMENU, wp as u16))
                .unwrap_or_else(|| DefWindowProcW(h, m, wp, lp)),
            WM_DRAWITEM | WM_MEASUREITEM => sh::menu_msg(m, wp, lp)
                .unwrap_or_else(|| DefWindowProcW(h, m, wp, lp)),
            WM_NOTIFY => on_notify(h, lp),
            WM_SETFOCUS => { SetFocus(crate::repos::focus_target(ST.with_borrow(|st| st.list))); 0 }
            WM_APP => { reload(h); 0 }
            WM_RETRY => { retry_rename(h); 0 }
            WM_RENAMED => { if let Some(renamed) = wm::RENAMED.take(wp) { show_renamed(renamed); } 0 }
            wm::WM_ROWS => { if let Some(answer) = wm::ROWS.take(wp) { listing::answered(h, answer); } 0 }
            WM_SELECT => { if let Some(name) = wm::SELECT.take(wp) { select_row(&name); } 0 }
            WM_NET => {
                let Some((request, p, result)) = wm::NET.take(wp) else { return 0 };
                if !wm::NETWORK_NAV.is_live(request) { return 0; }
                match result {
                    Ok(()) => go(h, p),
                    Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => (),
                    Err(e) => {
                        if ask_again(h, &not_opened_text(&p, &e.to_string())) && wm::NETWORK_NAV.is_live(request) {
                            open_path(h, p);
                        }
                    }
                }
                0
            }
            wm::WM_SHELL_SELECT => { if let Some(path) = wm::SHELL_SELECT.take(wp) { keep_open(h); shell_select(h as isize, path); } 0 }
            wm::WM_SHELL_LOCATIONS => { if let Some(ids) = wm::SHELL_LOCATIONS.take(wp) { shellwin::prepared(h as isize, ids); } 0 }
            wm::WM_DROP_TRANSFER => { if let Some(drop) = wm::DROP_TRANSFER.take(wp) { actions::run_drop(h, drop); } 0 }
            wm::WM_SHELL_TRANSFER => { if let Some(done) = wm::SHELL_TRANSFER.take(wp) { actions::finish_shell_transfer(h, done); } 0 }
            WM_JOB => {
                let Some(done) = wm::JOB.take(wp) else { return 0 };
                if done.invalidate_undo { record_unsupported(); }
                if let Some(undo) = done.undo { arrived(&undo); record(undo); }
                actions::finish_job_transfer(h, done.err.is_none() && !jobs::last_cancelled());
                show_pasted(h);
                ui::status_dirty(h);
                if let Some(e) = done.err { crate::actions::warn(h, &e); }
                if let Some(seq) = done.cut { actions::cut_arrived(seq); }
                if let Some((files, open)) = done.taken { actions::taken(h, files, open); }
                actions::drain_queued(h); // a paste that waited for this job
                0
            }
            WM_NAV => events::on_nav(h, wp),
            wm::WM_SIZE_WATCH => { listing::size_watch::ready(h, wp as u32); 0 }
            WM_DIRSIZE => events::on_dirsize(h, wp),
            wm::WM_SIZE_OPTIONS if !desk() => { smart::changed(h, wp != 0); 0 }
            wm::WM_SIZE_RESULTS if !desk() => { smart::deliver(h, wp as u32); 0 }
            WM_ICON => { on_found(wp); 0 }
            WM_SEARCH => { if let Some(step) = wm::SEARCH.take(wp) { on_search_step(h, step); } 0 }
            wm::WM_GONE => { if let Some(hits) = wm::GONE.take(wp) { drop_hits(h, hits); } 0 }
            WM_LOOK => { look(); 0 }
            WM_PICTURE => { listing::pictures::made_later(wp, lp); 0 }
            WM_THUMB => { listing::pictures::drain(h); 0 }
            WM_THUMB_ICON => { thumbicons::drain(h); 0 }
            WM_DESTHUMB => {
                let Some(res) = wm::DESTHUMB.take(wp) else { return 0 };
                if !icons_only::on() {
                    let list = ST.with_borrow(|st| st.list);
                    desk_thumbs::on_result(list, res);
                }
                0
            }
            WM_GO => events::on_go(h, wp),
            WM_CONTEXTMENU if desk() => {
                desk::context_menu(h, ST.with_borrow(|st| st.list), lp);
                0
            }
            winrust_common::touch::WM_GESTURENOTIFY if !desk() => {
                winrust_common::touch::allow_vertical_pan(h);
                DefWindowProcW(h, m, wp, lp)
            }
            winrust_common::touch::WM_GESTURE if !desk() => events::on_gesture(h, m, wp, lp),
            // a left press in the list margins starts the drag in the list, like a drag inside the list
            WM_LBUTTONDOWN if !desk() => {
                if ui::forward_margin_press(h, wp, lp) { 0 } else { DefWindowProcW(h, m, wp, lp) }
            }
            // the list margins belong to the window, not the list: right-clicking them opens the folder's own menu
            WM_RBUTTONUP if !desk() => {
                let mut at = POINT { x: lp as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
                ClientToScreen(h, &mut at);
                bg_menu(h, Some(at));
                0
            }
            WM_DESKCHANGED => { SetTimer(h, 8, 300, None); 0 } wm::WM_FENCE_PROBE => { fences::PROBE_DONE.store(true, Relaxed); 0 } // debounce; fence hang probe
            WM_CLIPBOARDUPDATE => { PostMessageW(h, wm::WM_CLIPCUE, 0, 0); 0 }
            wm::WM_CLIPCUE => { clipcue::refresh(); 0 }
            desk::SPAWN_WORKERW if desk() => { desk::spawn_workerw(h); 0 }
            WM_TIMER => events::on_timer(h, wp).unwrap_or_else(|| DefWindowProcW(h, m, wp, lp)),
            // Alt+F4 on the desktop or its icon list (Windows passes it up to us) ends up here. Like Explorer's desktop it
            // offers to shut down; DefWindowProcW would destroy the desktop, wallpaper and icons included (#189)
            WM_CLOSE if desk() => { power::ask(); 0 }
            WM_CLOSE if defer_job_close(h) => 0,
            WM_DESTROY => { fences::trace("chrome WM_DESTROY (main window destroyed -> quit)"); wm::NETWORK_NAV.bump(); wm::LISTING.bump(); cancel_dir_sizes(); listing::pictures::clear_inbox(); thumbicons::clear_cache(); if !desk() && GetWindowLongW(h, GWL_STYLE) as u32 & WS_OVERLAPPEDWINDOW != 0 { save_place(h); } clipcue::leave(h); shellwin::revoke(); PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// It did not open. Once more?
fn ask_again(h: HWND, text: &str) -> bool {
    use crate::ask::{Ask, Kind, WARNING, cancel, show};
    let (head, more) = text.split_once('\n').map_or((text, ""), |(a, b)| (a, b.trim_start()));
    let retry = t!("Повторить", "Retry", ar: "إعادة المحاولة", ja: "再試行", pt: "Tentar de novo", zh: "重试", cs: "Opakovat", es: "Reintentar", de: "Wiederholen", fr: "Réessayer", tr: "Yeniden dene", tw: "重試", ko: "다시 시도", uk: "Повторити", pl: "Ponów");
    show(h, &Ask { head, text: more, glyph: Some(WARNING), grave: true, buttons: &[(retry, Kind::Normal), (cancel(), Kind::Normal)], first: 1, ..Default::default() }).button == Some(0)
}
