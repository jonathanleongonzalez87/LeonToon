//! Herramienta Cámara (C): orbitar, desplazar y acercar la cámara activa arrastrando (Issue #208). Aquí vive solo la cuenta: dado el
//! valor que tenía la cámara al empezar el gesto y lo que se arrastró, da el valor nuevo. Siempre se parte del valor de partida, así
//! que no se acumulan redondeos y volver al punto de inicio deja la cámara donde estaba.

use crate::model::{CameraKind, LayerKind, Project, XKey, CAM_DIST};
use super::{Gesture, LeonApp};
use crate::space3d::{mat_vec, Rig};

/// Qué hace el arrastre (Mayús desplaza, Ctrl acerca, sin tecla orbita).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Orbit,
    Pan,
    Dolly,
}

impl Mode {
    pub(super) fn of(shift: bool, command: bool) -> Mode {
        if shift {
            Mode::Pan
        } else if command {
            Mode::Dolly
        } else {
            Mode::Orbit
        }
    }
}

/// Grados por píxel al orbitar (los mismos que la vista 3D).
const DEG_PER_PX: f32 = 0.35;
/// Unidades de profundidad por píxel al acercar con el arrastre, y por unidad de rueda.
const DOLLY_PER_PX: f32 = 4.0;
const DOLLY_PER_WHEEL: f32 = 2.0;
/// Cabeceo máximo (grados): más allá la vista se da la vuelta.
pub(super) const MAX_PITCH: f32 = 85.0;
const MAX_DEPTH: f32 = 50_000.0;

/// La capa Cámara activa: la primera visible (la misma que usa `Project::camera_rig`).
pub(super) fn active_camera(p: &Project) -> Option<usize> {
    p.layers.iter().position(|l| l.kind == LayerKind::Camera && l.visible)
}

/// El valor nuevo de la cámara tras arrastrar `d` (píxeles de escena o de pantalla). `base` es su valor al empezar y `depth` su
/// profundidad total (`Layer::depth_at`).
pub(super) fn drag(base: &XKey, depth: f32, kind: CameraKind, mode: Mode, d: [f32; 2]) -> XKey {
    let mut t = *base;
    // Sin movimiento no se toca nada (ni el ruido de la cuenta de la esfera).
    if !(d[0].is_finite() && d[1].is_finite()) || d == [0.0, 0.0] {
        return t;
    }
    match mode {
        Mode::Orbit => orbit(&mut t, depth, kind, d),
        Mode::Pan => pan(&mut t, depth, kind, d),
        Mode::Dolly => dolly(&mut t, d[1] * DOLLY_PER_PX),
    }
    t
}

/// Rueda: acerca (hacia arriba) o aleja.
pub(super) fn wheel(base: &XKey, scroll: f32) -> XKey {
    let mut t = *base;
    if scroll.is_finite() {
        dolly(&mut t, scroll * DOLLY_PER_WHEEL);
    }
    t
}

/// Mueve la cámara `dz` hacia adelante (cambia su Z); arrastrar hacia abajo acerca.
fn dolly(t: &mut XKey, dz: f32) {
    t.dz = (t.dz + dz).clamp(-MAX_DEPTH, MAX_DEPTH);
}

