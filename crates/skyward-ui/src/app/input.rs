//! Fingers and keys: what a touch on the glass and a key going down or
//! coming up do.

use super::*;

impl App {
    pub fn touch(&mut self, mut ev: Touch, f: &Fonts, now: u64) -> Vec<Effect> {
        // A finger on the dark panel lights nothing, as on the phone's own
        // system, where the power key lights it.
        if !self.display_on {
            return Vec::new();
        }
        let finger = ev.finger();
        let down = matches!(ev, Touch::Down(..));
        // A finger coming down under the number of one never seen to lift
        // takes its place.
        if down {
            if self.finger == Some(finger) {
                self.finger = None;
                self.drag = Drag::Idle;
            }
            self.key_holds.retain(|hold| hold.finger != finger);
        }
        // A finger on the charging screen sends it away for the page, and
        // does nothing else until it lifts.
        if self.charge_shown() {
            match ev {
                Touch::Down(..) => {
                    self.dismiss_charging(now);
                    self.drag = Drag::Waking;
                    self.finger = Some(finger);
                }
                Touch::Up(_) if self.finger == Some(finger) => self.finger = None,
                Touch::Move(..) | Touch::Up(_) => {}
            }
            return Vec::new();
        }
        // A finger landing just after the panel lit only keeps it awake.
        if down && self.just_woke(now) {
            self.stir(now);
            if self.finger.is_none() {
                self.drag = Drag::Waking;
                self.finger = Some(finger);
            }
            return Vec::new();
        }
        // A single gesture owns the sheet until release; sliders never enter this path.
        let centre = self.screen() == Screen::ControlCenter;
        let handle = centre && self.frame.as_ref().is_some_and(|frame| {
            let bottom = frame.hits.iter().map(|hit| hit.rect.y + hit.rect.h).fold(0.0, f32::max);
            let cx = self.w as f32 / 2.0;
            matches!(ev, Touch::Down(_, x, y) if y >= bottom && y <= bottom + self.theme().m.dp(24.0)
                && (x - cx).abs() <= self.theme().m.dp(36.0))
        });
        match ev {
            Touch::Down(id, x, y) if self.finger.is_none()
                && (y <= self.theme().m.dp(32.0) || handle)
                && !self.split_active()
                && !matches!(self.screen(), Screen::Fastboot | Screen::CantStart | Screen::Unhandled) => {
                self.control_pull = Some((id, x, y));
                self.finger = Some(id);
                self.drag = Drag::Held;
                self.control_drag_progress = Some(if centre { self.control_transition.map_or(1.0, |t| t.progress(now)) } else { 0.0 });
                self.stir(now);
                return Vec::new();
            }
            Touch::Move(id, x, y) if self.control_pull.is_some_and(|(held, _, _)| held == id) => {
                let (_, _, start_y) = self.control_pull.unwrap();
                let (_, start_x, _) = self.control_pull.unwrap();
                let start = self.control_drag_progress.unwrap_or(0.0);
                let travel = self.theme().m.dp(260.0).min(self.h as f32 * 0.65).max(1.0);
                let dx = (x - start_x).abs();
                let dy = (y - start_y).abs();
                if dx > self.theme().m.dp(24.0) && dx > dy * 1.2 {
                    self.control_pull = None;
                    self.control_drag_progress = None;
                    self.finger = None;
                    self.drag = Drag::Idle;
                    return Vec::new();
                }
                let progress = (start + (y - start_y) / travel).clamp(0.0, 1.0);
                if !centre && progress > 0.0 {
                    self.end_turn();
                    self.open(Screen::ControlCenter);
                }
                if self.screen() == Screen::ControlCenter {
                    self.control_transition = Some(ControlTransition::held(progress));
                    self.dirty = true;
                }
                return Vec::new();
            }
            Touch::Up(id) if self.control_pull.is_some_and(|(held, _, _)| held == id) => {
                self.control_pull = None;
                self.finger = None;
                self.drag = Drag::Idle;
                self.control_drag_progress = None;
                if self.screen() == Screen::ControlCenter {
                    let progress = self.control_transition.map_or(1.0, |t| t.progress(now));
                    self.control_transition = Some(ControlTransition::settling(progress, now, progress >= 0.45));
                    self.dirty = true;
                }
                return Vec::new();
            }
            _ => (),
        }
        if self.screen() == Screen::ControlCenter && !self.split_active()
            && self.finger.is_none()
            && let Touch::Down(id, x, y) = ev
            && let Some(frame) = self.frame.as_ref()
        {
            let t = self.theme();
            let bottom = frame.hits.iter().map(|hit| hit.rect.y + hit.rect.h)
                .fold(t.m.content_top, f32::max) + t.m.dp(16.0);
            let outside = x < t.m.margin / 2.0 || x > self.w as f32 - t.m.margin / 2.0 || y > bottom;
            if outside {
                self.end_turn();
                let effects = self.act(Action::Back, now);
                self.finger = Some(id);
                self.drag = Drag::Held;
                return effects;
            }
        }
        // Controls keep their resting hit rectangles; do not activate them while moving.
        if self.screen() == Screen::ControlCenter
            && self.control_transition.is_some_and(|transition| !transition.finished(now))
        {
            match ev {
                Touch::Down(id, ..) => { self.finger = Some(id); self.drag = Drag::Held; }
                Touch::Up(id) if self.finger == Some(id) => { self.finger = None; self.drag = Drag::Idle; }
                _ => (),
            }
            return Vec::new();
        }
        // A finger on the glass puts the keys' light out, whatever a key
        // held down was doing comes to nothing, and a page sliding comes to
        // rest.
        if down {
            if self.keys {
                self.keys = false;
                self.adjusting = false;
                self.dirty = true;
            }
            self.drop_button();
            self.end_turn();
        }
        self.stir(now);
        self.keep_keys_of_page();
        // The page follows the first finger to come down off the keys; any
        // other finger only types.
        let leads = self.finger == Some(finger);
        let split = self.split_active();
        let sidebar_w = if split {
            let sp = self.split.as_mut().expect("split active");
            let sw = sp.sidebar_w as f32;
            match ev {
                // A swipe in from the edge is followed across both panes.
                _ if leads && matches!(self.drag, Drag::Edge { .. }) => {}
                Touch::Down(_, x, _) if x < sw => {
                    // The sidebar has no keys for a finger joining another.
                    if self.finger.is_some() {
                        return Vec::new();
                    }
                    self.finger = Some(finger);
                    sp.touch_sidebar = true;
                    sp.key_pane = Pane::Sidebar;
                    // A finger on the sidebar closes a list open over the
                    // page beside it.
                    self.close_menu();
                    return self.touch_sidebar(ev, now);
                }
                Touch::Down(_, x, y) => {
                    if self.finger.is_none() {
                        sp.touch_sidebar = false;
                    }
                    sp.key_pane = Pane::Detail;
                    ev = Touch::Down(finger, x - sw, y);
                }
                Touch::Move(..) if leads && sp.touch_sidebar => return self.touch_sidebar(ev, now),
                Touch::Move(_, x, y) => ev = Touch::Move(finger, x - sw, y),
                Touch::Up(_) if leads && sp.touch_sidebar => {
                    sp.touch_sidebar = false;
                    self.finger = None;
                    return self.touch_sidebar(ev, now);
                }
                Touch::Up(_) => {}
            }
            sw
        } else {
            0.0
        };
        let t = self.theme();
        let m = t.m;
        let (slop, edge) = (m.dp(8.0), m.dp(20.0));
        let scroll = self.top().1;
        let mut fx = Vec::new();
        let pressing = self.pressing();
        if leads && matches!(ev, Touch::Up(_)) {
            self.finger = None;
        }
        match ev {
            Touch::Down(_, x, y) if self.finger.is_some() => {
                if let Some((key, rect)) = self.hit_at(&t, x, y, scroll).filter(|&(action, _)| typing::is_key(action)) {
                    fx.extend(self.key_touched(finger, key, self.on_glass(key, rect, scroll), x, y, None, now));
                }
            }
            Touch::Down(_, x, y) => {
                self.tracker.clear();
                self.tracker.add(now, y);
                self.field = None;
                // Under a list open from a round button nothing answers: a
                // finger on a choice of it presses that, and one anywhere
                // else closes the list and does nothing more.
                if let Some(menu) = self.frame.as_ref().and_then(|fr| fr.menu.as_ref()) {
                    let choice = menu.hits.iter().find(|h| h.rect.contains(x, y)).map(|h| h.action);
                    self.finger = Some(finger);
                    self.drag = match choice {
                        Some(action) => Drag::Press { x, y, action: Some(action), edge: None, at: now },
                        None => {
                            self.close_menu();
                            Drag::Held
                        }
                    };
                    self.show_held();
                    return fx;
                }
                let side = if !split && x < edge {
                    Some(true)
                } else if x > m.w as f32 - edge {
                    Some(false)
                } else {
                    None
                };
                // The first page has nothing to go back to: its edges are
                // like the rest of it.
                let at_edge = side.filter(|_| self.can_edge_back());
                // A swipe in from an edge goes back over whatever the page is
                // doing: a finger landing there leaves a gliding or springing
                // page alone until it drags the page, and presses nothing.
                if at_edge.is_some() && self.in_motion(now) {
                    self.finger = Some(finger);
                    self.drag = Drag::Press { x, y, action: None, edge: at_edge, at: now };
                    return fx;
                }
                // A terminal's screen or the editor's text gliding stops
                // under a finger landing on it, which holds it to scroll on.
                let glided = self.glide.take().filter(|(glide, ..)| !glide.at(now).1);
                let history = self.frame.as_ref().and_then(|fr| fr.scrollback).filter(|(r, _)| r.contains(x, y + scroll));
                if let (Some(_), Some((_, pitch))) = (glided, history) {
                    self.finger = Some(finger);
                    self.drag = Drag::History { last: y, carry: 0.0, pitch };
                    return fx;
                }
                // Anywhere else it stops such a page and holds it; the
                // control under the finger is not pressed.
                if self.catch(now) {
                    self.finger = Some(finger);
                    self.drag = Drag::Scroll { last: y };
                    return fx;
                }
                let hit = self.hit_at(&t, x, y, scroll);
                // A finger on a key holds that key, and leaves the page to
                // the next finger.
                if let Some((key, rect)) = hit.filter(|&(action, _)| typing::is_key(action)) {
                    fx.extend(self.key_touched(finger, key, self.on_glass(key, rect, scroll), x, y, at_edge, now));
                    self.show_held();
                    return fx;
                }
                self.finger = Some(finger);
                let action = hit.map(|h| h.0);
                // A finger on a field puts the field's cursor as it lifts
                // or slides along the text.
                self.field = action.and_then(|action| self.field_of(action));
                // A row of the page darkens behind its words a moment after
                // the finger lands on it, if the finger stays.
                let row = hit
                    .filter(|&(a, r)| self.frame.as_ref().is_some_and(|fr| fr.hits.contains(&Hit { rect: r, action: a })))
                    .filter(|&(a, r)| {
                        let plain = !matches!(
                            a,
                            Action::Open(Screen::Search) | Action::Confirm(_) | Action::TypeInto(_) | Action::TypeIntoBackup(_) | Action::Caret | Action::Edit(_)
                        );
                        row_wide(&t, r) && plain
                    })
                    .map(|(_, r)| r);
                self.drag = match hit {
                    // A handle of the editor's selection is held at once.
                    Some((Action::Edit(EditPart::Handle(end)), _)) => self.grab_handle(end, x, y + scroll, now),
                    Some((Action::Slider(which), track)) => {
                        self.set_slider(&t, which, track, x);
                        Drag::Slider(which, track)
                    }
                    Some((Action::Confirm(which), track)) if self.on_knob(track, x) => {
                        let knob_x = track.x + (track.w - track.h) * self.state.confirm;
                        Drag::Confirm { which, track, grab: x - knob_x }
                    }
                    Some((Action::Pattern, _)) => {
                        self.state.pattern.clear();
                        self.trace(&t, x, y + scroll);
                        Drag::Pattern
                    }
                    _ => {
                        if let Some(rect) = row {
                            self.row_press = Some(RowPress { rect, rise: now + ROW_PRESS_DELAY_MS, fall: None });
                            self.row_art = None;
                        }
                        Drag::Press { x, y, action, edge: at_edge, at: now }
                    }
                };
            }
            Touch::Move(_, x, y) if !leads => {
                let Some(k) = self.key_holds.iter().position(|hold| hold.finger == finger) else { return fx };
                let hold = self.key_holds[k];
                let (dx, dy) = (x - hold.x, y - hold.y);
                let rect = hold.rect;
                // A finger wavering on its key keeps it; one gone further
                // has left it.
                let on_key = x >= rect.x - slop && x < rect.x + rect.w + slop && y >= rect.y - slop && y < rect.y + rect.h + slop;
                match hold.edge {
                    // A key at the edge gives way to a swipe in from there,
                    // which the page then follows.
                    Some(from_left) if self.finger.is_none() && dx.abs() > slop && dx.abs() > dy.abs() => {
                        fx.extend(self.key_left(k, now));
                        self.key_holds.remove(k);
                        self.finger = Some(finger);
                        self.drag =
                            Drag::Edge { start: hold.x + sidebar_w, from_left, armed: false, x: x + sidebar_w, cy: hold.y - m.dp(CUE_LIFT_DP) };
                        self.dirty = true;
                    }
                    _ if !on_key => fx.extend(self.key_left(k, now)),
                    _ => {}
                }
            }
            Touch::Move(_, x, y) => match std::mem::replace(&mut self.drag, Drag::Idle) {
                Drag::Press { x: x0, y: y0, action, edge: at_edge, at } => {
                    self.tracker.add(now, y);
                    let (dx, dy) = (x - x0, y - y0);
                    self.drag = match at_edge {
                        Some(from_left) if dx.abs() > slop && dx.abs() > dy.abs() => {
                            self.dirty = true;
                            Drag::Edge { start: x0 + sidebar_w, from_left, armed: false, x: x + sidebar_w, cy: y0 - m.dp(CUE_LIFT_DP) }
                        }
                        // A finger sliding along a field takes the field's
                        // cursor with it, the keyboard typing into that
                        // field from then on.
                        _ if dx.abs() > slop && dx.abs() > dy.abs() && self.field.is_some() => {
                            let field = self.field.take().expect("the finger came down on a field");
                            fx.extend(self.act(action.expect("a field answers the finger on it"), now));
                            self.drag_caret(field, x, now + CARET_CREEP_MS)
                        }
                        // A horizontal swipe can start inside a page too.
                        // Field caret handling above, and Slider/Confirm drag states,
                        // retain priority over navigation.
                        _ if !split && dx.abs() > m.dp(28.0) && dx.abs() > dy.abs() * 1.5
                            && self.can_edge_back() && !self.menu_open()
                            && !matches!(action, Some(Action::Edit(_))) => {
                            self.dirty = true;
                            Drag::Edge { start: x0 + sidebar_w, from_left: dx > 0.0,
                                armed: dx.abs() > m.dp(BACK_SWIPE_DP), x: x + sidebar_w, cy: y0 - m.dp(CUE_LIFT_DP) }
                        }
                        _ if self.screen() == Screen::Home && !split && dx.abs() > slop && dx.abs() > dy.abs() => Drag::Held,
                        // A finger sliding off a choice of a list open
                        // over the page lets the choice go, and the page
                        // under the list stays where it is.
                        _ if dy.abs() > slop && self.menu_open() => Drag::Held,
                        // The mark that shows where the editor's view
                        // stands is dragged from where the finger took it.
                        _ if dy.abs() > slop && action == Some(Action::Edit(EditPart::Thumb)) => {
                            let grab = self.thumb_grab(y0);
                            self.drag_thumb(grab, y);
                            Drag::Thumb { grab }
                        }
                        _ if dy.abs() > slop => {
                            let history = self.frame.as_ref().and_then(|fr| fr.scrollback).filter(|(r, _)| r.contains(x0, y0 + scroll));
                            if let Some((_, pitch)) = history {
                                self.scroll_history(y0, y, 0.0, pitch)
                            } else {
                                // A page still gliding or springing back is
                                // caught where it has got to; one at rest
                                // follows the finger from where it came down.
                                if !self.catch(now) {
                                    self.drag_by(y0 - y);
                                }
                                Drag::Scroll { last: y }
                            }
                        }
                        _ => Drag::Press { x: x0, y: y0, action, edge: at_edge, at },
                    };
                    if !matches!(self.drag, Drag::Press { .. }) {
                        self.let_row_go(now);
                    }
                }
                Drag::Scroll { last } => {
                    self.tracker.add(now, y);
                    self.drag_by(last - y);
                    self.drag = Drag::Scroll { last: y };
                }
                Drag::Edge { start, from_left, armed, cy, .. } => {
                    let travel = if from_left { x - start } else { start - x };
                    let ready = travel > m.dp(BACK_SWIPE_DP);
                    // A tap of the motor as the `<` appears, as the system
                    // gives.
                    if ready && !armed && self.state.vibrate {
                        fx.push(Effect::Haptic);
                    }
                    self.drag = Drag::Edge { start, from_left, armed: ready, x, cy };
                    self.dirty = true;
                }
                Drag::Slider(which, track) => {
                    self.set_slider(&t, which, track, x);
                    self.drag = Drag::Slider(which, track);
                }
                Drag::Confirm { which, track, grab } => {
                    let travel = (track.w - track.h).max(1.0);
                    self.state.confirm = ((x - grab - track.x) / travel).clamp(0.0, 1.0);
                    self.repaint_confirm(&t, f, which, track);
                    self.drag = Drag::Confirm { which, track, grab };
                }
                Drag::Pattern => {
                    self.trace(&t, x, y + scroll);
                    self.drag = Drag::Pattern;
                }
                Drag::History { last, carry, pitch } => {
                    self.tracker.add(now, y);
                    self.drag = self.scroll_history(last, y, carry, pitch);
                }
                Drag::Handle { off, next, .. } => {
                    self.move_handle(off, (x, y));
                    self.drag = Drag::Handle { off, at: (x, y), next };
                }
                Drag::Thumb { grab } => {
                    self.drag_thumb(grab, y);
                    self.drag = Drag::Thumb { grab };
                }
                Drag::Caret { field, next, .. } => self.drag = self.drag_caret(field, x, next),
                Drag::Waking => self.drag = Drag::Waking,
                Drag::Held => self.drag = Drag::Held,
                Drag::Idle => {}
            },
            Touch::Up(_) if !leads => {
                if let Some(k) = self.key_holds.iter().position(|hold| hold.finger == finger) {
                    fx.extend(self.key_lifted(k, now));
                }
            }
            Touch::Up(_) => match std::mem::replace(&mut self.drag, Drag::Idle) {
                // A tap on the editor's text, the mark that scrolls it
                // included, puts the cursor there.
                Drag::Press { x, y, action: None | Some(Action::Edit(EditPart::Thumb)), .. } if self.screen() == Screen::Editor => {
                    self.text_tapped(x, y + scroll, now)
                }
                Drag::Press { x, action: Some(a), .. } => {
                    if let Some(p) = &mut self.row_press {
                        p.lift(now);
                    }
                    let field = self.field.take();
                    fx.extend(self.act(a, now));
                    // A tap on a field also puts its cursor where the
                    // finger was.
                    if let Some(field) = field {
                        self.put_caret(&field, x);
                    }
                }
                Drag::Handle { .. } => self.drop_handle(),
                Drag::History { pitch, .. } => {
                    // A finger lifted while still moving sends the rows
                    // gliding on.
                    let speed = self.tracker.velocity(now);
                    if speed.abs() >= m.dp(MIN_FLING_DP) {
                        let speed = speed.clamp(-m.dp(MAX_FLING_DP), m.dp(MAX_FLING_DP));
                        self.glide = Some((Fling::new(now, 0.0, speed, self.px_per_dp * 160.0), pitch, 0));
                    }
                }
                Drag::Scroll { .. } if self.pull != 0.0 => {
                    // A page let go past its end springs back.
                    self.bounce = Some(Spring::new(now, motion::rubber(self.pull, self.h as f32), 0.0, 0.4));
                    self.pull = 0.0;
                    self.dirty = true;
                }
                Drag::Scroll { .. } => {
                    // A finger lifted while still moving sends the page
                    // gliding on. One lifted slower leaves it where it is,
                    // but for a search bar part folded, which settles
                    // folded or unfolded; so does one lifted in the fold
                    // whose glide would end in it too.
                    let speed = -self.tracker.velocity(now);
                    let folding = |s: f32| self.frame.as_ref().is_some_and(|fr| fr.settle(s) != s);
                    let glide = (speed.abs() >= m.dp(MIN_FLING_DP)).then(|| {
                        let speed = speed.clamp(-m.dp(MAX_FLING_DP), m.dp(MAX_FLING_DP));
                        Fling::new(now, scroll, speed, self.px_per_dp * 160.0)
                    });
                    match glide {
                        Some(glide) if !(folding(scroll) && folding(glide.at(u64::MAX).0)) => self.fling = Some(glide),
                        _ => self.settle_fold(now),
                    }
                }
                Drag::Edge { armed: true, .. } => fx.extend(self.back(now)),
                Drag::Edge { start, from_left, x, cy, .. } => {
                    // Short of going back, the cue sinks back into the edge.
                    let travel = if from_left { x - start } else { start - x };
                    let depth = widgets::back_cue_depth(&t, travel);
                    self.cue = Some((from_left, cy, Spring::new(now, depth, 0.0, 0.15)));
                    self.dirty = true;
                }
                Drag::Confirm { which, track, .. } => {
                    let done = self.state.confirm > SLID;
                    self.state.confirm = 0.0;
                    self.repaint_confirm(&t, f, which, track);
                    if done {
                        fx.extend(self.confirmed(which, now));
                    }
                }
                Drag::Pattern => fx.extend(self.drawn(now)),
                // Let go, the strength slider taps the motor as strongly as
                // it was left at.
                Drag::Slider(Slider::Vibration, _) if self.state.vibrate => fx.push(Effect::Haptic),
                _ => {}
            },
        }
        if self.pressing() != pressing {
            self.dirty = true;
        }
        self.show_held();
        fx
    }

