//! The STARS page (M8, ADR-0013): an interactive, real-time universe.
//!
//! Six rungs of zoom — the night sky from the observer, the Solar System, the neighbourhood of stars, the Milky Way,
//! the Local Group and the cosmic web — rendered by `focus-renderer`'s point-sprite pipeline (stars, glow clouds) plus
//! CPU-painted bodies, orbits, constellations and labels that use the very same camera maths (`focus-cosmos`).
//!
//! Interaction: drag = look/orbit · wheel/pinch = zoom · `1`–`6` = jump to a rung · `/` = search · `[` `]` = time rate ·
//! `Space` = pause · `0` = back to live · `,` `.` = ∓1 day · `B V G O D` = layers · `R` = reset view · click = pick.
//! Nothing here touches the file system or the network.

use std::sync::Arc;

use egui::{
    Align2, Color32, Key, Modifiers, Painter, Pos2, Rect, Sense, Shape, Stroke, TextEdit, Ui, vec2,
};
use focus_config::StarsConfig;
use focus_cosmos::coords::{KM_PER_PC, LY_PER_PC, jd_from_unix, radec_to_vec, vec_to_radec};
use focus_cosmos::{
    BodyKind, Cosmos, DsoKind, Horizon, LayerId, ObjectRef, Orbit, PointMode, Provenance, Scale,
    SimClock, Sky, View, ViewScale, format_length, format_utc, layer_alpha, star_mag_limit,
};
use focus_renderer::{CloudData, CloudParams, LayerDraw, StarVertex, stars_callback};
use glam::DVec3;

use crate::actions::UiAction;
use crate::style::{UiColors, bold, mono};
use crate::widgets::frame::draw_panel;

/// Pick radius in UI units.
const PICK_RADIUS: f32 = 14.0;
/// Direction-only objects (constellations, deep-sky) are placed this far away so parallax is invisible.
const SKY_SPHERE_PC: f64 = 1.0e5;

/// What the page needs from the shell each frame.
#[derive(Debug)]
pub struct StarsInputs<'a> {
    /// The real current time, Unix seconds.
    pub unix_s: f64,
    /// Observer `(latitude, longitude)` in degrees if `[location]` is enabled.
    pub observer: Option<(f64, f64)>,
    /// Overlay toggles and brightness.
    pub config: &'a StarsConfig,
    /// Show the key-hint line.
    pub hints: bool,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// Per-frame values shared by the picking, HUD and search code.
struct Frame<'a> {
    l: &'a Loaded,
    view: &'a View,
    vp: Rect,
    bodies: &'a [DVec3],
    vs: ViewScale,
    u: f32,
    horizon: &'a Horizon,
    eye: DVec3,
}

struct Loaded {
    cosmos: Cosmos,
    gpu: Vec<Arc<CloudData>>,
    earth: usize,
    /// Unit-direction vectors of the constellation figures (×`SKY_SPHERE_PC`).
    figures: Vec<Vec<Vec<DVec3>>>,
}

struct Search {
    text: String,
    pick: usize,
    seen_focus: bool,
}

/// The STARS page state (camera, clock, selection, search). Created lazily the first time the page is shown.
pub struct StarsPage {
    loaded: Result<Loaded, String>,
    scale: Scale,
    orbit: Orbit,
    sky: Sky,
    sim: SimClock,
    last_time: Option<f64>,
    selected: Option<ObjectRef>,
    follow: Option<ObjectRef>,
    search: Option<Search>,
    last_interaction: f64,
}

impl std::fmt::Debug for StarsPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StarsPage")
            .field("scale", &self.scale)
            .field("selected", &self.selected)
            .field("loaded", &self.loaded.is_ok())
            .finish_non_exhaustive()
    }
}

/// Seconds after the last interaction during which the page asks for continuous repaints.
const ACTIVE_WINDOW_S: f64 = 1.5;

impl StarsPage {
    /// Loads the embedded catalogue and builds the GPU clouds (tens of milliseconds).
    #[must_use]
    pub fn new(now_unix_s: f64) -> Self {
        let loaded = Cosmos::load().map_err(|e| e.to_string()).map(|cosmos| {
            let gpu = cosmos
                .clouds
                .iter()
                .map(|c| {
                    Arc::new(CloudData {
                        key: c.id.index(),
                        revision: 1,
                        vertices: c
                            .points
                            .iter()
                            .map(|p| StarVertex {
                                pos: p.pos,
                                rgba: p.rgba,
                                param: p.param,
                            })
                            .collect(),
                    })
                })
                .collect();
            let earth = cosmos.solar.index_of("Earth").unwrap_or(0);
            let figures = cosmos
                .catalog
                .constellations
                .iter()
                .map(|k| {
                    k.strokes
                        .iter()
                        .map(|s| {
                            s.iter()
                                .map(|(ra, dec)| {
                                    radec_to_vec(f64::from(*ra), f64::from(*dec)) * SKY_SPHERE_PC
                                })
                                .collect()
                        })
                        .collect()
                })
                .collect();
            Loaded {
                cosmos,
                gpu,
                earth,
                figures,
            }
        });
        Self {
            loaded,
            scale: Scale::Sky,
            orbit: Orbit::preset(Scale::Solar),
            sky: Sky::default(),
            sim: SimClock::live(now_unix_s),
            last_time: None,
            selected: None,
            follow: None,
            search: None,
            last_interaction: f64::NEG_INFINITY,
        }
    }

    /// Whether the page needs continuous frames right now (interaction, camera flight, or running/paused-free time).
    #[must_use]
    pub fn is_active(&self, ui_time: f64) -> bool {
        ui_time - self.last_interaction < ACTIVE_WINDOW_S
            || self.orbit.moving()
            || (!self.sim.live && self.sim.playing)
            || self.follow.is_some() && !self.sim.live
    }

    fn touch(&mut self, t: f64) {
        self.last_interaction = t;
    }

    fn set_scale(&mut self, scale: Scale) {
        self.scale = scale;
        if scale != Scale::Sky {
            self.orbit.jump(scale);
            self.follow = None;
        }
    }

    fn view_scale(&self) -> ViewScale {
        if self.scale == Scale::Sky {
            ViewScale::Sky {
                fov_deg: self.sky.fov_deg,
            }
        } else {
            ViewScale::Orbit {
                dist_pc: self.orbit.distance_pc(),
            }
        }
    }

