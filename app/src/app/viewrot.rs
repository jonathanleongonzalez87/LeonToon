//! Rotar vista (R): el visor gira como una hoja sobre la mesa; el dibujo no cambia (Issue #12).
//!
//! La hoja se pinta como siempre, sin girar, en una capa aparte; después se tesela, se recorta y se giran
//! sus vértices alrededor del centro de la hoja. El puntero se convierte con el giro contrario. Sin giro
//! no se usa nada de esto.

use super::*;
use egui::emath::Rot2;
use egui::epaint::{ClippedShape, Mesh, Primitive, Vertex};
use std::f32::consts::{PI, TAU};

/// Pasos de giro con Mayús.
const SNAP: f32 = PI / 12.0;
/// Más cerca de cero que esto, la vista queda derecha.
const STRAIGHT: f32 = PI / 360.0;

/// Ángulo entre -180° y 180°; con `snap`, de 15° en 15°.
pub(super) fn tidy_angle(a: f32, snap: bool) -> f32 {
    let a = if snap { (a / SNAP).round() * SNAP } else { a };
    let a = a - TAU * (a / TAU).round();
    if a.abs() < STRAIGHT {
        0.0
    } else {
        a
    }
}

/// Giro de la vista alrededor de `center` (en pantalla).
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub angle: f32,
    pub center: Pos2,
}

impl Turn {
    /// De la hoja sin girar a la pantalla.
    pub fn apply(&self, p: Pos2) -> Pos2 {
        if self.angle == 0.0 {
            return p;
        }
        self.center + Rot2::from_angle(self.angle) * (p - self.center)
    }

    /// De la pantalla a la hoja sin girar.
    pub fn undo(&self, p: Pos2) -> Pos2 {
        Turn { angle: -self.angle, center: self.center }.apply(p)
    }

    /// Rectángulo que ocupa `r` girado.
    pub fn bounds(&self, r: Rect) -> Rect {
        let mut out = Rect::NOTHING;
        for p in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
            out.extend_with(self.apply(p));
        }
        out
    }

    /// Rectángulo (sin girar) que contiene todo lo que puede verse dentro de `screen`.
    pub fn visible(&self, screen: Rect) -> Rect {
        Turn { angle: -self.angle, center: self.center }.bounds(screen)
    }
}

fn mix(a: Vertex, b: Vertex, t: f32) -> Vertex {
    let c = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    let (p, q) = (a.color, b.color);
    Vertex {
        pos: a.pos + (b.pos - a.pos) * t,
        uv: a.uv + (b.uv - a.uv) * t,
        color: Color32::from_rgba_premultiplied(c(p.r(), q.r()), c(p.g(), q.g()), c(p.b(), q.b()), c(p.a(), q.a())),
    }
}

/// Recorta los triángulos de la malla al rectángulo `clip` (antes de girar, donde aún es un rectángulo).
pub(super) fn clip_mesh(mesh: &Mesh, clip: Rect) -> Mesh {
    let mut out = Mesh { texture_id: mesh.texture_id, ..Default::default() };
    // Distancia hacia dentro de cada uno de los cuatro lados.
    let sides: [fn(Pos2, Rect) -> f32; 4] = [|p, r| p.x - r.min.x, |p, r| r.max.x - p.x, |p, r| p.y - r.min.y, |p, r| r.max.y - p.y];
    let mut poly: Vec<Vertex> = Vec::with_capacity(8);
    let mut next: Vec<Vertex> = Vec::with_capacity(8);
    for tri in mesh.indices.chunks_exact(3) {
        poly.clear();
        poly.extend(tri.iter().map(|i| mesh.vertices[*i as usize]));
        if !poly.iter().all(|v| clip.contains(v.pos)) {
            for side in sides {
                next.clear();
                for k in 0..poly.len() {
                    let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                    let (da, db) = (side(a.pos, clip), side(b.pos, clip));
                    if da >= 0.0 {
                        next.push(a);
                    }
                    if (da >= 0.0) != (db >= 0.0) {
                        next.push(mix(a, b, da / (da - db)));
                    }
                }
                std::mem::swap(&mut poly, &mut next);
                if poly.is_empty() {
                    break;
                }
            }
        }
        if poly.len() < 3 {
            continue;
        }
        let first = out.vertices.len() as u32;
        out.vertices.extend_from_slice(&poly);
        for k in 1..poly.len() as u32 - 1 {
            out.indices.extend_from_slice(&[first, first + k, first + k + 1]);
        }
    }
    out
}

/// Capa auxiliar donde se pinta la hoja sin girar. `visible` es la zona (sin girar) que puede llegar a verse.
pub(super) fn offscreen(ctx: &egui::Context, visible: Rect) -> egui::Painter {
    let mut p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("vista_girada")));
    p.set_clip_rect(visible);
    p
}