    /// The control a finger at `x`, `y` lands on, and where it answers: on
    /// the page for one of the page's, on the glass for one held in place
    /// over it.
    fn hit_at(&self, t: &Theme, x: f32, y: f32, scroll: f32) -> Option<(Action, Rect)> {
        // The `<` stays put while the page scrolls; under the bar only it
        // answers. A pinned strip answers where it shows, over the rows
        // beneath it, and so does a docked one.
        let fr = self.frame.as_ref()?;
        // The overlay has its own controls, not the underlying page's back button.
        if self.screen() == Screen::ControlCenter && !self.split_active() {
            return fr.hits.iter().find(|hit| hit.rect.contains(x, y))
                .map(|hit| (hit.action, hit.rect));
        }
        let back = widgets::back_rect(t);
        let strip = fr.pinned.as_ref().map(|p| (p, pinned_top(t, p, scroll)));
        let on_strip = strip.filter(|&(p, top)| y >= top && y < top + p.canvas.h as f32);
        let dock = fr.dock.as_ref().map(|d| (d, self.h as f32 - d.canvas.h as f32));
        let on_dock = dock.filter(|&(_, top)| y >= top);
        let button = fr.buttons().map(|(place, _, a)| (a, widgets::button_rect(t, place))).find(|(_, r)| r.contains(x, y));
        if fr.back && back.contains(x, y) {
            Some((Action::Back, back))
        } else if let Some(button) = button {
            Some(button)
        } else if let Some((d, top)) = on_dock {
            d.hits.iter().find(|h| h.rect.contains(x, y - top)).map(|h| (h.action, Rect { y: h.rect.y + top, ..h.rect }))
        } else if let Some((p, top)) = on_strip {
            p.hits.iter().find(|h| h.rect.contains(x, y - top)).map(|h| (h.action, Rect { y: h.rect.y + top, ..h.rect }))
        } else if self.bar.on && y < widgets::bar_bottom(t) {
            None
        } else {
            // A search bar folding away answers only on what is left of it.
            fr.hit(x, y + scroll).filter(|h| fr.shown(h.rect, scroll).is_some_and(|r| r.contains(x, y))).map(|h| (h.action, h.rect))
        }
    }

