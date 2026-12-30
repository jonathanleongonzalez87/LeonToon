//! Vista 3D: composición por planos en profundidad (BG, MG, FG), cámara y navegación,
//! como en el prototipo v0.3 (proyección en perspectiva u ortográfica, rejilla de suelo,
//! rieles de la mesa multiplano, cámara con su encuadre y gizmo de ejes).

use super::canvas::paint_stroke;
use super::*;
use crate::model::{plane_name, plane_z, CAM_DIST};
use crate::space3d::{mat_vec, Rig};

pub(super) const V3_NAMES: [&str; 8] = ["Cámara", "Usuario", "Superior", "Lateral derecha", "Frontal", "Posterior", "Lateral izquierda", "Inferior"];
pub(super) const AX_RED: Color32 = Color32::from_rgb(0xe0, 0x55, 0x3a);
pub(super) const AX_GREEN: Color32 = Color32::from_rgb(0x7f, 0xb0, 0x69);
pub(super) const AX_BLUE: Color32 = Color32::from_rgb(0x4a, 0x8f, 0xd8);

/// Gizmo del ítem elegido: origen en pantalla y punta de cada eje (X, Y = profundidad, Z = altura).
pub(super) struct Giz {
    pub o: Pos2,
    pub ax: [Pos2; 3],
}

pub(super) struct GizDrag {
    pub axis: usize,
    pub start: Pos2,
    /// Vector en pantalla del eje al empezar a arrastrar.
    pub dir: Vec2,
    pub xk: XKey,
}

/// Cámara virtual de la vista 3D (prototipo: `proj`).
struct Proj {
    cam_view: bool,
    cs: Rig,
    yaw: f32,
    pit: f32,
    ortho: bool,
    pw: f32,
    ph: f32,
    cx: f32,
    cy: f32,
    k: f32,
}

impl Proj {
    /// Punto (x, y de la hoja y z de profundidad) → (pantalla, escala, profundidad en la vista).
    fn p(&self, x: f32, y: f32, z: f32) -> (Pos2, f32, f32) {
        if self.cam_view {
            // La vista de la cámara: posición y orientación de la `Rig` (un nodo o dos nodos), con perspectiva de distancia focal fija.
            let v = self.cs.view([x - self.pw / 2.0, y - self.ph / 2.0, z]);
            let s = CAM_DIST / v[2].max(40.0);
            return (Pos2::new(self.cx + v[0] * s * self.k, self.cy + v[1] * s * self.k), s, v[2] + self.cs.pos[2]);
        }
        let (xx, yy) = (x - self.pw / 2.0, y - self.ph / 2.0);
        let (yaw, pit) = (self.yaw.to_radians(), self.pit.to_radians());
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pit.sin_cos();
        let x1 = xx * cy + z * sy;
        let z1 = -xx * sy + z * cy;
        let y2 = yy * cp - z1 * sp;
        let z2 = yy * sp + z1 * cp;
        let s = if self.ortho { 0.85 } else { 5600.0 / (5600.0 + z2).max(40.0) };
        (Pos2::new(self.cx + x1 * s * self.k, self.cy + y2 * s * self.k), s, z2)
    }
}

/// El modo de vista del lado contrario (3 lateral ↔ 6 izquierda, 4 frontal ↔ 5 posterior, 2 superior ↔ 7 inferior); la cámara y
/// la vista de usuario no tienen uno fijo.
pub(super) fn opposite_view(v: u8) -> Option<u8> {
    match v {
        2 => Some(7),
        7 => Some(2),
        3 => Some(6),
        6 => Some(3),
        4 => Some(5),
        5 => Some(4),
        _ => None,
    }
}

/// Cuánto gira la vista 3D al arrastrar `d` píxeles, como Blender: la escena sigue al puntero (arrastrar a la derecha lleva
/// el frente hacia la derecha; hacia abajo, lo de delante baja y se ve más de arriba).
pub(super) fn orbit_delta(d: Vec2) -> (f32, f32) {
    (-d.x * 0.35, d.y * 0.35)
}

impl LeonApp {
    fn cam_state(&self) -> Rig {
        self.project.camera_rig(self.frame)
    }

    fn proj3(&self, rect: Rect, n_w: f32) -> Proj {
        let (pw, ph) = (self.project.width as f32, self.project.height as f32);
        let cam_view = self.v3 == 0;
        let fit = ((rect.width() - n_w - 80.0) / pw).min((rect.height() - 110.0) / ph).max(0.02) * self.zoom3 * if cam_view { 1.0 } else { 0.42 };
        Proj {
            cam_view,
            cs: self.cam_state(),
            yaw: self.yaw,
            pit: self.pitch,
            ortho: self.ortho,
            pw,
            ph,
            cx: rect.min.x + (rect.width() - n_w) / 2.0 + self.pan3.x,
            cy: rect.min.y + rect.height() / 2.0 + self.pan3.y,
            k: fit,
        }
    }