/// Como Blender, la escena sigue al puntero: arrastrar a la derecha lleva lo de delante a la derecha (`dyaw`) y hacia abajo lo baja
/// (`dpitch`, la cámara sube).
fn orbit(t: &mut XKey, depth: f32, kind: CameraKind, d: [f32; 2]) {
    let (dyaw, dpitch) = (-d[0] * DEG_PER_PX, d[1] * DEG_PER_PX);
    if kind == CameraKind::TwoNode {
        // La posición gira sobre una esfera alrededor del punto de interés, conservando la distancia.
        let i = t.sp.poi;
        let o = [t.x - i[0], t.y - i[1], depth - i[2]];
        let dist = (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt();
        if !(dist.is_finite() && dist > 1e-3) {
            return;
        }
        // Cámara por defecto: en -Z mirando a +Z (azimut 0); la altura positiva es hacia arriba (-Y).
        let az = o[0].atan2(-o[2]).to_degrees() + dyaw;
        let el = ((-o[1] / dist).clamp(-1.0, 1.0).asin().to_degrees() + dpitch).clamp(-MAX_PITCH, MAX_PITCH);
        let (sa, ca) = az.to_radians().sin_cos();
        let (se, ce) = el.to_radians().sin_cos();
        t.x = i[0] + dist * sa * ce;
        t.y = i[1] - dist * se;
        t.dz += i[2] - dist * ca * ce - depth;
    } else {
        // De un nodo: gira sobre sí misma con Rotación Y (a derecha, lo que ve se corre a la izquierda) y X.
        t.sp.ry += dyaw;
        t.sp.rx = (t.sp.rx - dpitch).clamp(-MAX_PITCH, MAX_PITCH);
    }
}

/// Mueve la cámara a lo ancho y alto de su propia vista para que la escena siga al puntero. Los píxeles se pasan a unidades con la
/// escala de perspectiva del plano z = 0; en la de dos nodos también se corre el punto de interés (si no, giraría en vez de moverse).
fn pan(t: &mut XKey, depth: f32, kind: CameraKind, d: [f32; 2]) {
    let rig = Rig::new(t, depth, kind);
    let vz = rig.view([0.0, 0.0, 0.0])[2].max(40.0);
    let s = CAM_DIST / vz;
    let w = mat_vec(&rig.rot, [-d[0] / s, -d[1] / s, 0.0]);
    t.x += w[0];
    t.y += w[1];
    if kind == CameraKind::TwoNode {
        t.sp.poi[0] += w[0];
        t.sp.poi[1] += w[1];
    }
}

impl LeonApp {
    /// La capa Cámara con la que trabajar, o el aviso de por qué no se puede (sin cámara visible, o bloqueada).
    fn camera_target(&mut self) -> Option<usize> {
        let Some(i) = active_camera(&self.project) else {
            self.say("No hay cámara: agrega una con Mayús+A");
            return None;
        };
        if self.project.layers[i].locked {
            self.say("La capa está bloqueada: desbloquéala con el candado del Xsheet");
            return None;
        }
        Some(i)
    }

    /// Empieza el gesto de la herramienta Cámara en `start` (píxeles de escena): Mayús desplaza, Ctrl acerca, sin tecla orbita.
    pub(super) fn camera_begin(&mut self, start: [f32; 2], shift: bool, command: bool) {
        let Some(li) = self.camera_target() else { return };
        let l = &self.project.layers[li];
        let (base, depth, kind) = (l.transform_at(self.frame), l.depth_at(self.frame), l.cam);
        self.pre = Some(self.project.clone());
        self.changed = false;
        self.gesture = Some(Gesture::Camera { start, li, base, depth, kind, mode: Mode::of(shift, command), tracks: l.tracks.clone() });
    }

    /// Sigue el arrastre hasta `p`. Siempre parte de las pistas del principio, así no se acumulan redondeos y volver al inicio deja
    /// la cámara como estaba.
    pub(super) fn camera_continue(&mut self, p: [f32; 2]) {
        let Some(Gesture::Camera { start, li, base, depth, kind, mode, tracks }) = self.gesture.take() else { return };
        let t = drag(&base, depth, kind, mode, [p[0] - start[0], p[1] - start[1]]);
        if let Some(l) = self.project.layers.get_mut(li) {
            l.tracks = tracks.clone();
            if t != base {
                l.tracks.set_changed(self.frame, &t, &base);
            }
            self.changed = l.tracks != tracks;
        }
        self.gesture = Some(Gesture::Camera { start, li, base, depth, kind, mode, tracks });
    }

    /// La rueda con la herramienta Cámara acerca o aleja (un paso de deshacer por movimiento de la rueda).
    pub(super) fn camera_wheel(&mut self, scroll: f32) {
        let Some(li) = self.camera_target() else { return };
        let base = self.project.layers[li].transform_at(self.frame);
        let t = wheel(&base, scroll);
        if t != base {
            self.checkpoint();
            self.project.layers[li].tracks.set_changed(self.frame, &t, &base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Space3};

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn cam(kind: CameraKind) -> (XKey, f32) {
        let _ = kind;
        (XKey { sp: Space3 { poi: [0.0, 0.0, 0.0], ..Default::default() }, ..XKey::default() }, -CAM_DIST)
    }

    /// Dónde cae en pantalla (centrada) un punto del mundo visto por la cámara.
    fn screen(t: &XKey, depth: f32, kind: CameraKind, w: [f32; 3]) -> [f32; 2] {
        let v = Rig::new(t, depth, kind).view(w);
        [v[0] * CAM_DIST / v[2], v[1] * CAM_DIST / v[2]]
    }

    /// Profundidad total de una cámara cuyo `Layer::depth` es -CAM_DIST y su desplazamiento `t.dz`.
    fn depth_of(t: &XKey) -> f32 {
        -CAM_DIST + t.dz
    }

    #[test]
    fn dos_nodos_orbitar_conserva_la_distancia_al_interes() {
        let (mut b, depth) = cam(CameraKind::TwoNode);
        b.sp.poi = [30.0, -20.0, 100.0];
        b.x = 120.0;
        let d0 = {
            let o = [b.x - b.sp.poi[0], b.y - b.sp.poi[1], depth - b.sp.poi[2]];
            (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt()
        };
        for d in [[40.0, 0.0], [0.0, 55.0], [-300.0, 90.0], [1000.0, -1000.0]] {
            let t = drag(&b, depth, CameraKind::TwoNode, Mode::Orbit, d);
            let o = [t.x - b.sp.poi[0], t.y - b.sp.poi[1], depth_of(&t) - b.sp.poi[2]];
            let dist = (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt();
            assert!(near(dist, d0, d0 * 1e-4), "{d:?}: {dist} vs {d0}");
            assert_eq!(t.sp.poi, b.sp.poi, "el interés no se mueve al orbitar");
        }
    }

    #[test]
    fn orbitar_sigue_al_puntero_como_blender() {
        // Un punto delante del interés (más cerca de la cámara): sigue al puntero en las dos clases de cámara.
        let w = [0.0, 0.0, -300.0];
        for kind in [CameraKind::TwoNode, CameraKind::OneNode] {
            let (b, depth) = cam(kind);
            let q0 = screen(&b, depth, kind, w);
            let r = drag(&b, depth, kind, Mode::Orbit, [40.0, 0.0]);
            let q = screen(&r, depth_of(&r), kind, w);
            assert!(q[0] > q0[0] + 1.0, "{kind:?}: a la derecha {q0:?} -> {q:?}");
            let a = drag(&b, depth, kind, Mode::Orbit, [0.0, 40.0]);
            let q = screen(&a, depth_of(&a), kind, w);
            assert!(q[1] > q0[1] + 1.0, "{kind:?}: hacia abajo {q0:?} -> {q:?}");
        }
    }

    #[test]
    fn un_nodo_el_punto_de_mira_sigue_al_puntero() {
        let (b, depth) = cam(CameraKind::OneNode);
        let w = [200.0, 100.0, 0.0];
        let p0 = screen(&b, depth, CameraKind::OneNode, w);
        let r = drag(&b, depth, CameraKind::OneNode, Mode::Orbit, [30.0, 0.0]);
        assert!(screen(&r, depth, CameraKind::OneNode, w)[0] > p0[0] + 1.0, "a la derecha se va a la derecha");
        assert!(near(screen(&r, depth, CameraKind::OneNode, w)[1], p0[1], 20.0));
        let a = drag(&b, depth, CameraKind::OneNode, Mode::Orbit, [0.0, 30.0]);
        assert!(screen(&a, depth, CameraKind::OneNode, w)[1] > p0[1] + 1.0, "hacia abajo baja");
        // No cambia su posición.
        assert_eq!((r.x, r.y, r.dz), (b.x, b.y, b.dz));
    }

    #[test]
    fn el_cabeceo_se_limita_a_85_grados() {
        let (b, depth) = cam(CameraKind::TwoNode);
        let t = drag(&b, depth, CameraKind::TwoNode, Mode::Orbit, [0.0, 100_000.0]);
        let o = [t.x, t.y, depth_of(&t)];
        let el = (-o[1] / (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt()).asin().to_degrees();
        assert!(near(el, MAX_PITCH, 0.01), "{el}");
        let t = drag(&b, depth, CameraKind::TwoNode, Mode::Orbit, [0.0, -100_000.0]);
        assert!(t.y > 0.0, "por debajo del interés");
        let (b1, d1) = cam(CameraKind::OneNode);
        assert!(near(drag(&b1, d1, CameraKind::OneNode, Mode::Orbit, [0.0, 100_000.0]).sp.rx.abs(), MAX_PITCH, 1e-3));
        assert!(near(drag(&b1, d1, CameraKind::OneNode, Mode::Orbit, [0.0, -100_000.0]).sp.rx.abs(), MAX_PITCH, 1e-3));
    }

    #[test]
    fn desplazar_mueve_x_e_y_y_la_escena_sigue_al_puntero() {
        for kind in [CameraKind::OneNode, CameraKind::TwoNode] {
            let (b, depth) = cam(kind);
            let t = drag(&b, depth, kind, Mode::Pan, [50.0, -20.0]);
            assert!(near(t.x, -50.0, 1e-3) && near(t.y, 20.0, 1e-3), "{kind:?}: {} {}", t.x, t.y);
            assert_eq!(t.dz, b.dz, "no toca la Z");
            // A 2400 de distancia y sin giro, el plano z = 0 se corre exactamente lo arrastrado.
            let p0 = screen(&b, depth, kind, [0.0, 0.0, 0.0]);
            let p = screen(&t, depth, kind, [0.0, 0.0, 0.0]);
            assert!(near(p[0] - p0[0], 50.0, 1e-2) && near(p[1] - p0[1], -20.0, 1e-2), "{p:?}");
            if kind == CameraKind::TwoNode {
                assert!(near(t.sp.poi[0], -50.0, 1e-3), "el interés viaja con la cámara");
            }
        }
    }

    #[test]
    fn dolly_cambia_z_y_hacia_abajo_acerca() {
        let (b, depth) = cam(CameraKind::OneNode);
        let t = drag(&b, depth, CameraKind::OneNode, Mode::Dolly, [10.0, 25.0]);
        assert!(t.dz > b.dz, "hacia abajo = hacia adelante");
        assert_eq!((t.x, t.y), (b.x, b.y));
        let w = [200.0, 0.0, 0.0];
        assert!(screen(&t, depth_of(&t), CameraKind::OneNode, w)[0] > screen(&b, depth, CameraKind::OneNode, w)[0], "se ve más grande");
        assert!(drag(&b, depth, CameraKind::OneNode, Mode::Dolly, [0.0, -25.0]).dz < b.dz);
        assert!(wheel(&b, 50.0).dz > b.dz, "rueda hacia arriba acerca");
        assert!(wheel(&b, -50.0).dz < b.dz);
        assert!(wheel(&b, f32::NAN) == b);
    }

    #[test]
    fn partir_del_valor_inicial_no_acumula_y_volver_al_inicio_no_cambia_nada() {
        let (b, depth) = cam(CameraKind::TwoNode);
        for m in [Mode::Orbit, Mode::Pan, Mode::Dolly] {
            assert_eq!(drag(&b, depth, CameraKind::TwoNode, m, [0.0, 0.0]), b, "{m:?}");
            assert_eq!(drag(&b, depth, CameraKind::TwoNode, m, [f32::NAN, 1.0]), b);
        }
    }

    #[test]
    fn con_la_camara_animada_escribe_claves_en_el_cuadro_desde_el_valor_evaluado() {
        let mut l = Layer::new("cam");
        l.kind = LayerKind::Camera;
        l.is3d = true;
        l.depth = -CAM_DIST;
        l.cam = CameraKind::TwoNode;
        let b0 = l.transform_at(0);
        for (f, x) in [(0, 20.0), (10, 100.0)] {
            let mut a = b0;
            a.x = x;
            a.y = x / 2.0;
            l.tracks.set_changed(f, &a, &l.transform_at(f));
        }
        let start = l.tracks.clone();
        let base = l.transform_at(5);
        assert!(base.x > 0.0 && base.x < 100.0, "valor evaluado entre claves: {}", base.x);
        let t = drag(&base, l.depth_at(5), l.cam, Mode::Orbit, [60.0, 30.0]);
        l.tracks.set_changed(5, &t, &base);
        assert_eq!((l.transform_at(5).x, l.transform_at(5).y), (t.x, t.y), "la clave del cuadro 5 vale lo orbitado");
        assert!(l.tracks != start);
        // Volver al inicio (el gesto reparte siempre desde las pistas de partida) no deja nada escrito.
        l.tracks = start.clone();
        let back = drag(&base, l.depth_at(5), l.cam, Mode::Orbit, [0.0, 0.0]);
        if back != base {
            l.tracks.set_changed(5, &back, &base);
        }
        assert!(l.tracks == start, "sin cambio no hay clave nueva");
    }

    #[test]
    fn las_teclas_eligen_el_modo() {
        assert_eq!(Mode::of(false, false), Mode::Orbit);
        assert_eq!(Mode::of(true, false), Mode::Pan);
        assert_eq!(Mode::of(false, true), Mode::Dolly);
    }

    #[test]
    fn sin_camara_visible_no_hay_camara_activa() {
        let mut p = Project::blank(400, 200, 24, 10);
        assert_eq!(active_camera(&p), None);
        let mut c = Layer::new("cam");
        c.kind = LayerKind::Camera;
        c.visible = false;
        p.layers.push(c.clone());
        assert_eq!(active_camera(&p), None);
        c.visible = true;
        p.layers.push(c);
        assert_eq!(active_camera(&p), Some(p.layers.len() - 1));
    }
}