    /// Where on the glass the control hit at `rect` answers: one of the
    /// page's is `scroll` above its place on the page.
    fn on_glass(&self, action: Action, rect: Rect, scroll: f32) -> Rect {
        let on_page = self.frame.as_ref().is_some_and(|fr| fr.hits.contains(&Hit { rect, action }));
        Rect { y: if on_page { rect.y - scroll } else { rect.y }, ..rect }
    }

    /// The button a finger holds down, which shows held at once: `<`, the
    /// search page's round button, or the home page's search bar.
    pub(super) fn pressing(&self) -> Option<Action> {
        let button = |a: Action| self.frame.iter().flat_map(|fr| fr.buttons()).any(|(_, _, of)| of == a);
        match self.drag {
            Drag::Press { action: Some(a @ (Action::Back | Action::CloseSearch | Action::Open(Screen::Search))), .. } => Some(a),
            Drag::Press { action: Some(a), .. } if button(a) => Some(a),
            _ => None,
        }
    }

    /// The finger left the row it held, scrolling the page or swiping: a
    /// row not darkening yet never does, and one darkening fades back.
    fn let_row_go(&mut self, now: u64) {
        if scroll::let_row_go(&mut self.row_press, &mut self.row_art, now) {
            self.dirty = true;
        }
    }

