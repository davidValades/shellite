//! The same settings surface on both sides of a monitor boundary.
use super::*;

impl Overlay {
    pub fn sheet_scrolled(&self) -> f32 {
        self.sheet.as_ref().map_or(self.resume_settings.unwrap_or_default(), |s| s.scrolled())
    }
    pub fn expect_sheet(&mut self, scrolled: f32) {
        self.resume_settings = Some(scrolled);
    }

    // The settings across several screens. One screen has them; on the others their part is a guest.

    /// How large they are on this screen, in its own units.
    pub fn sheet_size(&self, st: &State, what: &What) -> (f32, f32) {
        views::size(st, &self.gfx.shared, self.ctx, what)
    }
    /// Where they are or would open on this screen, in pixels of the desktop.
    pub fn sheet_place(&self, st: &State, what: &What) -> Rect {
        let r = layout::middle(self.ctx, self.sheet_size(st, what)).offset(self.aside.0, self.aside.1);
        px(r, self.scale).offset(self.m.x as f32, self.m.y as f32)
    }
    fn sheet_rect(&mut self, st: &State, what: &What, to: (f32, f32)) -> Rect {
        let (size, k) = (self.sheet_size(st, what), self.scale);
        let r = rect((to.0 - self.m.x as f32) / k, (to.1 - self.m.y as f32) / k, size.0, size.1);
        let home = layout::middle(self.ctx, size);
        self.aside = (r.x - home.x, r.y - home.y);
        r
    }
    /// Put their corner at this pixel of the desktop. Nothing is painted again.
    pub fn place_sheet(&mut self, st: &State, motion: Motion, what: &What, to: (f32, f32), spring: Option<Spring>) -> Result<()> {
        let r = self.sheet_rect(st, what, to);
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let Some(s) = self.sheet.as_mut().filter(|s| s.what == *what && s.rect != r) else { return Ok(()) };
        s.update(&cx, what, r, 0, spring)?;
        self.mask(st);
        Ok(())
    }
    /// Another screen takes them over as they are. Opened here again, they are in the middle.
    pub fn give_sheet(&mut self, st: &State) -> Option<Surface> {
        let s = self.sheet.take()?;
        let _ = self.panels.Children().and_then(|k| k.Remove(&s.glass.root));
        self.aside = (0.0, 0.0);
        self.mask(st);
        Some(s)
    }
    /// Take them over from a screen of scale `from`. They are only painted again if this one has another scale.
    pub fn take_sheet(&mut self, st: &State, motion: Motion, mut s: Surface, from: f32, to: (f32, f32)) -> Result<()> {
        self.send_off(Duration::ZERO)?;
        let what = s.what.clone();
        let r = self.sheet_rect(st, &what, to);
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        s.glass.resize_overlay(self.m.w as f32, self.m.h as f32)?;
        if from == self.scale {
            // The wallpaper behind it is another one.
            s.glass.style(&self.style, &st.pal)?;
        } else {
            s.rect = r;
            s.redo(&cx, &self.style)?;
        }
        s.update(&cx, &what, r, 0, None)?;
        self.lay(&s.glass.root)?;
        self.sheet = Some(s);
        self.mask(st);
        Ok(())
    }
    /// A notification and a menu stay above the settings.
    fn lay(&self, v: &ContainerVisual) -> Result<()> {
        let above: Option<Visual> = match (&self.toast, &self.menu) {
            (Some((_, c)), _) => Some(c.visual.cast()?),
            (None, Some(m)) => Some(m.glass.root.cast()?),
            _ => None,
        };
        match above {
            Some(a) => self.panels.Children()?.InsertBelow(v, &a),
            None => self.panels.Children()?.InsertAtTop(v),
        }
    }
    pub fn just_opened(&mut self) -> bool {
        std::mem::take(&mut self.opened)
    }
    /// Show the part of the settings that reaches over to this screen. `host`: what has them, its scale and its
    /// corner. `fresh`: they open only now.
    pub fn visit(&mut self, st: &State, motion: Motion, host: (&Surface, f32, (i32, i32)), fresh: bool, spring: Option<Spring>) -> Result<()> {
        let (s, k, at) = host;
        let (dx, dy) = ((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32);
        let r = px(s.rect, k).offset(dx, dy);
        let shape = Shape { rect: r, radius: views::radius(&s.what, s.rect.h) * k };
        if self.guest.as_ref().is_some_and(|g| g.of != s.glass.content || g.scale != k) {
            self.send_off(if fresh { motion.popover().mul_f32(0.8) } else { Duration::ZERO })?;
        }
        if let Some(g) = &mut self.guest {
            if g.rect != r || g.radius != shape.radius {
                g.glass.move_to(shape, spring)?;
                g.radius = shape.radius;
                g.rect = r;
                self.mask(st);
            }
            return Ok(());
        }
        let glass = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
        if k == self.scale {
            glass.style(&self.style, &st.pal)?;
        } else {
            glass.style(&GlassStyle::new(&self.gfx, self.style.backdrop.clone(), k, Self::shadow(st))?, &st.pal)?;
        }
        let (ax, ay) = s.glass.anchor();
        glass.set_anchor(ax, ay)?;
        let now = s.glass.shape(Instant::now());
        glass.move_to(Shape { rect: now.rect.offset(dx, dy), radius: now.radius }, None)?;
        glass.move_to(shape, spring)?;
        glass.mirror(&s.glass)?;
        self.lay(&glass.root)?;
        if fresh {
            glass.pop_in(r.center_point(), motion.popover())?;
        } else {
            glass.show()?;
        }
        self.guest = Some(Guest { glass, of: s.glass.content.clone(), scale: k, rect: r, radius: shape.radius });
        self.mask(st);
        Ok(())
    }
    /// Nothing of the settings reaches over any more.
    pub fn leave_guest(&mut self, st: &State, time: Duration) -> Result<()> {
        if self.guest.is_none() {
            return Ok(());
        }
        self.send_off(time)?;
        self.mask(st);
        Ok(())
    }
    fn send_off(&mut self, time: Duration) -> Result<()> {
        let Some(g) = self.guest.take() else { return Ok(()) };
        if time.is_zero() {
            return self.panels.Children()?.Remove(&g.glass.root);
        }
        g.glass.centre()?;
        g.glass.pop_out(time)?;
        self.guests_gone.push(g.glass);
        Ok(())
    }
    /// All of the settings, in pixels of this screen, if only a part of them reaches over to it.
    pub fn guest(&self) -> Option<Rect> {
        self.guest.as_ref().map(|g| g.rect)
    }
}