    /// Keyboard shortcuts (only called when no text field has focus). Returns actions (e.g. `ConfigChanged`).
    pub fn handle_keys(
        &mut self,
        ctx: &egui::Context,
        cfg: &mut StarsConfig,
        now_unix_s: f64,
    ) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let t = ctx.input(|i| i.time);
        let press = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
        let mut acted = false;
        for (key, scale) in [
            (Key::Num1, Scale::Sky),
            (Key::Num2, Scale::Solar),
            (Key::Num3, Scale::Stars),
            (Key::Num4, Scale::Galaxy),
            (Key::Num5, Scale::LocalGroup),
            (Key::Num6, Scale::Cosmos),
        ] {
            if press(Modifiers::NONE, key) {
                self.set_scale(scale);
                acted = true;
            }
        }
        let sky = self.scale == Scale::Sky;
        let pan = self.sky.fov_deg * 0.06;
        for (key, dx, dy) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, 1.0),
            (Key::ArrowDown, 0.0, -1.0),
        ] {
            if press(Modifiers::NONE, key) {
                if sky {
                    self.sky.pan(dx * pan, dy * pan);
                } else {
                    self.orbit.rotate(-dx * 0.07, dy * 0.07);
                }
                acted = true;
            }
        }
        for (key, dir) in [(Key::Plus, 1.0), (Key::Equals, 1.0), (Key::Minus, -1.0)] {
            if press(Modifiers::NONE, key) || press(Modifiers::SHIFT, key) {
                self.zoom(dir * 2.0);
                acted = true;
            }
        }
        if press(Modifiers::NONE, Key::CloseBracket) {
            self.sim.step_rate(1);
            acted = true;
        }
        if press(Modifiers::NONE, Key::OpenBracket) {
            self.sim.step_rate(-1);
            acted = true;
        }
        if press(Modifiers::NONE, Key::Space) {
            self.sim.toggle_play();
            acted = true;
        }
        if press(Modifiers::NONE, Key::Num0) {
            self.sim.reset(now_unix_s);
            acted = true;
        }
        if press(Modifiers::NONE, Key::Comma) {
            self.sim.jump(-86_400.0);
            acted = true;
        }
        if press(Modifiers::NONE, Key::Period) {
            self.sim.jump(86_400.0);
            acted = true;
        }
        if press(Modifiers::NONE, Key::R) {
            if sky {
                self.sky = Sky::default();
            } else {
                self.orbit.jump(self.scale);
            }
            self.follow = None;
            acted = true;
        }
        if press(Modifiers::NONE, Key::Escape) {
            self.selected = None;
            self.follow = None;
            acted = true;
        }
        if press(Modifiers::NONE, Key::Slash) || press(Modifiers::COMMAND, Key::F) {
            self.search = Some(Search {
                text: String::new(),
                pick: 0,
                seen_focus: false,
            });
            acted = true;
        }
        for (key, which) in [
            (Key::B, 0),
            (Key::V, 1),
            (Key::G, 2),
            (Key::O, 3),
            (Key::D, 4),
        ] {
            if press(Modifiers::NONE, key) {
                match which {
                    0 => cfg.constellations = !cfg.constellations,
                    1 => cfg.labels = !cfg.labels,
                    2 => cfg.grid = !cfg.grid,
                    3 => cfg.orbits = !cfg.orbits,
                    _ => cfg.deep_sky = !cfg.deep_sky,
                }
                actions.push(UiAction::ConfigChanged);
                acted = true;
            }
        }
        if acted {
            self.touch(t);
        }
        actions
    }

    fn zoom(&mut self, steps: f64) {
        if self.scale == Scale::Sky {
            self.sky.zoom(steps);
        } else {
            self.orbit.zoom(steps);
        }
    }

    /// Looks at / flies to an object.
    /// Replaces the online small bodies (validated upstream). Clears selection/follow because body indices change.
    pub fn set_online_bodies(&mut self, bodies: &[focus_cosmos::OnlineBody]) {
        if let Ok(l) = &mut self.loaded {
            l.cosmos.set_online_bodies(bodies);
            self.selected = None;
            self.follow = None;
        }
    }

    fn goto(&mut self, l: &Loaded, r: ObjectRef, bodies: &[DVec3], horizon: &Horizon, eye: DVec3) {
        self.selected = Some(r);
        let pos = l.cosmos.position(r, bodies);
        let direction_only = matches!(r, ObjectRef::Dso(_));
        if direction_only && self.scale != Scale::Sky {
            self.scale = Scale::Sky;
        }
        if self.scale == Scale::Sky {
            if matches!(r, ObjectRef::Body(i) if i == l.earth) {
                return;
            }
            self.sky.look_at(horizon, pos - eye);
            self.follow = None;
        } else {
            let dist = l.cosmos.viewing_distance(r);
            self.orbit.fly_to(pos, dist);
            self.follow = matches!(r, ObjectRef::Body(_)).then_some(r);
        }
    }

    /// Paints the page into `rect` and handles pointer input.
    pub fn draw(&mut self, ui: &mut Ui, rect: Rect, inp: &StarsInputs<'_>) -> Vec<UiAction> {
        let (c, u) = (inp.colors, inp.unit);
        let inner = draw_panel(ui.painter(), rect, "STARS", c, u);
        // The catalogue is moved out for the frame so the drawing code can borrow it while mutating the camera.
        match std::mem::replace(&mut self.loaded, Err(String::new())) {
            Err(e) => {
                let p = ui.painter();
                p.text(
                    inner.center() - vec2(0.0, 10.0 * u),
                    Align2::CENTER_CENTER,
                    "CATALOGUE UNAVAILABLE",
                    bold(16.0 * u),
                    c.primary,
                );
                p.text(
                    inner.center() + vec2(0.0, 12.0 * u),
                    Align2::CENTER_CENTER,
                    e.to_uppercase(),
                    mono(11.0 * u),
                    c.secondary,
                );
                self.loaded = Err(e);
                Vec::new()
            }
            Ok(l) => {
                let out = self.draw_loaded(ui, inner, inp, &l);
                self.loaded = Ok(l);
                out
            }
        }
    }

    fn draw_loaded(
        &mut self,
        ui: &mut Ui,
        inner: Rect,
        inp: &StarsInputs<'_>,
        l: &Loaded,
    ) -> Vec<UiAction> {
        let (c, u) = (inp.colors, inp.unit);
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let dt = self.last_time.map_or(0.0, |t| (now - t).clamp(0.0, 0.25));
        self.last_time = Some(now);

        self.sim.update(inp.unix_s, dt);
        let jd = jd_from_unix(self.sim.unix_s);
        let bodies = l.cosmos.solar.positions(jd);
        let earth = l.earth;
        let eye_world = bodies.get(earth).copied().unwrap_or(DVec3::ZERO);
        let horizon = match inp.observer {
            Some((lat, lon)) => Horizon::new(lat, lon, jd),
            None => Horizon::celestial(),
        };

        // Camera motion.
        self.orbit.update(dt);
        if let Some(ObjectRef::Body(i)) = self.follow
            && self.scale != Scale::Sky
            && let Some(p) = bodies.get(i)
        {
            self.orbit.follow(*p);
        }

        // Viewport and input.
        let vp = Rect::from_min_max(Pos2::new(inner.min.x, inner.min.y + 2.0 * u), inner.max);
        let resp = ui.allocate_rect(vp, Sense::click_and_drag());
        let mut touched = false;
        if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            if self.scale == Scale::Sky {
                self.sky.drag(d.x, d.y, vp.height());
            } else {
                self.orbit.drag(d.x, d.y);
            }
            touched = true;
        }
        if resp.hovered() {
            let (scroll, pinch) = ctx.input(|i| {
                (
                    f64::from(i.smooth_scroll_delta.y),
                    f64::from(i.zoom_delta()),
                )
            });
            let steps = scroll / 40.0 + pinch.ln() / 0.12;
            if steps.abs() > 1e-6 {
                self.zoom(steps);
                touched = true;
            }
        }
        if touched {
            self.touch(now);
        }

        let (w, h) = (vp.width(), vp.height());
        let view = if self.scale == Scale::Sky {
            self.sky.view(&horizon, eye_world, w, h)
        } else {
            self.orbit.view(w, h)
        };
        let project = |p: DVec3| {
            view.project(p)
                .map(|s| Pos2::new(vp.min.x + s.x, vp.min.y + s.y))
        };
        let vs = self.view_scale();

        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let frame = Frame {
                l,
                view: &view,
                vp,
                bodies: &bodies,
                vs,
                u,
                horizon: &horizon,
                eye: eye_world,
            };
            let hit = self.pick(&frame, pos);
            self.selected = hit;
            self.follow = None;
            if let Some(ObjectRef::Body(_)) = hit
                && self.scale != Scale::Sky
            {
                self.follow = hit;
                if let Some(r) = hit {
                    let dist = l.cosmos.viewing_distance(r);
                    self.orbit.fly_to(l.cosmos.position(r, &bodies), dist);
                }
            }
            self.touch(now);
        }

        // ---- GPU layers -------------------------------------------------------------------------------------
        let painter = ui.painter_at(vp);
        painter.rect_filled(vp, 0.0, Color32::from_rgb(2, 3, 8));
        let ppp = ctx.pixels_per_point();
        let layers: Vec<LayerDraw> = l
            .cosmos
            .clouds
            .iter()
            .zip(&l.gpu)
            .map(|(cloud, data)| {
                let (gain, min_px, max_px) = glow_tune(cloud.id);
                let params = CloudParams {
                    mvp: view.layer_matrix(cloud.origin_pc, cloud.unit_pc),
                    rel: view.layer_rel(cloud.origin_pc, cloud.unit_pc),
                    unit_pc: cloud.unit_pc as f32,
                    viewport: [w * ppp, h * ppp],
                    focal_px: view.focal_px() as f32 * ppp,
                    opacity: layer_alpha(cloud.id, vs),
                    glow: cloud.mode == PointMode::Glow,
                    mag_limit: star_mag_limit(vs, inp.config.brightness),
                    size_scale: if self.scale == Scale::Sky { 1.5 } else { 0.8 } * ppp,
                    glow_gain: gain,
                    min_px: min_px * ppp,
                    max_px: max_px * ppp,
                };
                LayerDraw {
                    cloud: Arc::clone(data),
                    params,
                }
            })
            .collect();
        painter.add(stars_callback(vp, layers));

        // ---- CPU overlays -----------------------------------------------------------------------------------
        let mut sc = Overlay {
            p: &painter,
            vp,
            view: &view,
            c,
            u,
            cfg: inp.config,
            horizon: &horizon,
            has_observer: inp.observer.is_some(),
            cosmos: &l.cosmos,
            bodies: &bodies,
            earth,
            sky: self.scale == Scale::Sky,
            vs,
            placed: vec![
                // HUD zones: chips + time/observer lines at the top, hint line at the bottom.
                Rect::from_min_max(vp.min, Pos2::new(vp.max.x, vp.min.y + 52.0)),
                Rect::from_min_max(Pos2::new(vp.min.x, vp.max.y - 22.0), vp.max),
            ],
            selected: self.selected,
        };
        if sc.sky {
            sc.draw_sky_frame();
            if inp.config.constellations {
                sc.draw_constellations(&l.figures);
            }
            if inp.config.deep_sky {
                sc.draw_dsos();
            }
        } else {
            sc.draw_orbit_scene();
        }
        sc.draw_bodies();
        sc.draw_star_labels();
        sc.draw_selection(&project);

        // ---- HUD ---------------------------------------------------------------------------------------------
        let frame = Frame {
            l,
            view: &view,
            vp,
            bodies: &bodies,
            vs,
            u,
            horizon: &horizon,
            eye: eye_world,
        };
        self.draw_hud(ui, inp, &frame);
        self.draw_search(ui, inp, &frame);
        Vec::new()
    }

    fn pick(&self, f: &Frame<'_>, pos: Pos2) -> Option<ObjectRef> {
        let (l, view, vp, bodies, vs, u) = (f.l, f.view, f.vp, f.bodies, f.vs, f.u);
        let mut best: Option<(f32, ObjectRef)> = None;
        let mut consider = |r: ObjectRef, p: DVec3, bias: f32| {
            if let Some(s) = view.project(p) {
                let sp = Pos2::new(vp.min.x + s.x, vp.min.y + s.y);
                if !vp.contains(sp) {
                    return;
                }
                let d = sp.distance(pos) - bias * u;
                if d < PICK_RADIUS * u && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, r));
                }
            }
        };
        let sky = matches!(vs, ViewScale::Sky { .. });
        for (i, b) in l.cosmos.solar.bodies().iter().enumerate() {
            if sky && (i == l.earth || (b.kind == BodyKind::Moon && b.parent != Some(l.earth))) {
                continue;
            }
            consider(
                ObjectRef::Body(i),
                l.cosmos.position(ObjectRef::Body(i), bodies),
                8.0,
            );
        }
        let limit = f64::from(star_mag_limit(vs, 1.0));
        for (i, s) in l.cosmos.catalog.stars.iter().enumerate() {
            if sky && f64::from(s.mag) > limit.min(7.5) {
                continue;
            }
            if !sky && f64::from(s.mag) > 4.0 && s.dist_pc > 60.0 {
                continue;
            }
            let named = l
                .cosmos
                .catalog
                .star_names
                .binary_search_by_key(&(i as u32), |(k, _)| *k)
                .is_ok();
            consider(
                ObjectRef::Star(i as u32),
                l.cosmos.star_pos[i],
                if named { 4.0 } else { 0.0 },
            );
        }
        if sky {
            for (i, _) in l.cosmos.catalog.dsos.iter().enumerate() {
                consider(
                    ObjectRef::Dso(i as u32),
                    l.cosmos.position(ObjectRef::Dso(i as u32), bodies),
                    2.0,
                );
            }
        } else {
            for i in 0..=focus_cosmos::cloud::LOCAL_GROUP.len() {
                consider(
                    ObjectRef::Galaxy(i as u32),
                    l.cosmos.position(ObjectRef::Galaxy(i as u32), bodies),
                    6.0,
                );
            }
            for i in 0..focus_cosmos::cloud::CLUSTERS.len() {
                consider(
                    ObjectRef::Cluster(i as u32),
                    l.cosmos.position(ObjectRef::Cluster(i as u32), bodies),
                    6.0,
                );
            }
        }
        best.map(|(_, r)| r)
    }

    fn draw_hud(&mut self, ui: &mut Ui, inp: &StarsInputs<'_>, f: &Frame<'_>) {
        let (vp, horizon, bodies) = (f.vp, f.horizon, f.bodies);
        let (c, u) = (inp.colors, inp.unit);
        let painter = ui.painter_at(vp);
        let pad = 8.0 * u;
        // Row 1: scale chips.
        let mut x = vp.min.x + pad;
        let y = vp.min.y + pad;
        let mut chosen = None;
        for (n, s) in Scale::ALL.iter().enumerate() {
            let label = format!("{} {}", n + 1, chip_label(*s));
            let galley = painter.layout_no_wrap(label, mono(10.5 * u), c.secondary);
            let r = Rect::from_min_size(Pos2::new(x, y), galley.size() + vec2(12.0 * u, 6.0 * u));
            let active = *s == self.scale;
            let resp = ui.interact(r, egui::Id::unique(("stars_chip", n)), Sense::click());
            let fill = if active {
                UiColors::fade(c.accent, 0.22)
            } else if resp.hovered() {
                UiColors::fade(c.accent, 0.10)
            } else {
                UiColors::fade(c.background, 0.55)
            };
            painter.rect_filled(r, 2.0 * u, fill);
            painter.rect_stroke(
                r,
                2.0 * u,
                Stroke::new(1.0, if active { c.accent } else { c.grid }),
                egui::StrokeKind::Inside,
            );
            painter.galley(
                r.min + vec2(6.0 * u, 3.0 * u),
                galley,
                if active { c.accent } else { c.secondary },
            );
            if resp.clicked() {
                chosen = Some(*s);
            }
            x = r.max.x + 4.0 * u;
        }
        if let Some(s) = chosen {
            self.set_scale(s);
            self.touch(ui.ctx().input(|i| i.time));
        }
        // Time read-out, top-right.
        let live = self.sim.live;
        let time_col = if live { c.secondary } else { c.accent };
        painter.text(
            Pos2::new(vp.max.x - pad, y + 2.0 * u),
            Align2::RIGHT_TOP,
            format!("{}  ·  {}", format_utc(self.sim.unix_s), self.sim.label()),
            bold(11.0 * u),
            time_col,
        );
        // Row 2: scale read-out + frame note.
        let read = if self.scale == Scale::Sky {
            format!(
                "{}  ·  FOV {:.0}°  ·  LOOKING {} {:.0}°",
                Scale::Sky.label(),
                self.sky.fov_deg,
                crate::panels::sky::compass(self.sky.az_deg),
                self.sky.alt_deg
            )
        } else {
            format!(
                "{}  ·  {} FROM TARGET",
                self.scale.label(),
                format_length(self.orbit.distance_pc())
            )
        };
        painter.text(
            Pos2::new(vp.min.x + pad, y + 30.0 * u),
            Align2::LEFT_TOP,
            read,
            mono(11.0 * u),
            c.primary,
        );
        if self.scale == Scale::Sky {
            let note = match inp.observer {
                Some((la, lo)) => format!("OBSERVER {}", crate::panels::sky::format_coords(la, lo)),
                None => {
                    "NO LOCATION SET — CELESTIAL SPHERE (SET [location] FOR A HORIZON)".to_owned()
                }
            };
            painter.text(
                Pos2::new(vp.max.x - pad, y + 30.0 * u),
                Align2::RIGHT_TOP,
                note,
                mono(10.0 * u),
                c.secondary,
            );
        }
        // Info card.
        let mut bottom = vp.max.y - pad;
        if inp.hints {
            painter.text(
                Pos2::new(vp.min.x + pad, bottom),
                Align2::LEFT_BOTTOM,
                "DRAG LOOK · WHEEL ZOOM · 1-6 SCALE · / SEARCH · [ ] TIME · SPACE PAUSE · 0 LIVE · , . ±DAY · B LINES · V LABELS · G GRID · O ORBITS · D DEEP-SKY · R RESET",
                mono(9.5 * u),
                UiColors::fade(c.secondary, 0.8),
            );
            bottom -= 16.0 * u;
        }
        if let Some(sel) = self.selected {
            let l = f.l;
            let info = l.cosmos.info(sel, bodies);
            let mut lines: Vec<(String, Color32, bool)> = vec![
                (info.name.to_uppercase(), c.accent, true),
                (
                    format!("{}  ·  {}", info.class, info.provenance.label()),
                    prov_color(info.provenance, c),
                    false,
                ),
            ];
            lines.push((
                match info.dist_pc {
                    Some(d) if d * LY_PER_PC < 1.0 => format!("DISTANCE {}", format_length(d)),
                    Some(d) => format!("DISTANCE {} ({:.3} PC)", format_length(d), d),
                    None => "DISTANCE UNKNOWN".to_owned(),
                },
                c.primary,
                false,
            ));
            let mut coord = format!(
                "RA {}  DEC {}",
                format_ra(info.radec.0),
                format_dec(info.radec.1)
            );
            if let Some(m) = info.mag {
                coord.push_str(&format!("  ·  MAG {m:+.2}"));
            }
            if inp.observer.is_some() {
                let pos = l.cosmos.position(sel, bodies);
                let (az, alt) =
                    horizon.azalt(pos - bodies.get(l.earth).copied().unwrap_or(DVec3::ZERO));
                coord.push_str(&format!(
                    "  ·  ALT {alt:+.1}° AZ {az:.0}° {}",
                    crate::panels::sky::compass(az)
                ));
            }
            lines.push((coord, c.primary, false));
            if let Some(n) = info.note {
                lines.push((n, c.secondary, false));
            }
            let h = lines.len() as f32 * 15.0 * u + 10.0 * u;
            let w = 460.0 * u.min(1.6);
            let card = Rect::from_min_size(
                Pos2::new(vp.min.x + pad, bottom - h),
                vec2(w.min(vp.width() - 2.0 * pad), h),
            );
            painter.rect_filled(card, 3.0 * u, UiColors::fade(c.background, 0.82));
            painter.rect_stroke(
                card,
                3.0 * u,
                Stroke::new(1.0, c.accent),
                egui::StrokeKind::Inside,
            );
            for (i, (t, col, b)) in lines.iter().enumerate() {
                painter.text(
                    card.min + vec2(8.0 * u, 6.0 * u + i as f32 * 15.0 * u),
                    Align2::LEFT_TOP,
                    t,
                    if *b { bold(12.0 * u) } else { mono(10.5 * u) },
                    *col,
                );
            }
        }
    }

    fn draw_search(&mut self, ui: &mut Ui, inp: &StarsInputs<'_>, f: &Frame<'_>) {
        let (vp, horizon, bodies, eye) = (f.vp, f.horizon, f.bodies, f.eye);
        let (c, u) = (inp.colors, inp.unit);
        let Some(mut s) = self.search.take() else {
            return;
        };
        let l = f.l;
        let ctx = ui.ctx().clone();
        let width = (420.0 * u).min(vp.width() - 20.0 * u);
        let box_rect = Rect::from_min_size(
            Pos2::new(vp.center().x - width * 0.5, vp.min.y + 60.0 * u),
            vec2(width, 26.0 * u),
        );
        let painter = ui.painter_at(vp);
        painter.rect_filled(
            box_rect.expand(3.0 * u),
            3.0 * u,
            UiColors::fade(c.background, 0.9),
        );
        painter.rect_stroke(
            box_rect.expand(3.0 * u),
            3.0 * u,
            Stroke::new(1.0, c.accent),
            egui::StrokeKind::Inside,
        );
        let resp = ui.put(
            box_rect,
            TextEdit::singleline(&mut s.text)
                .hint_text("SEARCH: MARS · SIRIUS · M 31 · VIRGO CLUSTER")
                .font(mono(13.0 * u))
                .text_color(c.primary)
                .frame(egui::Frame::NONE),
        );
        if !s.seen_focus {
            resp.request_focus();
        }
        s.text.retain(|ch| ch != '/' && !ch.is_control());
        if s.text.chars().count() > 48 {
            s.text = s.text.chars().take(48).collect();
        }
        if resp.has_focus() {
            s.seen_focus = true;
        }
        let hits: Vec<(String, &'static str, ObjectRef)> = l
            .cosmos
            .search(&s.text, 8)
            .into_iter()
            .map(|e| (e.name.clone(), e.class, e.object))
            .collect();
        s.pick = s.pick.min(hits.len().saturating_sub(1));
        if resp.has_focus() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown))
                && s.pick + 1 < hits.len()
            {
                s.pick += 1;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                s.pick = s.pick.saturating_sub(1);
            }
        }
        for (i, (name, class, _)) in hits.iter().enumerate() {
            let y = box_rect.max.y + 6.0 * u + i as f32 * 17.0 * u;
            let row = Rect::from_min_size(Pos2::new(box_rect.min.x, y), vec2(width, 16.0 * u));
            if i == s.pick {
                painter.rect_filled(row, 2.0 * u, UiColors::fade(c.accent, 0.2));
            }
            painter.text(
                row.min + vec2(6.0 * u, 1.0 * u),
                Align2::LEFT_TOP,
                name,
                mono(11.5 * u),
                c.primary,
            );
            painter.text(
                row.max - vec2(6.0 * u, 15.0 * u),
                Align2::RIGHT_TOP,
                class,
                mono(9.5 * u),
                c.secondary,
            );
        }
        let enter = resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
        if enter && let Some((_, _, r)) = hits.get(s.pick) {
            let r = *r;
            self.goto(f.l, r, bodies, horizon, eye);
            self.touch(ctx.input(|i| i.time));
            return; // search closes
        }
        if !resp.has_focus() && s.seen_focus {
            return; // Esc / click-away closes
        }
        self.search = Some(s);
    }
}