    /// No touchscreen answers: the keys work the pages, their light shown
    /// from now on.
    pub fn touchscreen_missing(&mut self) {
        self.keys = true;
        self.dirty = true;
    }

    /// A button went down. With the keys working the page, the volume keys
    /// move the light from control to control and the power key works the
    /// one lit as it comes back up; otherwise the first volume press lights
    /// a control, and the power key turns the panel off. The power key and
    /// volume down together take a screenshot instead: whichever of the two
    /// goes down first waits [`CHORD_MS`] for the other, or until it is let
    /// go, and then does what it does alone, as pressed when it went down.
    pub fn key(&mut self, key: Key, now: u64) -> Vec<Effect> {
        // Any button stops a gliding page, and brings a sliding one to rest.
        self.fling = None;
        if let Some(sp) = &mut self.split {
            sp.fling = None;
        }
        self.end_turn();
        if let Some((first, at)) = self.chord
            && matches!((first, key), (Key::Power, Key::VolumeDown) | (Key::VolumeDown, Key::Power))
            && now < at + CHORD_MS
        {
            return self.screenshot(key, now);
        }
        let mut fx = self.let_chord_go(now);
        if !self.display_on {
            // The power key lights the dark panel, and does only that, as on
            // the phone's own system; the other keys leave it dark.
            if key == Key::Power {
                self.wake(now);
            }
            self.button = Some((key, Press::Spent));
            return fx;
        }
        // A key other than power sends the charging screen away for the
        // page, and does nothing else.
        if key != Key::Power && self.charge_shown() {
            self.dismiss_charging(now);
            self.button = Some((key, Press::Spent));
            return fx;
        }
        // A button pressed just after the panel lit only keeps it awake, so
        // a power press meant to wake it does not turn it back off.
        if self.just_woke(now) {
            self.stir(now);
            self.button = Some((key, Press::Spent));
            return fx;
        }
        self.stir(now);
        if matches!(key, Key::Power | Key::VolumeDown) {
            self.chord = Some((key, now));
            return fx;
        }
        fx.extend(self.key_down(key, now, now));
        fx
    }

    /// The power key and volume down went down together: what the panel
    /// shows is saved as a picture, with a tap of the motor, and neither key
    /// does anything more until let go.
    fn screenshot(&mut self, key: Key, now: u64) -> Vec<Effect> {
        self.chord = None;
        self.stir(now);
        self.button = Some((key, Press::Spent));
        let mut fx = Vec::new();
        if self.state.vibrate {
            fx.push(Effect::Haptic);
        }
        fx.push(Effect::Screenshot { storage: self.state.place_open(Place::Storage) });
        fx
    }

    /// The key waiting for its partner in a screenshot does what it does
    /// alone `now`, as pressed when it went down.
    pub(super) fn let_chord_go(&mut self, now: u64) -> Vec<Effect> {
        match self.chord.take() {
            Some((key, at)) => self.key_down(key, at, now),
            None => Vec::new(),
        }
    }

    /// What a button that went down `at` does on its own, `now`: a key
    /// held is timed from when it went down, the screen goes off from now.
    fn key_down(&mut self, key: Key, at: u64, now: u64) -> Vec<Effect> {
        match key {
            Key::Back => {
                self.button = Some((key, Press::Spent));
                self.act(Action::Back, at)
            }
            Key::VolumeUp | Key::VolumeDown => {
                let down = key == Key::VolumeDown;
                self.button = Some((key, Press::Volume { down, next: at + REPEAT_DELAY_MS }));
                self.volume(down, at)
            }
            // A press before the page it lands on is drawn is lost, rather
            // than taken for one on nothing.
            Key::Power if self.keys && self.pane_frame(self.focus_pane()).is_none() => {
                self.button = Some((key, Press::Spent));
                Vec::new()
            }
            Key::Power => {
                self.dirty = true;
                let pane = self.focus_pane();
                match self.keys.then(|| self.lit_on(pane)).flatten() {
                    // Held on a swipe-to-confirm control, the key slides
                    // its knob along as a finger would.
                    Some(Spot { stop: Stop::Hit(Action::Confirm(which)), rect, .. }) => {
                        self.button = Some((key, Press::Slide { which, track: rect, at }))
                    }
                    Some(spot) => self.button = Some((key, Press::Power { pane, spot, at })),
                    // Turning the screen off, the key ticks the motor.
                    None => {
                        self.button = Some((key, Press::Spent));
                        self.sleep(now);
                        return vec![Effect::Ticks];
                    }
                }
                Vec::new()
            }
        }
    }

    /// A button came back up: the power key works the control it went down
    /// on, or confirms with the knob it slid far enough. Let go before its
    /// partner in a screenshot came, the key waiting for it first does what
    /// it does alone.
    pub fn key_up(&mut self, key: Key, now: u64) -> Vec<Effect> {
        let mut fx = match self.chord {
            Some((first, _)) if first == key => self.let_chord_go(now),
            _ => Vec::new(),
        };
        let Some((down, press)) = self.button else { return fx };
        if down != key {
            return fx;
        }
        self.button = None;
        self.dirty = true;
        match press {
            Press::Power { pane, spot, .. } => fx.extend(self.work(pane, spot, now)),
            Press::Slide { which, track, .. } => {
                let done = self.state.confirm > SLID;
                self.let_knob_go(which, track);
                if done {
                    fx.extend(self.confirmed(which, now));
                } else {
                    self.say(self.state.lang.pick(texts::toast::HOLD_POWER), now);
                }
            }
            Press::Volume { .. } | Press::Spent => {}
        }
        fx
    }

    /// Whatever the button held down was doing comes to nothing until it is
    /// let go: a knob it slid goes back.
    pub(super) fn drop_button(&mut self) {
        let Some((key, press)) = self.button else { return };
        if let Press::Slide { which, track, .. } = press {
            self.let_knob_go(which, track);
        }
        self.button = Some((key, Press::Spent));
    }

    /// Let go of a swipe-to-confirm control's knob, which goes back to the
    /// start of its track.
    fn let_knob_go(&mut self, which: Confirm, track: Rect) {
        self.state.confirm = 0.0;
        self.knob = Some((which, track));
        self.dirty = true;
    }

    fn on_knob(&self, track: Rect, x: f32) -> bool {
        let knob_x = track.x + (track.w - track.h) * self.state.confirm;
        x >= knob_x && x <= knob_x + track.h
    }

    fn repaint_confirm(&mut self, t: &Theme, f: &Fonts, which: Confirm, track: Rect) {
        self.paint_knob(t, f, which, track);
        self.dirty = true;
    }