/// Gira lo pintado en la capa auxiliar y lo añade a `out`.
pub(super) fn flush(ctx: &egui::Context, offscreen: &egui::Painter, turn: Turn, out: &egui::Painter) {
    let layer = offscreen.layer_id();
    let list = ctx.graphics_mut(|g| std::mem::take(g.entry(layer)));
    let shapes: Vec<ClippedShape> = list.all_entries().cloned().collect();
    for prim in ctx.tessellate(shapes, ctx.pixels_per_point()) {
        let Primitive::Mesh(mesh) = prim.primitive else { continue };
        let mut mesh = clip_mesh(&mesh, prim.clip_rect);
        if mesh.indices.is_empty() {
            continue;
        }
        for v in &mut mesh.vertices {
            v.pos = turn.apply(v.pos);
        }
        out.add(egui::Shape::mesh(mesh));
    }
}

impl LeonApp {
    /// Cambia el giro de la vista manteniendo quieto el punto del centro del visor.
    /// (El centro de la hoja está a `pan` de ese punto, así que basta con girar `pan`.)
    pub(super) fn set_view_angle(&mut self, angle: f32) {
        let delta = angle - self.view_angle;
        self.pan = Rot2::from_angle(delta) * self.pan;
        self.view_angle = angle;
    }

    /// Arrastre con la herramienta Rotar vista: la hoja sigue al puntero alrededor de `pivot`.
    pub(super) fn rotate_view_input(&mut self, ctx: &egui::Context, resp: &egui::Response, pivot: Pos2) {
        if resp.double_clicked() {
            self.view_drag = None;
            self.set_view_angle(0.0);
            return;
        }
        let down = resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_down());
        let Some(p) = ctx.input(|i| i.pointer.interact_pos()).filter(|_| down) else {
            self.view_drag = None;
            return;
        };
        let v = p - pivot;
        // Muy cerca del centro el ángulo salta con cualquier movimiento.
        if v.length() < 6.0 {
            return;
        }
        let pointer = v.angle();
        let (from_pointer, from_view) = *self.view_drag.get_or_insert((pointer, self.view_angle));
        let snap = ctx.input(|i| i.modifiers.shift);
        let angle = tidy_angle(from_view + pointer - from_pointer, snap);
        if angle != self.view_angle {
            self.set_view_angle(angle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Pos2, b: Pos2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn the_pointer_comes_back_to_the_same_sheet_point_through_the_turned_view() {
        let turn = Turn { angle: 0.7, center: Pos2::new(400.0, 300.0) };
        for p in [Pos2::new(0.0, 0.0), Pos2::new(512.0, 90.0), turn.center] {
            assert!(close(turn.undo(turn.apply(p)), p));
        }
        // Un cuarto de vuelta en pantalla (y hacia abajo) es en el sentido del reloj.
        let quarter = Turn { angle: PI / 2.0, center: Pos2::ZERO };
        assert!(close(quarter.apply(Pos2::new(10.0, 0.0)), Pos2::new(0.0, 10.0)));
    }

    #[test]
    fn the_visible_area_covers_the_whole_viewer_when_turned() {
        let turn = Turn { angle: 0.9, center: Pos2::new(120.0, 80.0) };
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let visible = turn.visible(screen).expand(0.01);
        for p in [screen.left_top(), screen.right_top(), screen.right_bottom(), screen.left_bottom()] {
            assert!(visible.contains(turn.undo(p)));
        }
    }

    #[test]
    fn angles_wrap_snap_and_straighten() {
        assert!((tidy_angle(PI * 1.5, false) + PI * 0.5).abs() < 1e-5);
        assert!((tidy_angle(20f32.to_radians(), true) - 15f32.to_radians()).abs() < 1e-5);
        assert_eq!(tidy_angle(0.2f32.to_radians(), false), 0.0);
        assert_eq!(tidy_angle(TAU, false), 0.0);
    }

    #[test]
    fn mesh_clipping_keeps_inside_triangles_cuts_the_rest_and_interpolates() {
        let v = |x: f32, y: f32, u: f32| Vertex { pos: Pos2::new(x, y), uv: Pos2::new(u, 0.0), color: Color32::WHITE };
        let mesh = Mesh {
            vertices: vec![v(0.0, 0.0, 0.0), v(20.0, 0.0, 1.0), v(0.0, 20.0, 0.0), v(50.0, 50.0, 0.0), v(60.0, 50.0, 0.0), v(50.0, 60.0, 0.0)],
            indices: vec![0, 1, 2, 3, 4, 5],
            ..Default::default()
        };
        let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(10.0, 10.0));
        let out = clip_mesh(&mesh, clip);
        assert!(!out.indices.is_empty() && out.indices.len() % 3 == 0);
        assert!(out.vertices.iter().all(|q| clip.expand(1e-3).contains(q.pos)), "nada fuera del recorte");
        // El corte en x = 10 queda a mitad de la textura; el triángulo lejano desaparece.
        assert!(out.vertices.iter().any(|q| close(q.pos, Pos2::new(10.0, 0.0)) && (q.uv.x - 0.5).abs() < 1e-5));
        assert_eq!(clip_mesh(&mesh, Rect::from_min_max(Pos2::new(-1.0, -1.0), Pos2::new(100.0, 100.0))).indices.len(), 6);
    }
}