fn glow_tune(id: LayerId) -> (f32, f32, f32) {
    // (gain, min px, max px)
    match id {
        LayerId::Belts => (1.4, 1.5, 22.0),
        LayerId::Stars => (1.0, 1.2, 16.0),
        LayerId::MilkyWay => (0.55, 2.0, 64.0),
        LayerId::LocalGroup => (2.4, 3.0, 90.0),
        LayerId::Web => (1.0, 2.0, 70.0),
    }
}

fn chip_label(s: Scale) -> &'static str {
    match s {
        Scale::Sky => "SKY",
        Scale::Solar => "SOLAR",
        Scale::Stars => "STARS",
        Scale::Galaxy => "GALAXY",
        Scale::LocalGroup => "GROUP",
        Scale::Cosmos => "COSMOS",
    }
}

fn prov_color(p: Provenance, c: &UiColors) -> Color32 {
    match p {
        Provenance::Catalogue | Provenance::Computed => c.primary,
        Provenance::Approximate | Provenance::Schematic | Provenance::Online => c.accent,
        Provenance::Procedural => Color32::from_rgb(255, 170, 90),
    }
}

/// `10h 41m` for a right ascension in degrees.
#[must_use]
pub fn format_ra(ra_deg: f64) -> String {
    let h = ra_deg.rem_euclid(360.0) / 15.0;
    let (hh, mm) = (
        (h.floor() as u32).min(23),
        (((h - h.floor()) * 60.0).floor() as u32).min(59),
    );
    format!("{hh:02}h {mm:02}m")
}