    /// Draw the swipe-to-confirm control at `track` on the page again, its
    /// knob where it has come to.
    pub(super) fn paint_knob(&mut self, t: &Theme, f: &Fonts, which: Confirm, track: Rect) {
        let (label, danger) = pages::confirm_label(which, &self.state);
        if let Some(fr) = self.frame.as_mut() {
            let background = if self.state.wallpaper.is_some() { t.pal.bg.with_alpha(0) } else { t.pal.bg };
            fr.canvas.fill_rect(track.x, track.y, track.w, track.h, background);
            widgets::confirm(&mut fr.canvas, t, f, track.y, label, danger, self.state.confirm);
        }
        self.layer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;
    use crate::color::over;

    #[test]
    fn a_row_held_darkens_behind_its_words_a_moment_after_the_finger_lands() {
        let (f, i) = (fonts(), info());
        let t = Theme::light(W, H, PPD);
        let mut app = App::new(Screen::Home, W, H, PPD);
        let mut c = Canvas::new(W, H);
        let row = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::Open(Screen::Mount)).expect("on the home page").rect;
        // The card between the row's words and its arrow.
        let (x, y) = (W as f32 * 0.6, row.y + row.h / 2.0);
        app.compose(&mut c, &f, &i, "12:00", 0);
        let ink = darkest(&c, row);
        assert_eq!(grey_at(&c, x, y), t.pal.card.r);

        app.touch(Touch::Down(0, x, y), &f, 1000);
        let rise = 1000 + ROW_PRESS_DELAY_MS;
        assert_eq!(app.deadline(1000), Some(rise), "nothing moves until the row starts darkening");
        app.compose(&mut c, &f, &i, "12:00", 1000);
        assert!(app.row_art.is_none(), "a finger that may yet scroll does not wait for the row drawn held down");
        app.compose(&mut c, &f, &i, "12:00", rise);
        assert_eq!(grey_at(&c, x, y), t.pal.card.r, "it has not started yet");
        app.compose(&mut c, &f, &i, "12:00", rise + 30);
        let partway = grey_at(&c, x, y);
        assert!(partway < 255 && partway > 225, "darkening after 30 ms: {partway}");
        app.compose(&mut c, &f, &i, "12:00", 2000);
        assert_eq!(grey_at(&c, x, y), 225, "as dark as the stock settings' row held down");
        assert_eq!(darkest(&c, row), ink, "its words keep their ink");
        assert_ne!(app.deadline(2000), Some(0), "held still, nothing moves");

        // The finger moves on to scroll: the row fades back.
        app.touch(Touch::Move(0, x, y + t.m.dp(30.0)), &f, 2100);
        assert_eq!(app.deadline(2100), Some(0));
        app.touch(Touch::Up(0), &f, 2200);
        app.tick(3000);
        assert!(app.row_press.is_none() && app.row_art.is_none(), "faded, it is let go");
        assert_eq!(app.screen(), Screen::Home, "a scroll opens nothing");
    }

    #[test]
    fn a_row_scrolled_away_from_before_it_darkens_never_shows_held() {
        let (f, i) = (fonts(), info());
        let t = Theme::light(W, H, PPD);
        let mut app = App::new(Screen::Home, W, H, PPD);
        let row = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::Open(Screen::Mount)).expect("on the home page").rect;
        let (x, y) = (W as f32 * 0.6, row.y + row.h / 2.0);
        app.touch(Touch::Down(0, x, y), &f, 1000);
        app.touch(Touch::Move(0, x, y + t.m.dp(30.0)), &f, 1050);
        assert!(app.row_press.is_none());
    }

    #[test]
    fn a_row_tapped_quickly_shows_held_from_the_lift_and_fades_back() {
        let (f, i) = (fonts(), info());
        let t = Theme::light(W, H, PPD);
        let mut app = App::new(Screen::Settings, W, H, PPD);
        let mut c = Canvas::new(W, H);
        let row = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::Toggle(Switch::Vibrate)).expect("on the settings page").rect;
        let (x, y) = (W as f32 * 0.6, row.y + row.h / 2.0);
        tap_at(&mut app, &f, &i, Action::Toggle(Switch::Vibrate), 1000);
        assert!(!app.state.vibrate, "the tap worked the switch");
        app.compose(&mut c, &f, &i, "12:00", 1040);
        let held = grey_at(&c, x, y);
        assert!(held < t.pal.card.r, "held from the lift: {held}");
        app.tick(1040 + QUICK_TAP_MS + 1000);
        assert!(app.row_press.is_none(), "and let go once faded");
        app.compose(&mut c, &f, &i, "12:00", 2200);
        assert_eq!(grey_at(&c, x, y), t.pal.card.r);
    }

    #[test]
    fn the_back_control_and_the_search_buttons_darken_at_once_under_a_finger() {
        let (f, i) = (fonts(), info());
        let t = Theme::light(W, H, PPD);
        let mut c = Canvas::new(W, H);

        // `<`: a disc behind it, the `<` lighter on it.
        let mut app = opened(Screen::Mount, &f, &i);
        let (cx, cy, r) = widgets::back_disc(&t);
        let (bx, by) = widgets::back_rect(&t).centre();
        let around = Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
        app.compose(&mut c, &f, &i, "12:00", 5000);
        assert_eq!(grey_at(&c, cx + r * 0.6, cy), t.pal.bg.r);
        assert_eq!(darkest(&c, around), 0);
        app.touch(Touch::Down(0, bx, by), &f, 6000);
        app.compose(&mut c, &f, &i, "12:00", 6000);
        let disc = over(t.pal.button_press, t.pal.bg).r;
        assert_eq!(grey_at(&c, cx + r * 0.6, cy), disc, "darker at once");
        let arrow = darkest(&c, around);
        assert!(arrow.abs_diff(85) <= 2, "the stock `<` held down is 85, not {arrow}");
        // A finger moving off lets it go.
        app.touch(Touch::Move(0, bx, by + t.m.dp(40.0)), &f, 6050);
        app.compose(&mut c, &f, &i, "12:00", 6050);
        assert_eq!(grey_at(&c, cx + r * 0.6, cy), t.pal.bg.r);
        app.touch(Touch::Up(0), &f, 6100);
        assert_eq!(app.screen(), Screen::Mount);

        // The search page's round button.
        let mut app = App::new(Screen::Search, W, H, PPD);
        app.frame(&f, &i);
        let (_, button) = widgets::search_layout(&t);
        let (x, y) = button.centre();
        app.touch(Touch::Down(0, x, y), &f, 1000);
        app.compose(&mut c, &f, &i, "12:00", 1000);
        assert_eq!(grey_at(&c, x, y + button.h * 0.35), over(t.pal.button_press, t.pal.search).r);
        let cross = darkest(&c, button);
        assert!(cross.abs_diff(70) <= 2, "the stock cross held down is 70, not {cross}");

        // The home page's search bar, clear of its words.
        let mut app = App::new(Screen::Home, W, H, PPD);
        let bar = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::Open(Screen::Search)).expect("on the home page").rect;
        let (x, y) = (bar.x + bar.w * 0.8, bar.y + bar.h / 2.0);
        app.touch(Touch::Down(0, x, y), &f, 1000);
        app.compose(&mut c, &f, &i, "12:00", 1000);
        assert_eq!(grey_at(&c, x, y), over(t.pal.button_press, t.pal.search).r);
    }

    #[test]
    fn swipe_from_the_left_edge_goes_back() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Reboot, &f, &i);
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        app.touch(Touch::Move(0, 90.0, 1605.0), &f, 0);
        app.touch(Touch::Move(0, 320.0, 1610.0), &f, 0);
        app.touch(Touch::Up(0), &f, 0);
        assert_eq!(app.screen(), Screen::Home);
    }

    #[test]
    fn a_short_edge_swipe_does_not_go_back() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Reboot, &f, &i);
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        app.touch(Touch::Move(0, 80.0, 1600.0), &f, 0);
        app.touch(Touch::Up(0), &f, 0);
        assert_eq!(app.screen(), Screen::Reboot);
    }

    #[test]
    fn the_first_page_has_no_edge_swipe_back() {
        let f = fonts();
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        app.touch(Touch::Move(0, 80.0, 1600.0), &f, 8);
        assert!(app.touch(Touch::Move(0, 400.0, 1600.0), &f, 16).is_empty(), "no tap of the motor");
        assert!(!matches!(app.drag, Drag::Edge { .. }), "no cue");
        app.touch(Touch::Up(0), &f, 24);
        assert_eq!(app.screen(), Screen::Home);
        assert_eq!(app.deadline(24), app.idle_due(), "nothing left on screen to settle");
    }

    #[test]
    fn the_back_cue_taps_once_as_it_arms_and_sinks_when_let_go() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Reboot, &f, &i);
        let ready = app.theme().m.dp(BACK_SWIPE_DP);
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        assert!(app.touch(Touch::Move(0, 80.0, 1600.0), &f, 8).is_empty());
        assert_eq!(app.touch(Touch::Move(0, 20.0 + ready, 1600.0), &f, 16), vec![Effect::Haptic]);
        assert!(app.touch(Touch::Move(0, 60.0 + ready, 1600.0), &f, 24).is_empty(), "one tap while armed");
        app.touch(Touch::Move(0, 40.0, 1600.0), &f, 32);
        app.touch(Touch::Up(0), &f, 40);
        assert_eq!(app.screen(), Screen::Reboot, "pulled back in, it does not go back");
        assert_eq!(app.deadline(40), Some(0), "the cue is sinking back");
        app.tick(1000);
        assert_eq!(app.deadline(1000), app.idle_due());
    }

    #[test]
    fn the_back_cue_stays_quiet_with_touch_vibration_off() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Reboot, &f, &i);
        app.state.vibrate = false;
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        app.touch(Touch::Move(0, 80.0, 1600.0), &f, 8);
        assert!(app.touch(Touch::Move(0, 400.0, 1600.0), &f, 16).is_empty());
    }

    #[test]
    fn the_back_cue_keeps_to_the_height_the_swipe_began_at() {
        let (f, i) = (fonts(), info());
        let mut app = opened(Screen::Reboot, &f, &i);
        let at = 1600.0 - app.theme().m.dp(CUE_LIFT_DP);
        app.touch(Touch::Down(0, 10.0, 1600.0), &f, 0);
        app.touch(Touch::Move(0, 80.0, 1610.0), &f, 8);
        app.touch(Touch::Move(0, 200.0, 1300.0), &f, 16);
        app.touch(Touch::Move(0, 150.0, 1900.0), &f, 24);
        let Drag::Edge { cy, .. } = app.drag else { panic!("still swiping in from the edge") };
        assert_eq!(cy, at, "the finger wandered up and down");
        app.touch(Touch::Move(0, 40.0, 2100.0), &f, 32);
        app.touch(Touch::Up(0), &f, 40);
        assert_eq!(app.cue.as_ref().map(|c| c.1), Some(at), "it sinks back where it was");
    }
}

