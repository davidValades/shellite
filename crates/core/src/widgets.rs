//! Positions are in desktop client pixels. A missing display never changes another layout.
use crate::{i18n::tr, session::Arrangements};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub mod feed;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Service {
    Gmail,
    Outlook,
    GitHub,
    GoogleCalendar,
    MicrosoftCalendar,
}
use Service::*;

impl Service {
    pub const ALL: [Self; 5] = [Gmail, Outlook, GitHub, GoogleCalendar, MicrosoftCalendar];
    pub fn provider(self) -> &'static str {
        match self {
            Gmail => "Gmail",
            Outlook => "Outlook",
            GitHub => "GitHub",
            GoogleCalendar => "Google Calendar",
            MicrosoftCalendar => "Outlook Calendar",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Gmail | Outlook => tr("Mail"),
            GitHub => "GitHub",
            _ => tr("Calendar"),
        }
    }
    pub fn art(self) -> &'static str {
        match self {
            Gmail | Outlook => "mail",
            GitHub => "github",
            _ => "calendar",
        }
    }
    pub fn scope(self) -> &'static str {
        match self {
            Gmail => "https://www.googleapis.com/auth/gmail.readonly",
            GoogleCalendar => "https://www.googleapis.com/auth/calendar.events.readonly",
            Outlook => "offline_access https://graph.microsoft.com/Mail.Read",
            MicrosoftCalendar => "offline_access https://graph.microsoft.com/Calendars.Read",
            GitHub => "", // GitHub App permissions, never OAuth App's writable repo scope.
        }
    }
    pub fn google(self) -> bool {
        matches!(self, Gmail | GoogleCalendar)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum TileSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TileSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
    /// `(width, height, icon_px, font_px)` at 96 DPI.
    pub fn metrics(self, show_label: bool) -> (i32, i32, i32, i32) {
        match (self, show_label) {
            (Self::Small, true) => (84, 82, 38, 12),
            (Self::Small, false) => (72, 70, 42, 12),
            (Self::Medium, true) => (98, 96, 52, 13),
            (Self::Medium, false) => (84, 82, 54, 13),
            (Self::Large, true) => (120, 118, 68, 14),
            (Self::Large, false) => (102, 100, 70, 14),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Small => tr("Small"),
            Self::Medium => tr("Medium"),
            Self::Large => tr("Large"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum TileStyle {
    #[default]
    Clean,
    Glass,
    Card,
}

impl TileStyle {
    pub const ALL: [Self; 3] = [Self::Clean, Self::Glass, Self::Card];
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => tr("Minimal"),
            Self::Glass => tr("Glass"),
            Self::Card => tr("Card"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ServiceKind {
    Mail,
    GitHub,
    Calendar,
}

impl ServiceKind {
    pub const ALL: [Self; 3] = [Self::Mail, Self::GitHub, Self::Calendar];
    pub fn default_service(self) -> Service {
        match self {
            Self::Mail => Gmail,
            Self::GitHub => GitHub,
            Self::Calendar => GoogleCalendar,
        }
    }
    pub fn matches(self, s: Service) -> bool {
        match self {
            Self::Mail => matches!(s, Gmail | Outlook),
            Self::GitHub => s == GitHub,
            Self::Calendar => matches!(s, GoogleCalendar | MicrosoftCalendar),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Mail => tr("Mail"),
            Self::GitHub => "GitHub",
            Self::Calendar => tr("Calendar"),
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Access {
    pub service: Service,
    pub visible: bool,
    pub linked: bool,
    #[serde(default)]
    pub size: Option<TileSize>,
    #[serde(default)]
    pub style: Option<TileStyle>,
    #[serde(default)]
    pub show_label: Option<bool>,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Layout {
    pub next: u32,
    pub accounts: BTreeMap<u32, Access>,
    pub cells: BTreeMap<String, BTreeMap<u32, Point>>,
    pub files: Arrangements,
    pub hidden: bool,
    pub size: TileSize,
    pub style: TileStyle,
    #[serde(default = "yes")]
    pub show_label: bool,
    pub initialized: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            next: 0,
            accounts: BTreeMap::new(),
            cells: BTreeMap::new(),
            files: Arrangements::default(),
            hidden: false,
            size: TileSize::Medium,
            style: TileStyle::Clean,
            show_label: true,
            initialized: false,
        }
    }
}
impl Layout {
    pub fn add(&mut self, service: Service) -> Option<u32> {
        if self.accounts.len() >= 32 {
            return None;
        }
        self.next = self.next.max(3).checked_add(1)?;
        self.initialized = true;
        self.accounts.insert(self.next, Access { service, visible: true, linked: false, size: None, style: None, show_label: None });
        Some(self.next)
    }
    pub fn remove(&mut self, id: u32) {
        self.initialized = true;
        if let Some(a) = self.accounts.get_mut(&id) {
            a.visible = false;
        }
        self.prune(id);
    }
    pub fn unlink(&mut self, id: u32) {
        if let Some(a) = self.accounts.get_mut(&id) {
            a.linked = false;
        }
        self.prune(id);
    }
    pub fn tile_size(&self, id: u32) -> TileSize {
        self.accounts.get(&id).and_then(|a| a.size).unwrap_or(self.size)
    }
    pub fn tile_style(&self, id: u32) -> TileStyle {
        self.accounts.get(&id).and_then(|a| a.style).unwrap_or(self.style)
    }
    pub fn tile_label(&self, id: u32) -> bool {
        self.accounts.get(&id).and_then(|a| a.show_label).unwrap_or(self.show_label)
    }
    pub fn has_visible(&self, kind: ServiceKind) -> bool {
        !self.hidden && self.accounts.values().any(|a| a.visible && kind.matches(a.service))
    }
    pub fn set_kind_visible(&mut self, kind: ServiceKind, on: bool) {
        self.initialized = true;
        if on {
            self.hidden = false;
            let mut restored = false;
            for a in self.accounts.values_mut().filter(|a| kind.matches(a.service)) {
                a.visible = true;
                restored = true;
            }
            if !restored {
                let _ = self.add(kind.default_service());
            }
        } else {
            let ids: Vec<u32> = self.accounts.iter().filter(|(_, a)| kind.matches(a.service)).map(|(&id, _)| id).collect();
            for id in ids {
                self.remove(id);
            }
        }
    }
    pub fn set_global_size(&mut self, size: TileSize) {
        self.size = size;
        for a in self.accounts.values_mut() {
            a.size = None;
        }
    }
    pub fn set_global_style(&mut self, style: TileStyle) {
        self.style = style;
        for a in self.accounts.values_mut() {
            a.style = None;
        }
    }
    pub fn set_global_label(&mut self, on: bool) {
        self.show_label = on;
        for a in self.accounts.values_mut() {
            a.show_label = None;
        }
    }
    fn prune(&mut self, id: u32) {
        if self.accounts.get(&id).is_some_and(|a| !a.visible && !a.linked) {
            self.accounts.remove(&id);
            for cells in self.cells.values_mut() {
                cells.remove(&id);
            }
        }
    }
}

pub type Point = (i32, i32);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub dpi: i32,
}
impl Area {
    pub fn scale(self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }
    pub fn contains(self, (x, y): Point) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn overlaps(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }
    pub fn center(self) -> Point {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn cell(self, p: Point) -> Self {
        self.cell_for(p, TileSize::Medium, true)
    }
    pub fn cell_for(self, p: Point, size: TileSize, show_label: bool) -> Self {
        let (bw, bh, _, _) = size.metrics(show_label);
        let (w, h) = (self.scale(bw).max(1), self.scale(bh).max(1));
        let axis = |v: i32, base: i32, span: i32, step: i32| base + ((v.saturating_sub(base) / step).clamp(0, (span / step - 1).max(0))) * step;
        Self { x: axis(p.0, self.x, self.w, w), y: axis(p.1, self.y, self.h, h), w, h, dpi: self.dpi }
    }
    pub fn panel(self, owner: Self) -> Self {
        let gap = self.scale(10);
        let w = self.scale(404).min(self.w);
        let h = self.scale(396).min(self.h);
        let x = if owner.x + owner.w + gap + w <= self.x + self.w { owner.x + owner.w + gap } else { owner.x - w - gap };
        Self { x: x.clamp(self.x, self.x + self.w - w), y: owner.y.clamp(self.y, self.y + self.h - h), w, h, dpi: self.dpi }
    }
}
/// Honour explicit positions before packing new items. Never cover a shell drop target.
pub fn arrange(areas: &[Area], ids: &[u32], saved: &BTreeMap<u32, Point>, occupied: &[Area]) -> BTreeMap<u32, Area> {
    arrange_for(areas, ids, saved, occupied, |_| (TileSize::Medium, true))
}
pub fn arrange_for(areas: &[Area], ids: &[u32], saved: &BTreeMap<u32, Point>, occupied: &[Area], spec: impl Fn(u32) -> (TileSize, bool)) -> BTreeMap<u32, Area> {
    let mut result = BTreeMap::new();
    let free = |a: &Area, used: &BTreeMap<u32, Area>| !occupied.iter().chain(used.values()).any(|b| a.overlaps(*b));
    for &id in ids {
        let (size, show_label) = spec(id);
        if let Some(&p) = saved.get(&id) {
            if let Some(a) = areas.iter().find(|a| a.contains(p)) {
                let r = a.cell_for(p, size, show_label);
                if free(&r, &result) {
                    result.insert(id, r);
                }
            }
        }
    }
    for &id in ids {
        if result.contains_key(&id) {
            continue;
        }
        let (size, show_label) = spec(id);
        let mut cells = areas.iter().flat_map(|&a| {
            let c = a.cell_for((a.x, a.y), size, show_label);
            (0..a.w / c.w).flat_map(move |x| (0..a.h / c.h).map(move |y| Area { x: a.x + c.w * x, y: a.y + c.h * y, ..c }))
        });
        if let Some(r) = cells.find(|c| free(c, &result)) {
            result.insert(id, r);
        }
    }
    result
}
pub fn drop_at(cells: &BTreeMap<u32, Area>, id: u32, to: Area, occupied: &[Area]) -> Option<BTreeMap<u32, Point>> {
    if occupied.iter().any(|b| to.overlaps(*b)) {
        return None;
    }
    let old = cells.get(&id)?;
    let mut out: BTreeMap<_, _> = cells.iter().map(|(i, r)| (*i, r.center())).collect();
    let hits: Vec<u32> = cells.iter().filter(|(&other, r)| other != id && r.overlaps(to)).map(|(&other, _)| other).collect();
    if hits.len() > 1 {
        return None;
    }
    if let Some(&other) = hits.first() {
        out.insert(other, old.center());
    }
    out.insert(id, to.center());
    Some(out)
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub subtitle: String,
    pub time: String,
    pub body: String,
    pub url: Option<String>,
}
pub fn sample(s: Service, reviews: bool) -> Vec<Row> {
    let data=match s {
        Gmail|Outlook=>[
            ("Clara Montes","Propuesta de identidad visual","10:42","Hola,\r\n\r\nTe envío las dos versiones que comentamos ayer. He ajustado el contraste de la tipografía para que se lea mejor sobre fondos claros.\r\n\r\n¿Las revisamos mañana?\r\n\r\nClara"),
            ("Estudio Norte","Acceso al espacio de trabajo","09:15","El nuevo espacio de trabajo está preparado para la revisión."),
            ("Daniel Vega","Plan de la semana","08:30","El jueves revisaremos el calendario de entregas y el viernes cerraremos la primera fase."),
            ("Lucía Ríos","Notas de la reunión","08:04","He actualizado las notas con los acuerdos de esta mañana.")],
        GitHub if reviews=>[("Ajustar la búsqueda de archivos","norte / atlas  ·  #128","10:24","Revisión solicitada por Clara"),("Actualizar los estilos de texto","norte / estudio  ·  #57","09:06","Revisión solicitada por Diego"),("Simplificar el menú de inicio","norte / bruma  ·  #26","08:38","Revisión solicitada por Sofía"),("Corregir la navegación","norte / atlas  ·  #126","08:10","Revisión solicitada por Ana")],
        GitHub=>[("norte / atlas","Explorador de proyectos","Rust","Biblioteca local de proyectos."),("norte / estudio","Sistema de diseño","TypeScript","Componentes del estudio."),("norte / bruma","Cliente de escritorio","Rust","Cliente para Windows."),("norte / notas","Documentación del equipo","MDX","Notas de trabajo.")],
        _=>[("Revisión de diseño","Hoy  ·  Sala Norte","11:00","11:00 – 11:45\r\n\r\nRevisar el contraste y la navegación con teclado antes de la entrega."),("Planificación","Hoy  ·  Videollamada","13:30","13:30 – 14:00\r\n\r\nPlan de la semana."),("Sesión de producto","Mañana  ·  Estudio","09:30","09:30 – 10:30\r\n\r\nPropuestas para la próxima versión."),("Seguimiento","Mañana  ·  Sala Sur","12:00","12:00 – 12:30\r\n\r\nComprobar el progreso del proyecto.")]
    };
    data.into_iter().map(|(t, s, m, b)| Row { title: t.into(), subtitle: s.into(), time: m.into(), body: b.into(), url: None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removing_an_icon_does_not_unlink() {
        let mut l = Layout::default();
        let a = l.add(Gmail).unwrap();
        let b = l.add(Gmail).unwrap();
        l.accounts.get_mut(&a).unwrap().linked = true;
        l.remove(a);
        assert!(l.accounts[&a].linked);
        l.unlink(a);
        assert!(!l.accounts.contains_key(&a));
        assert!(l.accounts[&b].visible);
        l.unlink(b);
        assert!(l.accounts[&b].visible);
    }
    #[test]
    fn mixed_dpi_collision_swap_and_reconnect() {
        let a = Area { x: 0, y: 50, w: 960, h: 600, dpi: 96 };
        let b = Area { x: -900, y: 0, w: 900, h: 600, dpi: 144 };
        let saved = BTreeMap::from([(1, (-15, 535)), (2, (-15, 535))]);
        let blocked = [a.cell((0, 50))];
        let layout = |screens: &[Area]| arrange(screens, &[1, 2], &saved, &blocked);
        let r = layout(&[a, b]);
        assert_eq!(r[&1].w, 147);
        assert!(a.contains(layout(&[a])[&1].center()));
        assert_eq!(layout(&[a, b]), r);
        assert!(drop_at(&r, 2, blocked[0], &blocked).is_none());
        let positions = drop_at(&r, 1, r[&2], &blocked).unwrap();
        assert_eq!(positions[&2], r[&1].center());
        let panel = b.panel(r[&1]);
        assert!(panel.x >= b.x && panel.x + panel.w <= 0 && panel.y + panel.h <= 600);
    }
    #[test]
    fn individual_toggle_and_per_widget_size_and_style() {
        let mut l = Layout::default();
        let mail = l.add(Gmail).unwrap();
        let gh = l.add(GitHub).unwrap();
        assert!(l.has_visible(ServiceKind::Mail) && l.has_visible(ServiceKind::GitHub) && !l.has_visible(ServiceKind::Calendar));
        l.accounts.get_mut(&mail).unwrap().size = Some(TileSize::Large);
        l.accounts.get_mut(&gh).unwrap().style = Some(TileStyle::Card);
        assert_eq!(l.tile_size(mail), TileSize::Large);
        assert_eq!(l.tile_size(gh), TileSize::Medium);
        assert_eq!(l.tile_style(gh), TileStyle::Card);
        l.set_kind_visible(ServiceKind::Mail, false);
        assert!(!l.has_visible(ServiceKind::Mail));
        assert!(l.has_visible(ServiceKind::GitHub));
        l.set_kind_visible(ServiceKind::Calendar, true);
        assert!(l.has_visible(ServiceKind::Calendar));
        l.set_global_size(TileSize::Small);
        assert_eq!(l.tile_size(gh), TileSize::Small);
    }
}