/// `+41°16′` for a declination in degrees.
#[must_use]
pub fn format_dec(dec_deg: f64) -> String {
    let d = dec_deg.clamp(-90.0, 90.0);
    let a = d.abs();
    format!(
        "{}{:02}°{:02}′",
        if d < 0.0 { '−' } else { '+' },
        a.floor() as u32,
        (((a - a.floor()) * 60.0).floor() as u32).min(59)
    )
}

/// Everything the CPU-painted overlays share for one frame.
struct Overlay<'a> {
    p: &'a Painter,
    vp: Rect,
    view: &'a View,
    c: &'a UiColors,
    u: f32,
    cfg: &'a StarsConfig,
    horizon: &'a Horizon,
    has_observer: bool,
    cosmos: &'a Cosmos,
    bodies: &'a [DVec3],
    earth: usize,
    sky: bool,
    vs: ViewScale,
    placed: Vec<Rect>,
    selected: Option<ObjectRef>,
}

impl Overlay<'_> {
    fn project(&self, p: DVec3) -> Option<Pos2> {
        self.view
            .project(p)
            .map(|s| Pos2::new(self.vp.min.x + s.x, self.vp.min.y + s.y))
    }

    fn on_screen(&self, p: Pos2) -> bool {
        self.vp.expand(40.0 * self.u).contains(p)
    }

    /// Draws `text` at `pos` unless it would overlap an earlier label. Returns whether it was drawn.
    fn label(
        &mut self,
        pos: Pos2,
        text: &str,
        size: f32,
        color: Color32,
        align_left: bool,
    ) -> bool {
        if !self.cfg.labels {
            return false;
        }
        let galley = self
            .p
            .layout_no_wrap(text.to_owned(), mono(size * self.u), color);
        let origin = if align_left {
            pos
        } else {
            pos - vec2(galley.size().x, 0.0)
        };
        let r = Rect::from_min_size(origin, galley.size()).expand(2.0 * self.u);
        if !self.vp.contains_rect(r) || self.placed.iter().any(|o| o.intersects(r)) {
            return false;
        }
        self.placed.push(r);
        self.p.galley(origin, galley, color);
        true
    }

    fn polyline(&self, pts: Vec<Pos2>, stroke: Stroke) {
        if pts.len() >= 2 {
            self.p.add(Shape::line(pts, stroke));
        }
    }

    /// Horizon, cardinal points and the optional alt/az grid.
    fn draw_sky_frame(&mut self) {
        let (c, u) = (self.c, self.u);
        let grid = Stroke::new(1.0, UiColors::fade(c.grid, 0.55));
        if self.cfg.grid {
            for alt in [-60.0, -30.0, 0.0, 30.0, 60.0] {
                self.ring(alt, grid);
            }
            for az in (0..360).step_by(30) {
                let pts: Vec<Pos2> = (-85..=85)
                    .step_by(5)
                    .filter_map(|a| {
                        self.project(
                            self.horizon.direction(f64::from(az), f64::from(a)) * SKY_SPHERE_PC,
                        )
                    })
                    .collect();
                self.polyline(pts, grid);
            }
        }
        if self.has_observer {
            self.ring(0.0, Stroke::new(1.6, UiColors::fade(c.accent, 0.8)));
            for (az, name) in [(0.0, "N"), (90.0, "E"), (180.0, "S"), (270.0, "W")] {
                if let Some(p) = self.project(self.horizon.direction(az, 1.5) * SKY_SPHERE_PC)
                    && self.on_screen(p)
                {
                    self.p
                        .text(p, Align2::CENTER_BOTTOM, name, bold(14.0 * u), c.accent);
                }
            }
        }
    }

    fn ring(&self, alt: f64, stroke: Stroke) {
        let mut run: Vec<Pos2> = Vec::new();
        for az in (0..=360).step_by(4) {
            match self.project(self.horizon.direction(f64::from(az), alt) * SKY_SPHERE_PC) {
                Some(p)
                    if (p - self.vp.center()).length()
                        < 6.0 * self.vp.width().max(self.vp.height()) =>
                {
                    run.push(p)
                }
                _ => {
                    self.polyline(std::mem::take(&mut run), stroke);
                }
            }
        }
        self.polyline(run, stroke);
    }

    fn draw_constellations(&mut self, figures: &[Vec<Vec<DVec3>>]) {
        let c = self.c;
        let stroke = Stroke::new(1.0, UiColors::fade(c.secondary, 0.55));
        let reach = 5.0 * self.vp.width().max(self.vp.height());
        for fig in figures {
            for stroke_pts in fig {
                let mut run: Vec<Pos2> = Vec::new();
                for p in stroke_pts {
                    match self.project(*p) {
                        Some(s) if (s - self.vp.center()).length() < reach => run.push(s),
                        _ => {
                            self.polyline(std::mem::take(&mut run), stroke);
                        }
                    }
                }
                self.polyline(run, stroke);
            }
        }
        let names: Vec<(Pos2, String)> = self
            .cosmos
            .catalog
            .constellations
            .iter()
            .filter_map(|k| {
                let p = self.project(
                    radec_to_vec(f64::from(k.label.0), f64::from(k.label.1)) * SKY_SPHERE_PC,
                )?;
                self.on_screen(p).then(|| (p, k.name.to_uppercase()))
            })
            .collect();
        if self.vs_fov() > 18.0 {
            for (p, n) in names {
                self.label(p, &n, 9.5, UiColors::fade(c.secondary, 0.75), true);
            }
        }
    }

    fn vs_fov(&self) -> f64 {
        match self.vs {
            ViewScale::Sky { fov_deg } => fov_deg,
            ViewScale::Orbit { .. } => 50.0,
        }
    }

    fn draw_dsos(&mut self) {
        let (c, u) = (self.c, self.u);
        let fov = self.vs_fov();
        let mag_cut = (5.5 + 2.0 * (70.0 / fov).log2().max(0.0)).min(9.5);
        let items: Vec<(Pos2, DsoKind, f32, String)> = self
            .cosmos
            .catalog
            .dsos
            .iter()
            .filter(|d| f64::from(d.mag) <= mag_cut)
            .filter_map(|d| {
                let p = self.project(
                    radec_to_vec(f64::from(d.ra_deg), f64::from(d.dec_deg)) * SKY_SPHERE_PC,
                )?;
                self.on_screen(p)
                    .then(|| (p, d.kind, d.mag, d.label.clone()))
            })
            .collect();
        let col = UiColors::fade(c.accent, 0.85);
        for (p, kind, mag, label) in items {
            let r = (4.0 + (7.0 - f64::from(mag)).max(0.0) as f32 * 0.5) * u;
            let s = Stroke::new(1.0, col);
            match kind {
                DsoKind::Galaxy => {
                    self.p
                        .add(Shape::ellipse_stroke(p, vec2(r * 1.4, r * 0.7), s));
                }
                DsoKind::OpenCluster => {
                    self.p
                        .add(Shape::dashed_line(&circle_pts(p, r), s, 2.0 * u, 2.0 * u));
                }
                DsoKind::Globular => {
                    self.p.circle_stroke(p, r, s);
                    self.p.line_segment([p - vec2(r, 0.0), p + vec2(r, 0.0)], s);
                    self.p.line_segment([p - vec2(0.0, r), p + vec2(0.0, r)], s);
                }
                DsoKind::Planetary => {
                    self.p.circle_stroke(p, r * 0.6, s);
                    for d in [vec2(r, 0.0), vec2(-r, 0.0), vec2(0.0, r), vec2(0.0, -r)] {
                        self.p.line_segment([p + d * 0.7, p + d * 1.3], s);
                    }
                }
                _ => {
                    self.p.rect_stroke(
                        Rect::from_center_size(p, vec2(r * 1.6, r * 1.6)),
                        1.0,
                        s,
                        egui::StrokeKind::Inside,
                    );
                }
            }
            self.label(
                p + vec2(r + 3.0 * u, -5.0 * u),
                &label,
                9.5,
                UiColors::fade(c.accent, 0.8),
                true,
            );
        }
    }

    /// Orbit-mode extras: orbit paths, galaxy/cluster markers and reference marks.
    fn draw_orbit_scene(&mut self) {
        let (c, u) = (self.c, self.u);
        let ViewScale::Orbit { dist_pc } = self.vs else {
            return;
        };
        let focal = self.view.focal_px() as f32;
        if self.cfg.orbits {
            for (i, def) in self.cosmos.solar.bodies().iter().enumerate() {
                let orbit = self.cosmos.solar.orbit(i);
                if orbit.is_empty() {
                    continue;
                }
                let parent = def
                    .parent
                    .and_then(|p| self.bodies.get(p))
                    .copied()
                    .unwrap_or(DVec3::ZERO);
                // Level of detail: only draw an orbit when it spans a useful number of pixels.
                let extent = orbit.iter().map(|p| p.length()).fold(0.0, f64::max);
                let depth = (parent - self.view.eye()).length().max(1e-30);
                let px = (extent / depth) as f32 * focal;
                if !(6.0 * u..40_000.0).contains(&px) {
                    continue;
                }
                let col = UiColors::fade(
                    Color32::from_rgb(def.color[0], def.color[1], def.color[2]),
                    if def.parent.is_some() { 0.45 } else { 0.6 },
                );
                let mut run: Vec<Pos2> = Vec::with_capacity(orbit.len());
                for p in orbit {
                    match self.project(parent + *p) {
                        Some(s) => run.push(s),
                        None => {
                            self.polyline(std::mem::take(&mut run), Stroke::new(1.0, col));
                        }
                    }
                }
                self.polyline(run, Stroke::new(1.0, col));
            }
        }
        // Galaxies, clusters and reference marks, faded in by their layer's opacity.
        let lg = layer_alpha(LayerId::LocalGroup, self.vs)
            .max(layer_alpha(LayerId::MilkyWay, self.vs) * 0.0);
        let web = layer_alpha(LayerId::Web, self.vs);
        let mw = layer_alpha(LayerId::MilkyWay, self.vs);
        let mut entries: Vec<(Pos2, String, f32)> = Vec::new();
        if lg > 0.3 {
            for i in 0..=focus_cosmos::cloud::LOCAL_GROUP.len() {
                let r = ObjectRef::Galaxy(i as u32);
                if let Some(p) = self.project(self.cosmos.position(r, self.bodies))
                    && self.on_screen(p)
                {
                    entries.push((p, self.cosmos.info(r, self.bodies).name, lg));
                }
            }
        }
        if web > 0.3 {
            for i in 0..focus_cosmos::cloud::CLUSTERS.len() {
                let r = ObjectRef::Cluster(i as u32);
                if let Some(p) = self.project(self.cosmos.position(r, self.bodies))
                    && self.on_screen(p)
                {
                    entries.push((p, self.cosmos.info(r, self.bodies).name, web));
                }
            }
        }
        if mw > 0.3 && dist_pc > 500.0 {
            let r = ObjectRef::Galaxy(focus_cosmos::cloud::LOCAL_GROUP.len() as u32);
            if let Some(p) = self.project(self.cosmos.position(r, self.bodies))
                && self.on_screen(p)
            {
                entries.push((p, "GALACTIC CENTRE".to_owned(), mw));
            }
        }
        for (p, name, a) in entries {
            let col = UiColors::fade(c.accent, a);
            self.p.circle_stroke(p, 4.0 * u, Stroke::new(1.0, col));
            self.label(
                p + vec2(7.0 * u, -5.0 * u),
                &name.to_uppercase(),
                9.5,
                col,
                true,
            );
        }
    }

    /// Sun, planets, dwarf planets, moons.
    fn draw_bodies(&mut self) {
        let (c, u) = (self.c, self.u);
        let focal = self.view.focal_px() as f32;
        let ViewScale::Orbit { dist_pc } = self.vs else {
            self.draw_sky_bodies();
            return;
        };
        // Solar-system detail fades out as the camera leaves the Solar System; the Sun stays as a reference mark.
        let detail = 1.0 - smooth01((dist_pc.max(1e-12)).log10(), -1.5, -0.2);
        let eye = self.view.eye();
        let mut order: Vec<usize> = (0..self.cosmos.solar.bodies().len()).collect();
        order.sort_by(|a, b| {
            let da = (self.bodies[*a] - eye).length_squared();
            let db = (self.bodies[*b] - eye).length_squared();
            db.total_cmp(&da) // far to near
        });
        for i in order {
            let def = &self.cosmos.solar.bodies()[i];
            let is_sun = def.kind == BodyKind::Star;
            if detail <= 0.02 && !is_sun {
                continue;
            }
            let pos = self.bodies[i];
            let Some(s) = self.view.project(pos) else {
                continue;
            };
            let sp = Pos2::new(self.vp.min.x + s.x, self.vp.min.y + s.y);
            let radius_px = (def.radius_km / KM_PER_PC / s.depth_pc) as f32 * focal;
            if def.kind == BodyKind::Moon {
                // Show a moon only while its orbit is resolvable (LOD) — otherwise it just piles onto its planet.
                let parent = def
                    .parent
                    .and_then(|p| self.bodies.get(p))
                    .copied()
                    .unwrap_or(DVec3::ZERO);
                let sep = ((pos - parent).length() / s.depth_pc) as f32 * focal;
                if sep < 10.0 * u {
                    continue;
                }
            }
            if !self.on_screen(sp) && radius_px < 2000.0 {
                continue;
            }
            let col = Color32::from_rgb(def.color[0], def.color[1], def.color[2]);
            let r = radius_px.max(if is_sun { 4.5 * u } else { 2.6 * u });
            let alpha = if is_sun {
                1.0
            } else {
                detail.clamp(0.0, 1.0) as f32
            };
            if is_sun {
                for (k, a) in [(5.0, 0.05), (3.0, 0.10), (1.8, 0.2)] {
                    self.p.circle_filled(sp, r * k, UiColors::fade(col, a));
                }
            }
            self.p.circle_filled(sp, r, UiColors::fade(col, alpha));
            if Some(ObjectRef::Body(i)) == self.selected {
                self.p
                    .circle_stroke(sp, r + 4.0 * u, Stroke::new(1.5, c.accent));
            }
            let name = if is_sun {
                "SUN".to_owned()
            } else {
                def.name.to_uppercase()
            };
            self.label(
                sp + vec2(r + 4.0 * u, -6.0 * u),
                &name,
                10.0,
                UiColors::fade(c.primary, alpha.max(0.5)),
                true,
            );
        }
    }

    fn draw_sky_bodies(&mut self) {
        let (c, u) = (self.c, self.u);
        let eye = self.view.eye();
        let focal = self.view.focal_px() as f32;
        for (i, def) in self.cosmos.solar.bodies().iter().enumerate() {
            let skip = i == self.earth
                || matches!(def.kind, BodyKind::SmallBody)
                || (def.kind == BodyKind::Moon && def.parent != Some(self.earth));
            if skip {
                continue;
            }
            let pos = self.bodies[i];
            let Some(s) = self.view.project(pos) else {
                continue;
            };
            let sp = Pos2::new(self.vp.min.x + s.x, self.vp.min.y + s.y);
            if !self.on_screen(sp) {
                continue;
            }
            let col = Color32::from_rgb(def.color[0], def.color[1], def.color[2]);
            let radius_px = (def.radius_km / KM_PER_PC / s.depth_pc.max(1e-30)) as f32 * focal;
            let r = match def.kind {
                BodyKind::Star | BodyKind::Moon => radius_px.max(5.0 * u),
                _ => radius_px.max(3.2 * u),
            };
            if def.kind == BodyKind::Star {
                for (k, a) in [(4.0, 0.06), (2.5, 0.12), (1.5, 0.3)] {
                    self.p.circle_filled(sp, r * k, UiColors::fade(col, a));
                }
            }
            self.p.circle_filled(sp, r, col);
            if def.kind == BodyKind::Moon {
                self.shade_moon(sp, r, pos, eye);
            }
            if Some(ObjectRef::Body(i)) == self.selected {
                self.p
                    .circle_stroke(sp, r + 4.0 * u, Stroke::new(1.5, c.accent));
            }
            let name = def.name.to_uppercase();
            self.label(
                sp + vec2(r + 4.0 * u, -6.0 * u),
                &name,
                10.5,
                c.primary,
                true,
            );
        }
    }

    /// Dark limb over the unlit side of the Moon, from the Sun–Moon–Earth geometry.
    fn shade_moon(&self, sp: Pos2, r: f32, moon: DVec3, eye: DVec3) {
        let to_sun = (-moon).normalize_or_zero();
        let to_earth = (eye - moon).normalize_or_zero();
        // Phase angle: 0 = full (Sun behind the observer), π = new.
        let cos_k = to_sun.dot(to_earth).clamp(-1.0, 1.0);
        let lit = 0.5 * (1.0 + cos_k); // illuminated fraction
        let shade = Color32::from_rgba_unmultiplied(4, 6, 14, 215);
        if lit > 0.985 {
            return;
        }
        // Which side is lit: project the sun direction onto the screen right axis.
        let right = self
            .view
            .pixel_direction(self.vp.center().x + 1.0, self.vp.center().y);
        let left_lit = to_sun.dot(right) < 0.0;
        // Terminator as an ellipse of half-width r·|cos(phase)|: draw the dark part as a polygon.
        let k = (2.0 * lit - 1.0) as f32; // +1 full … −1 new
        let n = 24;
        let mut pts = Vec::with_capacity(2 * n);
        let dark_sign = if left_lit { 1.0 } else { -1.0 };
        for j in 0..=n {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * j as f32 / n as f32;
            pts.push(sp + vec2(dark_sign * r * a.cos(), r * a.sin()));
        }
        for j in (0..=n).rev() {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * j as f32 / n as f32;
            pts.push(sp + vec2(dark_sign * -k * r * a.cos(), r * a.sin()));
        }
        self.p.add(Shape::convex_polygon(pts, shade, Stroke::NONE));
    }

    fn draw_star_labels(&mut self) {
        let c = self.c;
        let limit = f64::from(star_mag_limit(self.vs, 1.0));
        let eye = self.view.eye();
        let cap = if self.sky { 70 } else { 40 };
        let mut cand: Vec<(f64, Pos2, &str)> = Vec::new();
        for (idx, name) in &self.cosmos.catalog.star_names {
            let s = &self.cosmos.catalog.stars[*idx as usize];
            let pos = self.cosmos.star_pos[*idx as usize];
            let d = (pos - eye).length().max(1e-9);
            let app =
                f64::from(focus_cosmos::cloud::star_abs_mag(s) as f32) + 5.0 * (d / 10.0).log10();
            let cut = if self.sky {
                limit - 4.0 + 1.5 * (70.0 / self.vs_fov()).log2().max(0.0)
            } else {
                limit - 2.5
            };
            if app > cut {
                continue;
            }
            if let Some(p) = self.project(pos)
                && self.on_screen(p)
            {
                cand.push((app, p, name.as_str()));
            }
        }
        cand.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, p, name) in cand.into_iter().take(cap) {
            self.label(
                p + vec2(6.0 * self.u, -5.0 * self.u),
                &name.to_uppercase(),
                10.0,
                UiColors::fade(c.primary, 0.85),
                true,
            );
        }
    }

    fn draw_selection(&self, project: &dyn Fn(DVec3) -> Option<Pos2>) {
        let Some(sel) = self.selected else { return };
        let pos = self.cosmos.position(sel, self.bodies);
        let sp = if matches!(sel, ObjectRef::Dso(_)) {
            project(radec_to_vec(vec_to_radec(pos).0, vec_to_radec(pos).1) * SKY_SPHERE_PC)
        } else {
            project(pos)
        };
        if let Some(p) = sp
            && self.vp.contains(p)
            && !matches!(sel, ObjectRef::Body(_))
        {
            let (u, c) = (self.u, self.c);
            let r = 10.0 * u;
            let s = Stroke::new(1.5, c.accent);
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = p + vec2(dx * r, dy * r);
                self.p
                    .line_segment([corner, corner - vec2(dx * 5.0 * u, 0.0)], s);
                self.p
                    .line_segment([corner, corner - vec2(0.0, dy * 5.0 * u)], s);
            }
        }
    }
}