#[cfg(test)]
mod control_centre_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn pull_down_opens_and_title_swipe_closes_without_tapping_page() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.frame(&f, &i);
        let dp = app.theme().m;
        let x = W as f32 / 2.0;
        app.touch(Touch::Down(0, x, dp.dp(12.0)), &f, 1000);
        app.touch(Touch::Move(0, x, dp.dp(80.0)), &f, 1100);
        app.touch(Touch::Up(0), &f, 1200);
        assert_eq!(app.screen(), Screen::ControlCenter);
        app.frame(&f, &i);
        app.touch(Touch::Down(0, x, dp.dp(28.0)), &f, 2000);
        app.touch(Touch::Move(0, x, -dp.dp(40.0)), &f, 2100);
        app.touch(Touch::Up(0), &f, 2200);
        assert_eq!(app.screen(), Screen::ControlCenter);
        app.tick(2300);
        assert_eq!(app.screen(), Screen::Home);
    }
    #[test]
    fn centre_buttons_are_below_swipe_zone() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::ControlCenter, W, H, PPD);
        let limit = app.theme().m.dp(32.0);
        let frame = app.frame(&f, &i);
        for action in [Action::ControlScreenshot, Action::ControlSleep, Action::Open(Screen::Settings), Action::ControlWlan] {
            let hit = frame.hits.iter().find(|h| h.action == action).unwrap();
            assert!(hit.rect.y > limit);
        }
    }
}

#[cfg(test)]
mod control_action_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn control_screenshot_returns_to_underlying_page() {
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.open(Screen::ControlCenter);
        let effects = app.act(Action::ControlScreenshot, 1000);
        assert_eq!(app.screen(), Screen::Home);
        assert_eq!(effects, vec![Effect::ControlScreenshot { storage: false }]);
        assert!(app.turn.is_none());
        assert!(app.morph.is_none());
        assert!(app.backdrop.is_none());
    }
    #[test]
    fn control_sleep_returns_home_and_turns_display_off() {
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.open(Screen::ControlCenter);
        app.act(Action::ControlSleep, 1000);
        assert_eq!(app.screen(), Screen::Home);
        assert!(!app.display_on());
    }
    #[test]
    fn control_actions_do_not_pop_the_only_page() {
        let mut app = App::new(Screen::ControlCenter, W, H, PPD);
        app.act(Action::ControlScreenshot, 1000);
        assert_eq!(app.stack.len(), 1);
        app.act(Action::ControlSleep, 2000);
        assert_eq!(app.stack.len(), 1);
    }
}

#[cfg(test)]
mod control_wifi_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn shortcut_uses_existing_wifi_state_machine() {
        let mut app=App::new(Screen::Home,W,H,PPD);
        app.state.wlan=Some(Wlan::default());
        assert_eq!(app.act(Action::ControlWlan,1000),vec![Effect::Wlan(true)]);
        assert!(matches!(app.state.wlan.as_ref().unwrap().power,Power::Starting));
        assert_eq!(app.act(Action::ControlWlan,2000),vec![Effect::Wlan(false)]);
        assert!(matches!(app.state.wlan.as_ref().unwrap().power,Power::Off));
    }
    #[test]
    fn absent_wifi_does_not_panic_or_start_a_worker() {
        let mut app=App::new(Screen::Home,W,H,PPD);
        app.state.wlan=None;
        assert!(app.act(Action::ControlWlan,1000).is_empty());
    }
}

#[cfg(test)]
mod application_directory_tests {
    use super::*;
    use crate::app::testing::*;
    fn package(path: &str) -> skyward_app_records::Package {
        skyward_app_records::Package { name: "com.example.app".into(), label: None, version: "1".into(), code_path: path.into(), category: skyward_app_records::Category::User, installed_ms: None, updated_ms: None }
    }
    #[test]
    fn apk_path_opens_parent_and_resets_file_selection() {
        let mut app=App::new(Screen::ApplicationInfo,W,H,PPD);
        app.state.applications=Ok(vec![package("/data/app/example/base.apk")]);
        assert_eq!(app.act(Action::OpenApplicationDirectory,1000),vec![Effect::ReadDir("/data/app/example".into())]);
        assert_eq!(app.screen(),Screen::Files);
        assert_eq!(app.state.files.path,"/data/app/example");
        assert!(app.state.ticked.is_none() && app.state.clip.is_none());
    }
    #[test]
    fn relative_and_parent_paths_do_not_open_file_manager() {
        for path in ["data/app/example", "/data/app/../system"] {
            let mut app=App::new(Screen::ApplicationInfo,W,H,PPD);
            app.state.applications=Ok(vec![package(path)]);
            assert!(app.act(Action::OpenApplicationDirectory,1000).is_empty());
            assert_eq!(app.screen(),Screen::ApplicationInfo);
        }
    }
}

#[cfg(test)]
mod control_overlay_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn outside_tap_closes_and_release_does_not_activate_underlying_page() {
        let (f,i)=(fonts(),info());
        let mut app=App::new(Screen::Home,W,H,PPD);
        app.open(Screen::ControlCenter);
        let bottom=app.frame(&f,&i).hits.iter().map(|h|h.rect.y+h.rect.h).fold(0.0,f32::max);
        let y=bottom+app.theme().m.dp(40.0);
        app.touch(Touch::Down(0,W as f32/2.0,y),&f,1000);
        assert_eq!(app.screen(),Screen::ControlCenter);
        app.touch(Touch::Up(0),&f,1010);
        assert_eq!(app.screen(),Screen::ControlCenter);
        app.tick(2000);
        assert_eq!(app.screen(),Screen::Home);
        assert!(app.control_transition.is_none());
    }
    #[test]
    fn repeated_composition_does_not_accumulate_background_dimming() {
        let (f,i)=(fonts(),info());
        let mut app=App::new(Screen::Home,W,H,PPD);
        let mut canvas=Canvas::new(W,H);
        app.compose(&mut canvas,&f,&i,"12:00",1000);
        app.open(Screen::ControlCenter);
        app.compose(&mut canvas,&f,&i,"12:00",2000);
        let first=canvas.data.clone();
        app.compose(&mut canvas,&f,&i,"12:00",2000);
        assert_eq!(canvas.data,first);
        app.act(Action::ControlScreenshot,2100);
        app.compose(&mut canvas,&f,&i,"12:00",2200);
        assert!(app.control_background.is_none());
    }
}