    /// Cambia el modo de vista 3D (0 cámara, 1 usuario, 2 superior, 3 lateral, 4 frontal, 5 posterior, 6 izquierda, 7 inferior).
    pub(super) fn set_v3(&mut self, v: u8) {
        self.v3 = v;
        let (yaw, pitch) = match v {
            1 => (-32.0, 16.0),
            2 => (0.0, 85.0),
            3 => (-90.0, 0.0),
            4 => (0.0, 0.0),
            5 => (180.0, 0.0),
            6 => (90.0, 0.0),
            7 => (0.0, -85.0),
            _ => (self.yaw, self.pitch),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }

    /// Num 9, como en Blender: pasa al lado contrario de la vista (frontal ↔ posterior, derecha ↔ izquierda, superior ↔ inferior;
    /// en la vista de usuario gira medio giro por detrás y vuelve a mirar desde el lado opuesto).
    pub(super) fn flip_view_3d(&mut self) {
        match opposite_view(self.v3) {
            Some(v) => self.set_v3(v),
            None if self.v3 == 0 => self.say("La vista de cámara no tiene lado contrario"),
            None => {
                self.yaw += 180.0;
                self.pitch = -self.pitch;
            }
        }
    }

    pub(super) fn toggle_view3d(&mut self) {
        self.view3d = !self.view3d;
        if self.view3d {
            self.say("Vista 3D: clic central o Alt+arrastrar para orbitar, rueda para acercar");
        }
    }

    /// Teclado de la vista 3D (el teclado numérico de Blender; egui no distingue las teclas numéricas del teclado normal).
    pub(super) fn keys_3d(&mut self, ctx: &egui::Context) {
        if !self.view3d {
            return;
        }
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        let (none, alt) = (Modifiers::NONE, Modifiers::ALT);
        if k(none, Key::Num1) {
            self.set_v3(4);
        } else if k(alt, Key::Num1) {
            self.set_v3(5);
        } else if k(none, Key::Num3) {
            self.set_v3(3);
        } else if k(alt, Key::Num3) {
            self.set_v3(6);
        } else if k(none, Key::Num7) {
            self.set_v3(2);
        } else if k(alt, Key::Num7) {
            self.set_v3(7);
        } else if k(none, Key::Num0) {
            self.set_v3(0);
        } else if k(none, Key::Num9) {
            self.flip_view_3d();
        } else if k(none, Key::Num5) {
            self.ortho = !self.ortho;
            self.say(if self.ortho { "Vista ortográfica" } else { "Vista en perspectiva" });
        }
        for (key, dy, dp) in [(Key::Num4, -15.0, 0.0), (Key::Num6, 15.0, 0.0), (Key::Num8, 0.0, -15.0), (Key::Num2, 0.0, 15.0)] {
            if k(none, key) {
                self.yaw += dy;
                self.pitch = (self.pitch + dp).clamp(-85.0, 85.0);
                self.v3 = 1;
            }
        }
        if k(none, Key::Plus) || k(none, Key::Equals) {
            self.zoom3 = (self.zoom3 * 1.15).clamp(0.1, 4.0);
        }
        if k(none, Key::Minus) {
            self.zoom3 = (self.zoom3 / 1.15).clamp(0.1, 4.0);
        }
        if k(none, Key::Period) {
            self.pan3 = Vec2::ZERO;
            self.zoom3 = 1.0;
        }
    }

    /// Cicla el espacio de la capa i: 2D → BG → MG → FG → 2D, como la etiqueta de plano del prototipo. Una capa 2D queda fija al
    /// tamaño de la cámara; una 3D tiene eje Z y se anima ante la cámara.
    pub(super) fn cycle_plane(&mut self, i: usize) {
        if self.project.layers[i].kind == LayerKind::Camera || self.project.layers[i].locked {
            return;
        }
        self.checkpoint();
        self.project.layers[i].next_space();
    }

    /// Pasa la capa i de 2D a 3D (en el plano que tuviera) o de 3D a 2D.
    pub(super) fn toggle_3d(&mut self, i: usize) {
        if self.project.layers[i].kind == LayerKind::Camera || self.project.layers[i].locked {
            return;
        }
        self.checkpoint();
        let l = &mut self.project.layers[i];
        l.is3d = !l.is3d;
        if l.is3d {
            l.depth = plane_z(l.plane);
        }
    }

    /// Mueve la cámara en X en el fotograma actual (control «Cámara X»).
    fn set_camera_x(&mut self, x: f32) {
        if let Some(i) = self.project.layers.iter().position(|l| l.kind == LayerKind::Camera && l.visible) {
            let old = self.project.layers[i].transform_at(self.frame);
            let mut t = old;
            t.x = x;
            self.project.layers[i].tracks.set_changed(self.frame, &t, &old);
        }
    }

    // ---------- Entrada ----------

    fn giz_hit(&self, p: Pos2) -> Option<usize> {
        let g = self.giz.as_ref()?;
        let mut best = None;
        let mut bd = 14.0;
        for (i, q) in g.ax.iter().enumerate() {
            let d = *q - g.o;
            let l2 = d.length_sq().max(1.0);
            let t = (((p - g.o).dot(d)) / l2).clamp(0.0, 1.0);
            let dist = (g.o + d * t - p).length();
            if dist < bd && t > 0.25 {
                bd = dist;
                best = Some(i);
            }
        }
        best
    }

    fn input_3d(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, n_w: f32) {
        let ctx = ui.ctx();
        let cam_tool = self.tool == Tool::Camera;
        if resp.hovered() {
            let sc = ctx.input(|i| i.raw_scroll_delta.y);
            if sc != 0.0 {
                if cam_tool {
                    // Con la herramienta Cámara la rueda acerca o aleja la cámara, no la vista.
                    self.camera_wheel(sc);
                } else {
                    self.zoom3 = (self.zoom3 * 1.0015f32.powf(sc)).clamp(0.1, 4.0);
                }
            }
        }
        let primary = ctx.input(|i| i.pointer.primary_down());
        // Arrastrar un eje del gizmo mueve el ítem elegido.
        if resp.drag_started_by(egui::PointerButton::Primary) && !cam_tool {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some(axis) = self.giz_hit(p) {
                    if !self.locked() {
                        self.checkpoint();
                        let g = self.giz.as_ref().unwrap();
                        self.giz_drag = Some(GizDrag {
                            axis,
                            start: p,
                            dir: g.ax[axis] - g.o,
                            xk: self.layer().transform_at(self.frame),
                        });
                    }
                }
            }
        }
        if let Some(gd) = &self.giz_drag {
            if primary {
                if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                    let d = p - gd.start;
                    let t = d.dot(gd.dir) / gd.dir.length_sq().max(1.0);
                    let mut xk = gd.xk;
                    match gd.axis {
                        0 => xk.x += 150.0 * t,
                        // La profundidad se anima como el resto: arrastrar el eje pone una clave de profundidad.
                        1 => xk.dz += 360.0 * t,
                        _ => xk.y -= 150.0 * t,
                    }
                    let f = self.frame;
                    let cl = self.cl;
                    let l = &mut self.project.layers[cl];
                    l.tracks.set_changed(f, &xk, &gd.xk);
                }
            } else {
                self.giz_drag = None;
            }
            return;
        }
        let space = !Self::typing(ctx) && ctx.input(|i| i.key_down(Key::Space));
        if cam_tool && !space && (resp.dragged_by(egui::PointerButton::Primary) || matches!(self.gesture, Some(Gesture::Camera { .. }))) {
            // Herramienta Cámara: el arrastre con el botón izquierdo orbita, desplaza o acerca la cámara activa (en cualquier vista).
            // Los píxeles se pasan a unidades de escena con el encuadre de la vista, como hace el visor 2D.
            let k = self.proj3(rect, n_w).k.max(0.01);
            let at = |p: Pos2| [p.x / k, p.y / k];
            if self.gesture.is_none() {
                if let Some(p) = ctx.input(|i| i.pointer.press_origin()) {
                    let (shift, command) = ctx.input(|i| (i.modifiers.shift, i.modifiers.command));
                    self.playing = false;
                    self.camera_begin(at(p), shift, command);
                }
            }
            if self.gesture.is_some() {
                match ctx.input(|i| i.pointer.interact_pos()) {
                    Some(p) if primary => self.camera_continue(at(p)),
                    _ => self.finish_gesture(),
                }
            }
            return;
        }
        let alt = ctx.input(|i| i.modifiers.alt);
        let pan = (resp.dragged_by(egui::PointerButton::Primary) && (self.tool == Tool::Hand || space)) || (resp.dragged_by(egui::PointerButton::Secondary));
        if pan {
            self.pan3 += resp.drag_delta();
            if space {
                self.space_panned = true;
            }
        } else if resp.dragged_by(egui::PointerButton::Middle) && ctx.input(|i| i.modifiers.shift) {
            // Como en Blender: Mayús + botón central desplaza la vista.
            self.pan3 += resp.drag_delta();
        } else if resp.dragged_by(egui::PointerButton::Middle) && ctx.input(|i| i.modifiers.command) {
            // Ctrl + botón central acerca y aleja (arrastrar hacia abajo acerca).
            self.zoom3 = (self.zoom3 * 1.01f32.powf(resp.drag_delta().y)).clamp(0.1, 4.0);
        } else if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Primary) {
            let (dyaw, dpitch) = orbit_delta(resp.drag_delta());
            let _ = alt;
            self.yaw += dyaw;
            self.pitch = (self.pitch + dpitch).clamp(-85.0, 85.0);
            self.v3 = 1;
        }
    }

    /// G, S o R en la vista 3D: el puntero se convierte con la proyección de la vista (cuánto se mueve en pantalla cada eje de la
    /// capa). Devuelve el centro y las direcciones de los ejes para las guías.
    fn modal_input_3d(&mut self, ui: &egui::Ui, rect: Rect, n_w: f32) -> Option<(Pos2, [Vec2; 3])> {
        let v = self.proj3(rect, n_w);
        let (pw, ph) = (v.pw, v.ph);
        let f = self.frame;
        let l = &self.project.layers[self.cl];
        let vl = Proj { cs: if l.is3d { v.cs } else { Rig::default() }, ..v };
        let [cx, cy] = self.project.effective_flat_at(self.cl, f).center(pw, ph);
        let z = l.z_at(f);
        let o = vl.p(cx, cy, z).0;
        let basis = [vl.p(cx + 100.0, cy, z).0 - o, vl.p(cx, cy + 100.0, z).0 - o, vl.p(cx, cy, z + 100.0).0 - o].map(|b| b / 100.0);
        let cur = ui.ctx().input(|i| i.pointer.latest_pos()).map(|p| p.to_vec2());
        self.modal_step(ui.ctx(), super::modal::ModalIn { cur, pivot: o.to_vec2(), basis });
        Some((o, super::modal::dirs(basis)))
    }

    // ---------- Dibujo ----------

    pub(super) fn viewer_3d(&mut self, ui: &mut egui::Ui, rect: Rect, resp: egui::Response, n_w: f32) {
        let guide = if self.modal_on() {
            self.modal_input_3d(ui, rect, n_w)
        } else {
            self.input_3d(ui, &resp, rect, n_w);
            None
        };
        self.paint_3d(ui, rect, n_w);
        self.viewport_hud(ui, rect);
        self.hud_3d(ui, rect);
        if guide.is_some() {
            self.paint_modal(&ui.painter_at(rect), rect, guide);
        }
        if resp.hovered() {
            let ctx = ui.ctx();
            if self.giz_drag.is_some() || resp.hover_pos().map_or(false, |p| self.giz_hit(p).is_some()) {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            } else {
                ctx.set_cursor_icon(egui::CursorIcon::Move);
            }
        }
    }

    /// Dibuja el cubo de cada colección visible: abarca el encuadre de sus capas y su profundidad, con las aristas punteadas.
    fn paint_collection_cubes(&self, painter: &egui::Painter, v: &Proj, f: u32) {
        let (pw, ph) = (v.pw, v.ph);
        let n = self.project.layers.len();
        let any_solo = self.project.layers.iter().any(|l| l.solo);
        for ci in 0..n {
            let c = &self.project.layers[ci];
            if c.kind != LayerKind::Collection || !c.visible || !c.active_at(f) {
                continue;
            }
            let members: Vec<usize> = (0..n)
                .filter(|&m| self.project.shows(m, f, any_solo) && !matches!(self.project.layers[m].kind, LayerKind::Camera | LayerKind::Light) && self.project.ancestors(m).contains(&ci))
                .collect();
            if members.is_empty() {
                continue;
            }
            let zs: Vec<f32> = members.iter().map(|&m| self.project.layers[m].z_at(f)).collect();
            let (zmin, zmax) = (zs.iter().cloned().fold(f32::MAX, f32::min), zs.iter().cloned().fold(f32::MIN, f32::max));
            // Cuántos niveles de colecciones hay dentro de esta: cada nivel hace el cubo un poco más grande que el de dentro.
            let base = self.project.depth_of(ci);
            let inner = (0..n).filter(|&d| self.project.layers[d].kind == LayerKind::Collection && self.project.ancestors(d).contains(&ci)).map(|d| self.project.depth_of(d) - base).max().unwrap_or(0) as f32;
            let (mxy, mz) = (40.0 + 28.0 * inner, 70.0 + 50.0 * inner);
            let (z0, z1) = (zmin - mz, zmax + mz);
            let tg = self.project.effective_flat_at(ci, f);
            let pt = |x: f32, y: f32, z: f32| {
                let q = tg.apply(pw, ph, [x, y]);
                v.p(q[0], q[1], z).0
            };
            let xy = [(-mxy, -mxy), (pw + mxy, -mxy), (pw + mxy, ph + mxy), (-mxy, ph + mxy)];
            let front: Vec<Pos2> = xy.iter().map(|(x, y)| pt(*x, *y, z0)).collect();
            let back: Vec<Pos2> = xy.iter().map(|(x, y)| pt(*x, *y, z1)).collect();
            let col = if ci == self.cl { ACCENT } else { with_alpha(c32(c.kind.tint()), 0.85) };
            let st = stk(if ci == self.cl { 1.6 } else { 1.3 }, col);
            for ring in [&front, &back] {
                let mut pts = ring.clone();
                pts.push(ring[0]);
                painter.add(Shape::dashed_line(&pts, st, 6.0, 4.0));
            }
            for k in 0..4 {
                painter.add(Shape::dashed_line(&[front[k], back[k]], st, 6.0, 4.0));
            }
            painter.text(front[0] + Vec2::new(4.0, -8.0), Align2::LEFT_BOTTOM, format!("▢ {}", c.name), semi(10.0), col);
        }
    }
    fn paint_3d(&mut self, ui: &mut egui::Ui, rect: Rect, n_w: f32) {
        let painter = ui.painter_at(rect);
        let v = self.proj3(rect, n_w);
        let f = self.frame;
        let (pw, ph) = (v.pw, v.ph);
        let g = (self.light_gray / 100.0 * 255.0).round().clamp(0.0, 255.0) as u8;
        painter.rect_filled(rect, 0.0, Color32::from_gray(g));
        let light_bg = g > 140;
        let ink = if light_bg { Color32::from_rgba_unmultiplied(42, 36, 32, 190) } else { Color32::from_rgba_unmultiplied(242, 232, 218, 190) };

        // Rejilla de suelo
        if !v.cam_view {
            let mut gx = -1800.0;
            while gx <= 1800.0 {
                let (a, b) = (v.p(pw / 2.0 + gx, ph + 60.0, -2600.0).0, v.p(pw / 2.0 + gx, ph + 60.0, 1600.0).0);
                let col = if gx == 0.0 { Color32::from_rgba_unmultiplied(127, 176, 105, 140) } else { Color32::from_rgba_unmultiplied(128, 128, 128, 36) };
                painter.line_segment([a, b], stk(1.0, col));
                gx += 200.0;
            }
            let mut gz = -2600.0;
            while gz <= 1600.0 {
                let (a, b) = (v.p(pw / 2.0 - 1800.0, ph + 60.0, gz).0, v.p(pw / 2.0 + 1800.0, ph + 60.0, gz).0);
                let col = if gz == 0.0 { Color32::from_rgba_unmultiplied(224, 108, 90, 140) } else { Color32::from_rgba_unmultiplied(128, 128, 128, 36) };
                painter.line_segment([a, b], stk(1.0, col));
                gz += 200.0;
            }
        }

        // Capas visibles, de la más lejana a la más cercana
        let any_solo = self.project.layers.iter().any(|l| l.solo);
        let mut order: Vec<(usize, f32)> = (0..self.project.layers.len())
            .filter(|&i| {
                let l = &self.project.layers[i];
                self.project.shows(i, f, any_solo) && !matches!(l.kind, LayerKind::Camera | LayerKind::Light)
            })
            .map(|i| (i, v.p(pw / 2.0, ph / 2.0, self.project.layers[i].z_at(f)).2))
            .collect();
        order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        // Rieles de la mesa multiplano
        if !v.cam_view && order.len() > 1 {
            let zs: Vec<f32> = order.iter().map(|(i, _)| self.project.layers[*i].z_at(f)).collect();
            let zmin = zs.iter().cloned().fold(f32::MAX, f32::min);
            let zmax = zs.iter().cloned().fold(f32::MIN, f32::max);
            for (qx, qy) in [(-60.0, -60.0), (pw + 60.0, -60.0), (pw + 60.0, ph + 60.0), (-60.0, ph + 60.0)] {
                painter.line_segment([v.p(qx, qy, zmin - 60.0).0, v.p(qx, qy, zmax + 60.0).0], stk(1.5, Color32::from_rgba_unmultiplied(197, 143, 94, 90)));
            }
        }

        let op = (self.view_op / 100.0).clamp(0.1, 1.0);
        // Desde la cámara solo se ve lo que cae dentro del encuadre.
        let frame_rect = Rect::from_two_pos(v.p(0.0, 0.0, 0.0).0, v.p(pw, ph, 0.0).0);
        let layers_p = if v.cam_view { painter.with_clip_rect(frame_rect.intersect(rect)) } else { painter.clone() };
        let farthest = order.first().map(|o| o.0);
        let painter_all = painter;
        let painter = layers_p;
        for (i, _) in &order {
            let l = &self.project.layers[*i];
            let sel = *i == self.cl;
            // Las capas 2D están fijas a la cámara: no las mueven su posición, su giro ni su distancia.
            let vl = Proj { cs: if l.is3d { v.cs } else { Rig::default() }, ..v };
            let z = l.z_at(f);
            let ls = 1.0_f32;
            // La transformación incluye la de sus madres y la de sus colecciones.
            let t = self.project.effective_flat_at(*i, f);
            let [cx, cy] = t.center(pw, ph);
            let c = (cx, cy);
            if l.kind == LayerKind::Null {
                let q = vl.p(c.0, c.1, z).0;
                let col = if sel { ACCENT } else { Color32::from_rgb(0xb7, 0xa2, 0xe6) };
                let r = Rect::from_center_size(q, Vec2::splat(20.0));
                painter.add(Shape::dashed_line(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], stk(1.2, col), 3.0, 3.0));
                continue;
            }
            // Una capa inclinada (rotación X/Y, orientación, escala por eje o anclaje Z) se proyecta punto a punto con su matriz 3D;
            // si no, como siempre (el marco queda en el plano de la capa).
            let tilted = l.is3d && t.needs_homography();
            let corners: Vec<Pos2> = [(-30.0, -30.0), (pw + 30.0, -30.0), (pw + 30.0, ph + 30.0), (-30.0, ph + 30.0)]
                .iter()
                .map(|(qx, qy)| {
                    if tilted {
                        let q = t.apply3(pw, ph, [*qx, *qy]);
                        vl.p(q[0], q[1], z + q[2]).0
                    } else {
                        vl.p(pw / 2.0 + (qx - pw / 2.0) * ls, ph / 2.0 + (qy - ph / 2.0) * ls, z).0
                    }
                })
                .collect();
            if l.kind == LayerKind::Solid {
                painter.add(Shape::convex_polygon(corners.clone(), with_alpha(c32(l.solid), l.opacity * t.o * op), EStroke::NONE));
            } else if l.is3d && l.plane == 0 && Some(*i) == farthest {
                painter.add(Shape::convex_polygon(corners.clone(), with_alpha(c32(self.project.background), 0.5), EStroke::NONE));
            } else if !vl.cam_view {
                let fill = if sel { Color32::from_rgba_unmultiplied(253, 103, 36, 18) } else { Color32::from_rgba_unmultiplied(220, 235, 245, 13) };
                painter.add(Shape::convex_polygon(corners.clone(), fill, EStroke::NONE));
            }
            if !vl.cam_view {
                let mut ring = corners.clone();
                ring.push(corners[0]);
                if sel {
                    painter.add(Shape::line(ring.clone(), stk(1.3, ACCENT)));
                } else {
                    painter.add(Shape::dashed_line(&ring, stk(1.3, Color32::from_rgba_unmultiplied(200, 215, 225, 115)), 6.0, 4.0));
                }
                let sh: Vec<Pos2> = ring.iter().map(|q| *q + Vec2::new(2.0, 3.0)).collect();
                painter.add(Shape::line(sh, stk(1.0, Color32::from_rgba_unmultiplied(200, 215, 225, 38))));
            }
            // Dibujo de la capa en su plano
            if let Some(d) = l.drawing_at(f) {
                let map = |p: [f32; 2]| {
                    let q = if tilted { t.apply3(pw, ph, p) } else { let q = t.apply(pw, ph, p); [q[0], q[1], 0.0] };
                    vl.p(c.0 + (q[0] - c.0) * ls, c.1 + (q[1] - c.1) * ls, z + q[2]).0
                };
                let sc = vl.p(c.0, c.1, z).1 * vl.k * ls * t.s.abs();
                let alpha = l.opacity * t.o * op;
                super::canvas::paint_raster(&painter, d, &map, alpha, 0);
                for s in &d.strokes {
                    paint_stroke(&painter, s, &map, sc, None, alpha);
                }
            }
            if !vl.cam_view {
                let tint = match (l.is3d, l.plane) {
                    (true, 0) => Color32::from_rgb(0x8f, 0xb3, 0xcf),
                    (true, 2) => Color32::from_rgb(0xa8, 0xcf, 0x8f),
                    _ => Color32::from_rgb(0xf0, 0xb0, 0x80),
                };
                let tag = if l.is3d { format!("{}  {}  Y {:.0}", plane_name(l.plane), l.name, z) } else { format!("2D  {}", l.name) };
                painter.text(corners[0] + Vec2::new(4.0, -6.0), Align2::LEFT_BOTTOM, tag, semi(10.0), tint);
            }
        }

        let painter = painter_all;
        if v.cam_view {
            painter.rect_stroke(frame_rect, 0.0, stk(1.0, Color32::from_black_alpha(160)), EStrokeKind::Outside);
        }
        // Colecciones: un cubo de lados punteados que envuelve a las capas que contiene (y, dentro de él, los de las colecciones
        // que contiene a su vez, un poco más pequeños).
        if !v.cam_view {
            self.paint_collection_cubes(&painter, &v, f);
        }
        // Cámaras y luces como objetos en la escena
        if !v.cam_view {
            for (i, l) in self.project.layers.iter().enumerate() {
                if !l.visible {
                    continue;
                }
                let sel = i == self.cl;
                let t = l.transform_at(f);
                let (cxp, cyp) = (pw / 2.0 + t.x, ph / 2.0 + t.y);
                if l.kind == LayerKind::Camera {
                    let col = if sel { ACCENT } else if light_bg { Color32::from_rgb(0x1a, 0x1a, 0x1a) } else { Color32::from_rgb(0xd8, 0xcf, 0xc2) };
                    // El cuerpo y la pirámide de visión se orientan con la misma pose que usa el visor y la exportación.
                    let rig = Rig::new(&t, l.depth_at(f), l.cam);
                    let (hw, hh) = (pw * 0.13, ph * 0.13);
                    let len = (rig.pos[2] * 0.28).abs().max(120.0);
                    let at = |dx: f32, dy: f32, dl: f32| {
                        let o = mat_vec(&rig.rot, [dx, dy, dl]);
                        v.p(pw / 2.0 + rig.pos[0] + o[0], ph / 2.0 + rig.pos[1] + o[1], rig.pos[2] + o[2]).0
                    };
                    let ap = at(0.0, 0.0, 0.0);
                    let b: Vec<Pos2> = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].iter().map(|(dx, dy)| at(*dx, *dy, len)).collect();
                    let st = stk(if sel { 1.8 } else { 1.4 }, col);
                    for q in &b {
                        painter.line_segment([ap, *q], st);
                    }
                    painter.add(Shape::closed_line(b.clone(), st));
                    let (t0, t1, t2) = (at(-hw * 0.5, -hh - 12.0, len), at(hw * 0.5, -hh - 12.0, len), at(0.0, -hh - 90.0, len));
                    painter.add(Shape::convex_polygon(vec![t0, t1, t2], col, EStroke::NONE));
                    // De dos nodos: la línea hasta el punto de interés.
                    if let Some(i) = rig.interest {
                        let q = v.p(pw / 2.0 + i[0], ph / 2.0 + i[1], i[2]).0;
                        painter.add(Shape::dashed_line(&[ap, q], stk(1.0, col), 4.0, 3.0));
                        painter.circle_stroke(q, 5.0, stk(1.3, col));
                    }
                    painter.text(ap + Vec2::new(6.0, 14.0), Align2::LEFT_CENTER, &l.name, FontId::proportional(10.0), ink);
                    // Encuadre de la cámara en el plano medio
                    let fr: Vec<Pos2> = [(0.0, 0.0), (pw, 0.0), (pw, ph), (0.0, ph), (0.0, 0.0)].iter().map(|(qx, qy)| v.p(qx + t.x, qy + t.y, 0.0).0).collect();
                    painter.add(Shape::dashed_line(&fr, stk(1.0, Color32::from_rgba_unmultiplied(128, 128, 128, 180)), 2.0, 4.0));
                }
                if l.kind == LayerKind::Light {
                    let q = v.p(cxp, cyp, l.depth_at(f)).0;
                    let col = if sel { ACCENT } else { Color32::from_rgb(0xf2, 0xd2, 0x7a) };
                    painter.circle_stroke(q, 8.0, stk(1.5, col));
                    for a in 0..8 {
                        let an = a as f32 * std::f32::consts::FRAC_PI_4;
                        let d = Vec2::new(an.cos(), an.sin());
                        painter.line_segment([q + d * 12.0, q + d * 18.0], stk(1.5, col));
                    }
                }
            }
        }

        // Gizmo del ítem elegido (X rojo, Y verde = profundidad, Z azul = altura)
        self.giz = None;
        let l = &self.project.layers[self.cl];
        if (l.is3d || l.kind == LayerKind::Camera) && !(v.cam_view && l.kind == LayerKind::Camera) {
            let [cx, cy] = l.transform_at(f).center(pw, ph);
            let base = (cx, cy, l.z_at(f));
            let len = 150.0;
            let o = v.p(base.0, base.1, base.2).0;
            let ends = [(AX_RED, [len, 0.0, 0.0]), (AX_GREEN, [0.0, 0.0, len * 2.4]), (AX_BLUE, [0.0, -len, 0.0])];
            let mut ax = [Pos2::ZERO; 3];
            for (n, (col, w)) in ends.iter().enumerate() {
                let q = v.p(base.0 + w[0], base.1 + w[1], base.2 + w[2]).0;
                ax[n] = q;
                painter.line_segment([o, q], stk(2.5, *col));
                let d = (q - o).normalized();
                let n2 = Vec2::new(-d.y, d.x);
                painter.add(Shape::convex_polygon(vec![q + d * 9.0, q + n2 * 5.0, q - n2 * 5.0], *col, EStroke::NONE));
            }
            painter.circle_filled(o, 4.0, Color32::WHITE);
            self.giz = Some(Giz { o, ax });
        }

        // Rótulo de la vista
        let l = &self.project.layers[self.cl];
        let proj_name = if v.cam_view { "" } else if self.ortho { " ortográfica" } else { " perspectiva" };
        painter.text(rect.left_bottom() + Vec2::new(12.0, -50.0), Align2::LEFT_BOTTOM, format!("{}{}   |   {}", V3_NAMES[self.v3 as usize], proj_name, l.name), FontId::proportional(11.0), ink);

        // Gizmo de navegación (arriba a la derecha)
        let gc = Pos2::new(rect.max.x - n_w - 46.0, rect.min.y + 86.0);
        painter.circle_filled(gc, 34.0, Color32::from_rgba_unmultiplied(20, 19, 18, 140));
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        for (name, col, a) in [("X", AX_RED, [60.0, 0.0, 0.0]), ("Y", AX_GREEN, [0.0, 0.0, 60.0]), ("Z", AX_BLUE, [0.0, -60.0, 0.0])] {
            let (x1, z1) = (a[0] * cy + a[2] * sy, -a[0] * sy + a[2] * cy);
            let y2 = a[1] * cp - z1 * sp;
            let mut d = Vec2::new(x1, y2);
            d = if d.length() > 0.5 { d.normalized() * 24.0 } else { Vec2::ZERO };
            if v.cam_view {
                d = match name {
                    "X" => Vec2::new(24.0, 0.0),
                    "Z" => Vec2::new(0.0, -24.0),
                    _ => Vec2::ZERO,
                };
            }
            painter.line_segment([gc, gc + d], stk(2.0, col));
            painter.circle_filled(gc + d, 7.0, col);
            painter.text(gc + d, Align2::CENTER_CENTER, name, semi(9.0), Color32::from_rgb(0x14, 0x13, 0x12));
        }
    }

    /// Controles inferiores de la vista 3D: vistas, cámara X y ayuda.
    fn hud_3d(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let band = Rect::from_min_size(Pos2::new(rect.min.x + 8.0, rect.max.y - 38.0), Vec2::new(620.0, 30.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(band).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().item_spacing.x = 6.0;
        let views: [(&str, u8); 4] = [("Cámara", 0), ("Personalizada", 1), ("Superior", 2), ("Lateral", 3)];
        let mut set = None;
        hud::pill_frame().show(&mut c, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (name, id) in views {
                let on = self.v3 == id;
                let b = egui::Button::new(RichText::new(name).size(12.0).color(if on { ACCENT_INK } else { MU }))
                    .corner_radius(10.0);
                let (fill, hover) = if on { (ACCENT, ACCENT2) } else { (Color32::TRANSPARENT, Color32::from_white_alpha(35)) };
                if super::shell::hover_button(ui, b, fill, hover, Color32::TRANSPARENT).clicked() {
                    set = Some(id);
                }
            }
        });
        if let Some(id) = set {
            self.set_v3(id);
        }
        let cam = self.project.layers.iter().position(|l| l.kind == LayerKind::Camera && l.visible);
        hud::pill_frame().show(&mut c, |ui| {
            ui.label(RichText::new("Cámara X").size(12.0).color(MU));
            let mut x = cam.map_or(0.0, |i| self.project.layers[i].transform_at(self.frame).x);
            ui.spacing_mut().slider_width = 90.0;
            let r = ui.add_enabled(cam.is_some(), egui::Slider::new(&mut x, -400.0..=400.0).show_value(false));
            if r.drag_started() || (r.changed() && !r.dragged()) {
                self.checkpoint();
            }
            if r.changed() {
                self.set_camera_x(x);
            }
            if cam.is_none() {
                r.on_disabled_hover_text("Agrega una capa Cámara con Mayús+A");
            }
        });
        hud::pill_frame().show(&mut c, |ui| {
            ui.label(RichText::new("Clic central: orbitar · Mayús: desplazar · Ctrl: acercar").size(12.0).color(MU));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Interp, Layer, Project};
    use crate::tracks::Prop;

    #[test]
    fn num_9_va_al_lado_contrario_y_volver_a_pulsarla_regresa() {
        for v in 2..=7u8 {
            let o = opposite_view(v).expect("lado contrario");
            assert_ne!(o, v);
            assert_eq!(opposite_view(o), Some(v));
        }
        assert_eq!(opposite_view(0), None);
        assert_eq!(opposite_view(1), None);
    }

    /// Orbitar como Blender (Issue #208): la escena sigue al puntero. Arrastrar a la derecha lleva a la derecha lo que está
    /// delante (cerca de la cámara); arrastrar hacia abajo baja lo de delante.
    #[test]
    fn orbitar_con_el_raton_sigue_al_puntero_como_blender() {
        let proj = |yaw: f32, pit: f32| Proj { cam_view: false, cs: Rig::default(), yaw, pit, ortho: false, pw: 400.0, ph: 200.0, cx: 0.0, cy: 0.0, k: 1.0 };
        let near = |v: &Proj| v.p(200.0, 100.0, -400.0).0; // un punto delante del centro
        let (yaw, pit) = (-32.0, 16.0);
        let before = near(&proj(yaw, pit));
        let (dy, dp) = orbit_delta(Vec2::new(40.0, 0.0));
        let right = near(&proj(yaw + dy, pit + dp));
        assert!(right.x > before.x, "a la derecha: lo de delante va a la derecha ({} -> {})", before.x, right.x);
        let (dy, dp) = orbit_delta(Vec2::new(0.0, 40.0));
        let down = near(&proj(yaw + dy, pit + dp));
        assert!(down.y > before.y, "hacia abajo: lo de delante baja ({} -> {})", before.y, down.y);
    }

    #[test]
    fn en_la_vista_de_camara_una_capa_inclinada_se_proyecta_como_su_homografia() {
        let mut p = Project::blank(400, 200, 24, 10);
        p.layers.clear();
        let mut l = Layer::new("a");
        l.is3d = true;
        l.depth = -300.0;
        l.tracks.set(Prop::RotY, 0, [45.0, 0.0], Interp::Linear);
        l.tracks.set(Prop::RotX, 0, [-20.0, 0.0], Interp::Linear);
        l.tracks.set(Prop::Position, 0, [30.0, -10.0], Interp::Linear);
        p.layers.push(l);
        let (pw, ph) = (400.0, 200.0);
        // Vista de cámara con la cámara por defecto, a escala 1 y centrada en el encuadre.
        let v = Proj { cam_view: true, cs: Rig::default(), yaw: 0.0, pit: 0.0, ortho: false, pw, ph, cx: pw / 2.0, cy: ph / 2.0, k: 1.0 };
        let t = p.effective_flat_at(0, 0);
        let hm = p.layer_homography(0, 0).expect("inclinada");
        let z = p.layers[0].z_at(0);
        for c in [[0.0, 0.0], [pw, 0.0], [pw, ph], [0.0, ph]] {
            let q = t.apply3(pw, ph, c);
            let got = v.p(q[0], q[1], z + q[2]).0;
            let want = crate::space3d::project(&hm, c).expect("delante de la cámara");
            assert!((got.x - want[0]).abs() < 0.5 && (got.y - want[1]).abs() < 0.5, "{c:?}: {got:?} vs {want:?}");
        }
    }

    #[test]
    fn en_la_vista_de_camara_con_la_camara_girada_coincide_con_la_homografia_de_la_exportacion() {
        let mut p = Project::blank(400, 200, 24, 10);
        p.layers.clear();
        let mut l = Layer::new("a");
        l.is3d = true;
        l.depth = -200.0;
        p.layers.push(l);
        let mut cam = Layer::new("cam");
        cam.kind = LayerKind::Camera;
        cam.is3d = true;
        cam.depth = -CAM_DIST;
        cam.tracks.set(Prop::RotY, 0, [20.0, 0.0], Interp::Linear);
        cam.tracks.set(Prop::Position, 0, [30.0, -10.0], Interp::Linear);
        p.layers.push(cam);
        let (pw, ph) = (400.0, 200.0);
        let v = Proj { cam_view: true, cs: p.camera_rig(0), yaw: 0.0, pit: 0.0, ortho: false, pw, ph, cx: pw / 2.0, cy: ph / 2.0, k: 1.0 };
        let hm = p.layer_homography(0, 0).expect("la cámara gira");
        let z = p.layers[0].z_at(0);
        for c in [[0.0, 0.0], [pw, 0.0], [pw, ph], [0.0, ph]] {
            let got = v.p(c[0], c[1], z).0;
            let want = crate::space3d::project(&hm, c).expect("delante de la cámara");
            assert!((got.x - want[0]).abs() < 0.5 && (got.y - want[1]).abs() < 0.5, "{c:?}: {got:?} vs {want:?}");
        }
    }
}