fn circle_pts(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 24.0;
            c + vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
}

fn smooth01(x: f64, a: f64, b: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_ascension_and_declination_format_like_an_almanac() {
        assert_eq!(format_ra(0.0), "00h 00m");
        assert_eq!(format_ra(10.684_7), "00h 42m", "M31");
        assert_eq!(format_ra(101.287), "06h 45m", "Sirius");
        assert_eq!(format_ra(359.999), "23h 59m");
        assert_eq!(format_ra(-15.0), "23h 00m");
        assert_eq!(format_dec(41.269), "+41°16′");
        assert_eq!(format_dec(-16.716), "−16°42′");
        assert_eq!(format_dec(f64::NAN.max(0.0)), "+00°00′");
        assert_eq!(format_dec(123.0), "+90°00′");
    }

    #[test]
    fn glow_tuning_is_sane() {
        for id in LayerId::ALL {
            let (g, lo, hi) = glow_tune(id);
            assert!(g > 0.0 && lo >= 1.0 && hi > lo);
        }
    }

    #[test]
    fn page_loads_and_starts_in_the_sky() {
        let page = StarsPage::new(1.7e9);
        assert!(page.loaded.is_ok());
        assert_eq!(page.scale, Scale::Sky);
        assert!(
            !page.is_active(1000.0),
            "an idle live page does not ask for continuous frames"
        );
    }

    #[test]
    fn scale_changes_reset_the_orbit_and_drop_follow() {
        let mut page = StarsPage::new(1.7e9);
        page.follow = Some(ObjectRef::Body(3));
        page.set_scale(Scale::Galaxy);
        assert_eq!(page.scale, Scale::Galaxy);
        assert!(page.follow.is_none());
        assert!(page.orbit.distance_pc() > 10_000.0);
        page.set_scale(Scale::Sky);
        assert_eq!(page.scale, Scale::Sky);
    }
}