#[cfg(test)]
mod control_transition_integration_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn moving_controls_ignore_touches_and_release_does_not_change_wifi() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.state.wlan = Some(Wlan::default());
        let mut canvas = Canvas::new(W, H);
        app.compose(&mut canvas, &f, &i, "12:00", 1000);
        app.open(Screen::ControlCenter);
        app.compose(&mut canvas, &f, &i, "12:00", 2000);
        let rect = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::ControlWlan).unwrap().rect;
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        assert!(app.touch(Touch::Down(4, x, y), &f, 2040).is_empty());
        app.tick(2200);
        assert!(app.touch(Touch::Up(4), &f, 2210).is_empty());
        assert!(matches!(app.state.wlan.as_ref().unwrap().power, Power::Off));
    }
    #[test]
    fn closing_waits_for_animation_and_consumes_late_release() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        let mut canvas = Canvas::new(W, H);
        app.compose(&mut canvas, &f, &i, "12:00", 1000);
        app.open(Screen::ControlCenter);
        app.compose(&mut canvas, &f, &i, "12:00", 2000);
        app.touch(Touch::Down(7, 0.0, H as f32 - 1.0), &f, 2050);
        assert_eq!(app.screen(), Screen::ControlCenter);
        app.tick(2300);
        assert_eq!(app.screen(), Screen::Home);
        assert!(app.touch(Touch::Up(7), &f, 2310).is_empty());
        assert_eq!(app.screen(), Screen::Home);
    }
    #[test]
    fn short_screen_composition_only_reads_held_rows() {
        let (f, i) = (fonts(), info());
        let height = 400;
        let mut app = App::new(Screen::Home, W, height, PPD);
        let mut canvas = Canvas::new(W, height);
        app.compose(&mut canvas, &f, &i, "12:00", 1000);
        app.open(Screen::ControlCenter);
        for now in [2000, 2040, 2100, 2180] {
            app.compose(&mut canvas, &f, &i, "12:00", now);
        }
        app.tick(2200);
        assert!(app.control_transition.is_none());
    }
}

#[cfg(test)]
mod control_size_matrix_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn compact_controls_accept_touches_without_cross_changing_sliders() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, 720, 400, 2.0);
        app.state.wlan = Some(Wlan::default());
        app.open(Screen::ControlCenter);
        let mut canvas = Canvas::new(720, 400);
        app.compose(&mut canvas, &f, &i, "12:00", 1000);
        app.tick(1300);
        for (number, which) in [Slider::Brightness, Slider::Vibration].into_iter().enumerate() {
            let before_brightness = app.state.brightness;
            let before_vibration = app.state.vibration;
            let rect = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::Slider(which)).unwrap().rect;
            let now = 2000 + number as u64 * 1000;
            app.touch(Touch::Down(0, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0), &f, now);
            app.touch(Touch::Move(0, rect.x + rect.w - 1.0, rect.y + rect.h / 2.0), &f, now + 30);
            app.touch(Touch::Up(0), &f, now + 60);
            match which {
                Slider::Brightness => {
                    assert!(app.state.brightness > before_brightness);
                    assert_eq!(app.state.vibration, before_vibration);
                }
                Slider::Vibration => {
                    assert!(app.state.vibration > before_vibration);
                    assert_eq!(app.state.brightness, before_brightness);
                }
                _ => unreachable!(),
            }
        }
        let rect = app.frame(&f, &i).hits.iter().find(|h| h.action == Action::ControlWlan).unwrap().rect;
        app.touch(Touch::Down(0, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0), &f, 5000);
        let effects = app.touch(Touch::Up(0), &f, 5100);
        assert!(effects.contains(&Effect::Wlan(true)));
    }

    #[test]
    fn control_sliders_are_reachable_in_short_and_landscape_viewports() {
        let (f, i) = (fonts(), info());
        for (width, height) in [(720, 400), (1600, 720)] {
            let mut app = App::new(Screen::Home, width, height, 2.0);
            app.open(Screen::ControlCenter);
            let frame = app.frame(&f, &i);
            for action in [Action::Slider(Slider::Brightness), Action::Slider(Slider::Vibration)] {
                let rect = frame.hits.iter().find(|h| h.action == action).unwrap().rect;
                assert!(rect.y >= 0.0 && rect.y + rect.h <= height as f32,
                    "{width}x{height}: {action:?} outside viewport: {rect:?}");
            }
        }
    }

    #[test]
    fn control_composes_at_portrait_landscape_short_and_tablet_sizes() {
        let (f, i) = (fonts(), info());
        for (width, height, density) in [(720, 1600, 2.0), (1600, 720, 2.0), (720, 400, 2.0), (1680, 1040, 2.0)] {
            let mut app = App::new(Screen::Home, width, height, density);
            let mut canvas = Canvas::new(width, height);
            app.compose(&mut canvas, &f, &i, "12:00", 1000);
            app.open(Screen::ControlCenter);
            for now in [2000, 2080, 2200] {
                app.tick(now);
                app.compose(&mut canvas, &f, &i, "12:00", now);
            }
            let frame = app.frame(&f, &i);
            for hit in &frame.hits {
                assert!(hit.rect.x.is_finite() && hit.rect.y.is_finite());
                assert!(hit.rect.w > 0.0 && hit.rect.h > 0.0);
            }
            assert_eq!(canvas.data.len(), width as usize * height as usize * 4);
        }
    }
}
#[cfg(test)]
mod control_transparency_regression {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn control_preserves_pattern_outside_and_inside_panel_in_banded_rendering() {
        let (f, i) = (fonts(), info());
        let mut images = Vec::new();
        for bg in [Rgba::rgb(180, 50, 40), Rgba::rgb(30, 90, 190)] {
            let mut app = App::new(Screen::Home, W, H, PPD);
            let mut canvas = Canvas::filled(W, H, bg);
            app.open(Screen::ControlCenter);
            app.compose(&mut canvas, &f, &i, "12:00", 1000);
            app.tick(1300);
            app.compose(&mut canvas, &f, &i, "12:00", 1300);
            let stable = canvas.data.clone();
            app.compose(&mut canvas, &f, &i, "12:00", 1300);
            assert_eq!(canvas.data, stable, "composition must not accumulate dimming");
            let t = app.theme();
            let frame = app.frame(&f, &i);
            let wifi = frame.hits.iter().find(|h| h.action == Action::ControlWlan).unwrap().rect;
            assert!(wifi.y <= t.m.dp(48.0), "controls start below status bar, not the large title");
            let outside = ((H as usize - 20) * W as usize + W as usize / 2) * 4;
            let inside = (t.m.dp(36.0) as usize * W as usize + W as usize / 2) * 4;
            assert_eq!(canvas.data[outside + 3], 255, "screen remains opaque after blending");
            assert_ne!(&canvas.data[outside..outside+3], &[0,0,0]);
            images.push((canvas.data[outside..outside+4].to_vec(), canvas.data[inside..inside+4].to_vec()));
        }
        assert_ne!(images[0].0, images[1].0, "outside must retain underlying page colours");
        assert_ne!(images[0].1, images[1].1, "panel gap must retain underlying page colours");
    }
}

#[cfg(test)]
mod control_follow_gesture_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn short_pull_is_held_until_release_then_returns_home() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        let mut canvas = Canvas::new(W, H);
        app.compose(&mut canvas, &f, &i, "12:00", 1000);
        let x = W as f32 / 2.0;
        let start = app.theme().m.dp(12.0);
        app.touch(Touch::Down(3, x, start), &f, 2000);
        app.touch(Touch::Move(3, x, start + app.theme().m.dp(40.0)), &f, 2040);
        let progress = app.control_transition.unwrap().progress(2040);
        assert!(progress > 0.0 && progress < 0.45);
        app.tick(2600);
        assert_eq!(app.control_transition.unwrap().progress(2600), progress);
        assert_eq!(app.screen(), Screen::ControlCenter);
        app.touch(Touch::Up(3), &f, 2700);
        app.tick(3100);
        assert_eq!(app.screen(), Screen::Home);
    }
    #[test]
    fn long_pull_opens_and_bottom_handle_closes() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        let x = W as f32 / 2.0;
        let start = app.theme().m.dp(12.0);
        let distance = app.theme().m.dp(260.0);
        app.touch(Touch::Down(5, x, start), &f, 1000);
        app.touch(Touch::Move(5, x, start + distance), &f, 1200);
        app.touch(Touch::Up(5), &f, 1250);
        app.tick(1600);
        assert_eq!(app.screen(), Screen::ControlCenter);
        let bottom = app.frame(&f, &i).hits.iter().map(|hit| hit.rect.y + hit.rect.h).fold(0.0, f32::max);
        app.touch(Touch::Down(6, x, bottom + app.theme().m.dp(8.0)), &f, 2000);
        app.touch(Touch::Move(6, x, bottom - distance), &f, 2200);
        app.touch(Touch::Up(6), &f, 2250);
        app.tick(2600);
        assert_eq!(app.screen(), Screen::Home);
    }
}

#[cfg(test)]
mod control_follow_safety_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn horizontal_top_motion_does_not_open_or_drag_sheet() {
        let (f, _) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.touch(Touch::Down(1, 200.0, 12.0), &f, 1000);
        app.touch(Touch::Move(1, 500.0, 15.0), &f, 1050);
        app.touch(Touch::Up(1), &f, 1100);
        assert_eq!(app.screen(), Screen::Home);
        assert!(app.control_transition.is_none());
    }
    #[test]
    fn second_finger_cannot_take_over_sheet_handle() {
        let (f, _) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.touch(Touch::Down(1, 200.0, 12.0), &f, 1000);
        app.touch(Touch::Move(1, 200.0, 180.0), &f, 1100);
        let progress = app.control_transition.unwrap().progress(1100);
        app.touch(Touch::Down(2, 300.0, 20.0), &f, 1110);
        app.touch(Touch::Move(2, 300.0, 340.0), &f, 1120);
        assert_eq!(app.control_transition.unwrap().progress(1120), progress);
        app.touch(Touch::Up(1), &f, 1200);
        app.tick(1500);
    }
}

#[cfg(test)]
mod control_follow_cleanup_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn screenshots_and_sleep_clear_an_in_progress_pull() {
        let (f, _) = (fonts(), info());
        for action in [Action::ControlScreenshot, Action::ControlSleep] {
            let mut app = App::new(Screen::Home, W, H, PPD);
            app.touch(Touch::Down(1, 200.0, 10.0), &f, 1000);
            app.touch(Touch::Move(1, 200.0, 180.0), &f, 1100);
            assert!(app.control_pull.is_some());
            app.act(action, 1200);
            assert!(app.control_pull.is_none());
            assert!(app.control_drag_progress.is_none());
            assert!(app.control_transition.is_none());
        }
    }
    #[test]
    fn dragging_is_event_driven_and_does_not_schedule_frame_spin() {
        let (f, _) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        app.touch(Touch::Down(1, 200.0, 10.0), &f, 1000);
        app.touch(Touch::Move(1, 200.0, 180.0), &f, 1100);
        assert!(app.control_transition.is_some());
        assert!(app.control_drag_progress.is_some());
        assert_eq!(app.deadline(1100), app.idle_due(), "a held finger waits for input, not animation frames");
    }
}
#[cfg(test)]
mod full_page_back_tests {
    use super::*;
    use crate::app::testing::*;
    #[test]
    fn slider_and_confirmation_keep_horizontal_drag_ownership() {
        let (f,i)=(fonts(),info());
        for screen in [Screen::Settings,Screen::Reboot] {
            let mut app=App::new(Screen::Home,W,H,PPD);
            app.open(screen);
            let action=if screen==Screen::Settings {Action::Slider(Slider::Brightness)}else{Action::Confirm(Confirm::Reboot)};
            let rect=app.frame(&f,&i).hits.iter().find(|h|h.action==action).unwrap().rect;
            let x=rect.x+rect.h/2.0;
            let y=rect.y+rect.h/2.0;
            app.touch(Touch::Down(0,x,y),&f,2000);
            app.touch(Touch::Move(0,x+app.theme().m.dp(60.0),y),&f,2100);
            assert_eq!(app.screen(),screen);
            if screen==Screen::Settings {assert!(matches!(app.drag,Drag::Slider(..)));}
            else {assert!(matches!(app.drag,Drag::Confirm{..}));assert!(app.state.confirm>0.0);}
        }
    }

    #[test]
    fn one_large_move_is_enough_and_short_swipe_cancels() {
        let (f,i)=(fonts(),info());
        for (distance, returns) in [(160.0,true),(32.0,false)] {
            for direction in [-1.0,1.0] {
                let mut app=App::new(Screen::Home,W,H,PPD);
                app.open(Screen::Advanced);app.frame(&f,&i);
                let (x,y)=(W as f32/2.0,H as f32*0.6);
                app.touch(Touch::Down(0,x,y),&f,2000);
                app.touch(Touch::Move(0,x+direction*app.theme().m.dp(distance),y),&f,2100);
                app.touch(Touch::Up(0),&f,2200);
                assert_eq!(app.screen(),if returns {Screen::Home}else{Screen::Advanced});
            }
        }
    }

    #[test]
    fn centre_swipe_returns_in_both_directions_and_at_multiple_heights() {
        let (f, i) = (fonts(), info());
        for direction in [-1.0, 1.0] {
            for fraction in [0.35, 0.6, 0.8] {
                let mut app = App::new(Screen::Home, W, H, PPD);
                app.open(Screen::Advanced);
                app.frame(&f, &i);
                let x = W as f32 / 2.0;
                let y = H as f32 * fraction;
                app.touch(Touch::Down(0, x, y), &f, 2000);
                app.touch(Touch::Move(0, x + direction * app.theme().m.dp(36.0), y), &f, 2050);
                app.touch(Touch::Move(0, x + direction * app.theme().m.dp(160.0), y), &f, 2100);
                app.touch(Touch::Up(0), &f, 2200);
                assert_eq!(app.screen(), Screen::Home, "direction={direction}, height={fraction}");
            }
        }
    }
    #[test]
    fn vertical_motion_and_home_swipes_do_not_navigate() {
        let (f, i) = (fonts(), info());
        for screen in [Screen::Home, Screen::Advanced] {
            let mut app = App::new(Screen::Home, W, H, PPD);
            if screen != Screen::Home { app.open(screen); }
            app.frame(&f, &i);
            let (x,y) = (W as f32 / 2.0, H as f32 * 0.6);
            app.touch(Touch::Down(0,x,y),&f,2000);
            let (dx,dy) = if screen == Screen::Home { (200.0,0.0) } else { (10.0,-200.0) };
            app.touch(Touch::Move(0,x+dx,y+dy),&f,2100);
            app.touch(Touch::Up(0),&f,2200);
            assert_eq!(app.screen(),screen);
        }
    }
}
#[cfg(test)]
mod removal_confirmation_tests {
    use super::*;
    use crate::app::testing::*;

    #[test]
    fn removed_app_returns_to_list_without_selecting_its_neighbour() {
        let mut app = App::new(Screen::Applications, W, H, PPD);
        let records = skyward_app_records::parse(br#"<packages><package name="com.a"/><package name="com.b"/></packages>"#).unwrap();
        let removed = records[0].clone();
        let remaining = records[1].clone();
        app.applications_loaded(Ok(records));
        app.act(Action::ApplicationInfo(0), 1000);
        app.application_files_removed(&removed, 1100);
        assert_eq!(app.screen(), Screen::Applications);
        assert_eq!(app.state.applications.as_ref().unwrap(), &[remaining]);
        assert_eq!(app.state.application_selected, usize::MAX);
    }


    #[test]
    fn confirmation_needs_the_same_user_application() {
        let mut app = App::new(Screen::ApplicationInfo, W, H, PPD);
        let package = skyward_app_records::Package {
            name: "com.example.app".into(), label: None, version: "1".into(),
            code_path: "/data/app/com.example.app-code".into(),
            category: skyward_app_records::Category::User, installed_ms: None, updated_ms: None,
        };
        app.state.applications = Ok(vec![package.clone()]);
        assert!(app.confirmed(Confirm::RemoveApplication, 1000).is_empty());
        assert!(app.act(Action::AskRemoveApplication(true), 1100).is_empty());
        app.state.applications.as_mut().unwrap()[0].version = "2".into();
        assert!(app.confirmed(Confirm::RemoveApplication, 1200).is_empty());
        app.state.applications = Ok(vec![package.clone()]);
        app.act(Action::AskRemoveApplication(false), 1300);
        assert_eq!(app.confirmed(Confirm::RemoveApplication, 1400),
            vec![Effect::RemoveApplication { expected: package, data: false }]);
        assert!(app.confirmed(Confirm::RemoveApplication, 1500).is_empty());
    }
}

#[cfg(test)]
mod wipe_entry_location_tests {
    use super::*;
    use crate::app::testing::*;

    #[test]
    fn phone_home_routes_to_wipe_through_backup_center() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Home, W, H, PPD);
        let wipe = Action::Open(Screen::Wipe);
        let center = Action::Open(Screen::BackupCenter);
        assert!(!app.frame(&f, &i).hits.iter().any(|hit| hit.action == wipe));
        assert!(app.frame(&f, &i).hits.iter().any(|hit| hit.action == center));
        app.act(center, 1000);
        assert!(app.frame(&f, &i).hits.iter().any(|hit| hit.action == wipe));
        assert!(app.act(wipe, 1100).contains(&Effect::MeasureWipe));
        assert_eq!(app.screen(), Screen::Wipe);
        app.act(Action::Back, 1200);
        assert_eq!(app.screen(), Screen::BackupCenter);
    }
}