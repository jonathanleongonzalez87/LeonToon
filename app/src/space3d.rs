//! Matemática 3D de las capas (docs/planes/propiedades-3d-camara.md, D5 a D7): rotaciones, orientación, escala por eje y la
//! homografía con la que se dibuja un plano inclinado en perspectiva.
//!
//! Coordenadas centradas: el origen es el centro del encuadre, X a la derecha, Y hacia abajo y Z alejándose de la cámara. La cámara por
//! defecto está en `(0, 0, -CAM_DIST)` mirando hacia +Z. Rotación X o Y positiva: el lado superior o el derecho se aleja de la cámara.

use crate::model::{CameraKind, LayerKind, Project, XKey, CAM_DIST};

pub type Mat3 = [[f32; 3]; 3];

/// Cómo se dibuja una capa 3D (ver `Project::layer_warp`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Warp {
    Flat,
    Hidden,
    Matrix(Mat3),
}

/// La profundidad mínima de un punto visible (la misma de `Project::perspective_at`): lo que queda más cerca de la cámara no se dibuja.
pub const MIN_DEPTH: f32 = 40.0;

pub fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    m
}

pub fn mat_vec(m: &Mat3, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

pub fn transpose(m: &Mat3) -> Mat3 {
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| m[j][i]))
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// Pose de la cámara: dónde está (`pos`, en coordenadas centradas) y hacia dónde mira (`rot`: de la cámara al mundo, sus columnas son
/// derecha, abajo y adelante). `roll` es su giro en el plano y `tilted` dice si mira fuera de +Z (si no, basta el camino afín).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rig {
    pub pos: [f32; 3],
    pub rot: Mat3,
    pub roll: f32,
    pub tilted: bool,
    /// El punto al que mira, en las cámaras de dos nodos.
    pub interest: Option<[f32; 3]>,
}

impl Default for Rig {
    /// La cámara por defecto: en `(0, 0, -CAM_DIST)` mirando hacia +Z.
    fn default() -> Rig {
        Rig { pos: [0.0, 0.0, -CAM_DIST], rot: rot_z(0.0), roll: 0.0, tilted: false, interest: None }
    }
}

impl Rig {
    /// La pose de una cámara con transformación `t` (su posición, rotaciones y punto de interés) y profundidad `depth`.
    pub fn new(t: &XKey, depth: f32, kind: CameraKind) -> Rig {
        let pos = [t.x, t.y, depth];
        if kind == CameraKind::TwoNode {
            let i = t.sp.poi;
            let d = [i[0] - pos[0], i[1] - pos[1], i[2] - pos[2]];
            let len = norm(d);
            // Con el punto de interés sobre la cámara no hay dirección: se usa la rotación de un nodo.
            if len.is_finite() && len > 1e-3 {
                let fwd = d.map(|v| v / len);
                // Arriba del mundo es -Y (la Y crece hacia abajo); si mira justo arriba o abajo, la derecha es +X.
                let mut right = cross(fwd, [0.0, -1.0, 0.0]);
                let rl = norm(right);
                right = if rl > 1e-6 { right.map(|v| v / rl) } else { [1.0, 0.0, 0.0] };
                let down = cross(fwd, right);
                let base = [0, 1, 2].map(|r| [right[r], down[r], fwd[r]]);
                let rot = mat_mul(&base, &rot_z(t.r));
                return Rig { pos, rot, roll: t.r, tilted: Rig::off_axis(&rot), interest: Some(i) };
            }
        }
        if !t.has_tilt() {
            // Sin inclinación la orientación Z es un giro más.
            let roll = t.r + t.sp.oz;
            return Rig { pos, rot: rot_z(roll), roll, tilted: false, interest: None };
        }
        // Rotar la cámara a la derecha (Y positiva) corre lo que ve a la izquierda: el signo de Y es el contrario al de una capa.
        let mut k = *t;
        k.sp.ry = -k.sp.ry;
        k.sp.oy = -k.sp.oy;
        let rot = k.rotation();
        Rig { pos, rot, roll: t.r, tilted: Rig::off_axis(&rot), interest: None }
    }

    /// ¿Mira fuera de +Z? (Un giro solo en el plano deja en su sitio la tercera fila y la tercera columna.)
    fn off_axis(m: &Mat3) -> bool {
        m[0][2].abs() > 1e-6 || m[1][2].abs() > 1e-6 || m[2][0].abs() > 1e-6 || m[2][1].abs() > 1e-6
    }

    /// Un punto del mundo (centrado) → coordenadas de la vista: x, y en la pantalla centrada y z la distancia hacia adelante.
    pub fn view(&self, w: [f32; 3]) -> [f32; 3] {
        mat_vec(&transpose(&self.rot), [w[0] - self.pos[0], w[1] - self.pos[1], w[2] - self.pos[2]])
    }
}

pub fn rot_x(deg: f32) -> Mat3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]]
}

pub fn rot_y(deg: f32) -> Mat3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]]
}

/// Giro en el plano de la imagen, con el sentido de `XKey::apply` (positivo = horario en pantalla, con Y hacia abajo).
pub fn rot_z(deg: f32) -> Mat3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// La inversa de una matriz 3×3 (en f64 por la perspectiva), o `None` si es casi singular o trae números no finitos.
pub fn inverse(m: &Mat3) -> Option<[[f64; 3]; 3]> {
    let a = m.map(|r| r.map(|v| v as f64));
    let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    // Relativo al producto de lo largo de sus columnas (cota de Hadamard): un plano visto de canto (columnas casi paralelas) se omite.
    let cols: f64 = (0..3).map(|j| (a[0][j] * a[0][j] + a[1][j] * a[1][j] + a[2][j] * a[2][j]).sqrt()).product();
    if !det.is_finite() || !cols.is_finite() || cols == 0.0 || det.abs() < 1e-6 * cols {
        return None;
    }
    let d = 1.0 / det;
    Some([
        [(a[1][1] * a[2][2] - a[1][2] * a[2][1]) * d, (a[0][2] * a[2][1] - a[0][1] * a[2][2]) * d, (a[0][1] * a[1][2] - a[0][2] * a[1][1]) * d],
        [(a[1][2] * a[2][0] - a[1][0] * a[2][2]) * d, (a[0][0] * a[2][2] - a[0][2] * a[2][0]) * d, (a[0][2] * a[1][0] - a[0][0] * a[1][2]) * d],
        [(a[1][0] * a[2][1] - a[1][1] * a[2][0]) * d, (a[0][1] * a[2][0] - a[0][0] * a[2][1]) * d, (a[0][0] * a[1][1] - a[0][1] * a[1][0]) * d],
    ])
}

/// Aplica una homografía a un punto: devuelve (x, y, profundidad).
pub fn project(h: &Mat3, p: [f32; 2]) -> Option<[f32; 3]> {
    let z = h[2][0] * p[0] + h[2][1] * p[1] + h[2][2];
    if !(z > MIN_DEPTH) {
        return None;
    }
    Some([(h[0][0] * p[0] + h[0][1] * p[1] + h[0][2]) / z, (h[1][0] * p[0] + h[1][1] * p[1] + h[1][2]) / z, z])
}

impl XKey {
    /// ¿Gira alrededor de X o de Y (rotación u orientación)? Lo único que no cabe en una transformación del plano.
    pub fn has_tilt(&self) -> bool {
        let s = &self.sp;
        s.rx != 0.0 || s.ry != 0.0 || s.ox != 0.0 || s.oy != 0.0
    }

    /// ¿Se dibuja con homografía? Con inclinación, con escala distinta por eje o con anclaje Z (cambia la profundidad del plano).
    pub fn needs_homography(&self) -> bool {
        self.has_tilt() || self.sp.ky != 1.0 || self.sp.az != 0.0
    }

    /// Sin inclinación, la orientación Z es un giro más: se pliega en `r` y todo el camino afín de siempre sigue valiendo.
    pub fn folded(&self) -> XKey {
        if self.sp.oz == 0.0 || self.has_tilt() {
            return *self;
        }
        let mut k = *self;
        k.r += k.sp.oz;
        k.sp.oz = 0.0;
        k
    }

    /// `M = Rz(r) · Ry(ry) · Rx(rx) · Rz(oz) · Ry(oy) · Rx(ox)`: la orientación primero y después las rotaciones X, Y y Z.
    pub fn rotation(&self) -> Mat3 {
        let s = &self.sp;
        let inner = mat_mul(&rot_z(s.oz), &mat_mul(&rot_y(s.oy), &rot_x(s.ox)));
        let outer = mat_mul(&rot_z(self.r), &mat_mul(&rot_y(s.ry), &rot_x(s.rx)));
        mat_mul(&outer, &inner)
    }

    /// `M·S`: la rotación por la escala (`S = diag(s, s·ky, s·kz)`), que se aplica primero.
    fn linear(&self) -> Mat3 {
        let m = self.rotation();
        let k = [self.s, self.s * self.sp.ky, self.s * self.sp.kz];
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| m[i][j] * k[j]))
    }

    /// Como `apply`, pero con la inclinación: punto del dibujo → (x, y de la escena, desplazamiento en Z respecto a la profundidad de la capa).
    pub fn apply3(&self, w: f32, h: f32, p: [f32; 2]) -> [f32; 3] {
        let (cx, cy) = (w / 2.0 + self.ax, h / 2.0 + self.ay);
        let v = mat_vec(&self.linear(), [p[0] - cx, p[1] - cy, -self.sp.az]);
        [v[0] + cx + self.x, v[1] + cy + self.y, v[2]]
    }
}

impl Project {
    /// La pose de la primera cámara visible en el cuadro `f`; sin ella, la de por defecto.
    pub fn camera_rig(&self, f: u32) -> Rig {
        match self.layers.iter().find(|c| c.kind == LayerKind::Camera && c.visible) {
            Some(c) => Rig::new(&c.transform_at(f), c.depth_at(f), c.cam),
            None => Rig::default(),
        }
    }

    /// Cómo se dibuja la capa `li` en el cuadro `f`: por el camino afín de siempre (`Flat`: 2D, cámara, colección, precomposición, audio, o
    /// sin inclinación ni escala por eje ni anclaje Z), alabeada con una homografía de punto del dibujo en la escena a punto de pantalla
    /// en la escena (la tercera fila es la profundidad en la vista), o `Hidden` si hace falta homografía pero el plano está de canto o
    /// los números no valen (no se dibuja).
    pub fn layer_warp(&self, li: usize, f: u32) -> Warp {
        let Some(l) = self.layers.get(li) else { return Warp::Flat };
        if !l.is3d || matches!(l.kind, LayerKind::Camera | LayerKind::Precomp | LayerKind::Collection | LayerKind::Audio | LayerKind::Light | LayerKind::Null) {
            return Warp::Flat;
        }
        let t = self.effective_flat_at(li, f);
        if !t.needs_homography() && !self.camera_rig(f).tilted {
            return Warp::Flat;
        }
        self.homography_of(li, f, &t).map_or(Warp::Hidden, Warp::Matrix)
    }

    /// La homografía de la capa, si se dibuja alabeada.
    pub fn layer_homography(&self, li: usize, f: u32) -> Option<Mat3> {
        match self.layer_warp(li, f) {
            Warp::Matrix(m) => Some(m),
            _ => None,
        }
    }

    /// La homografía del plano de la capa con la transformación `t`, necesite o no inclinación (si es finita y no degenerada).
    pub fn homography_of(&self, li: usize, f: u32, t: &XKey) -> Option<Mat3> {
        let (w, h) = (self.width as f32, self.height as f32);
        let a = self.layers.get(li)?.z_at(f);
        let rig = self.camera_rig(f);
        // Mundo (centrado): W(u, v) = (ax + x, ay + y, z) + M·S·(u - cx, v - cy, -az). Es afín en (u, v, 1): tres columnas.
        let m = t.linear();
        let off = mat_vec(&m, [-(w / 2.0 + t.ax), -(h / 2.0 + t.ay), -t.sp.az]);
        let w0 = [t.ax + t.x + off[0] - rig.pos[0], t.ay + t.y + off[1] - rig.pos[1], a + off[2] - rig.pos[2]];
        // Vista: v = Rcᵀ · (W - C), con Rc la orientación de la cámara.
        let rc = transpose(&rig.rot);
        let (c0, c1, c2) = (mat_vec(&rc, [m[0][0], m[1][0], m[2][0]]), mat_vec(&rc, [m[0][1], m[1][1], m[2][1]]), mat_vec(&rc, w0));
        let b = [0, 1, 2].map(|i| [c0[i], c1[i], c2[i]]);
        // Pantalla = (w/2, h/2) + (v.x, v.y) · CAM_DIST / v.z.
        let row = |i: usize, half: f32| [0, 1, 2].map(|j| CAM_DIST * b[i][j] + half * b[2][j]);
        let hm = [row(0, w / 2.0), row(1, h / 2.0), b[2]];
        if hm.iter().flatten().any(|v| !v.is_finite()) || inverse(&hm).is_none() {
            return None;
        }
        Some(hm)
    }

    /// ¿Alguna capa visible en el cuadro `f` se dibuja con homografía? Entonces el visor 2D compone la escena con el mismo motor que la
    /// exportación (el visor solo sabe dibujar con transformaciones afines).
    pub fn has_tilt_at(&self, f: u32) -> bool {
        let any_solo = self.layers.iter().any(|l| l.solo);
        (0..self.layers.len()).any(|i| self.shows(i, f, any_solo) && self.layer_warp(i, f) != Warp::Flat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Layer, Project};
    use crate::tracks::Prop;
    use crate::model::Interp;

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    /// Un proyecto de 400×200 con una capa 3D en el plano de la cámara (z = 0) y sin cámara.
    fn scene() -> Project {
        let mut p = Project::blank(400, 200, 24, 10);
        p.layers.clear();
        let mut l = Layer::new("a");
        l.is3d = true;
        l.depth = 0.0;
        p.layers.push(l);
        p
    }

    fn corners(w: f32, h: f32) -> [[f32; 2]; 4] {
        [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    #[test]
    fn las_rotaciones_giran_en_el_sentido_documentado() {
        // Rz como XKey::apply: el eje X pasa a apuntar hacia abajo.
        let v = mat_vec(&rot_z(90.0), [1.0, 0.0, 0.0]);
        assert!(near(v[0], 0.0, 1e-6) && near(v[1], 1.0, 1e-6));
        // Ry positivo: el lado derecho (x > 0) se aleja (z crece). Rx positivo: el lado superior (y < 0) se aleja.
        assert!(mat_vec(&rot_y(30.0), [1.0, 0.0, 0.0])[2] > 0.4);
        assert!(mat_vec(&rot_x(30.0), [0.0, -1.0, 0.0])[2] > 0.4);
    }

    #[test]
    fn apply3_sin_inclinacion_es_apply_y_no_mueve_la_profundidad() {
        let k = XKey { x: 30.0, y: -12.0, r: 25.0, s: 1.7, ax: 20.0, ay: -8.0, ..XKey::default() };
        for p in corners(400.0, 200.0) {
            let a = k.apply(400.0, 200.0, p);
            let b = k.apply3(400.0, 200.0, p);
            assert!(near(a[0], b[0], 1e-3) && near(a[1], b[1], 1e-3) && near(b[2], 0.0, 1e-4), "{p:?}");
        }
        // Con la orientación Z plegada en el giro sale lo mismo que con la orientación sin plegar.
        let mut o = k;
        o.sp.oz = 15.0;
        let (p1, p2) = (o.apply3(400.0, 200.0, [10.0, 20.0]), o.folded().apply(400.0, 200.0, [10.0, 20.0]));
        assert!(near(p1[0], p2[0], 1e-3) && near(p1[1], p2[1], 1e-3));
    }

    #[test]
    fn la_homografia_sin_inclinar_lleva_los_vertices_donde_los_lleva_effective_at() {
        let mut p = scene();
        // Más cerca de la cámara (perspectiva ≠ 1), movida, girada, escalada y con anclaje, sin inclinación.
        p.layers[0].depth = -600.0;
        p.layers[0].tracks.set_all(0, &XKey { x: 40.0, y: -15.0, r: 20.0, s: 1.3, ax: 25.0, ay: 10.0, ..XKey::default() });
        let mut cam = Layer::new("cam");
        cam.kind = LayerKind::Camera;
        cam.depth = -CAM_DIST;
        cam.tracks.set_all(0, &XKey { x: 50.0, y: 20.0, r: 10.0, ..XKey::default() });
        p.layers.push(cam);
        let t = p.effective_flat_at(0, 0);
        let hm = p.homography_of(0, 0, &t).expect("homografía");
        let e = p.effective_at(0, 0);
        for c in corners(400.0, 200.0) {
            let want = e.apply(400.0, 200.0, c);
            let got = project(&hm, c).expect("delante de la cámara");
            assert!(near(got[0], want[0], 0.01) && near(got[1], want[1], 0.01), "{c:?}: {got:?} vs {want:?}");
        }
        // Sin inclinación ni escala por eje ni anclaje Z no hace falta homografía: camino afín.
        assert!(p.layer_homography(0, 0).is_none() && !p.has_tilt_at(0));
    }

    #[test]
    fn con_ry_el_borde_que_se_aleja_es_mas_corto_y_rx_180_voltea_la_capa() {
        let mut p = scene();
        let mut k = XKey::default();
        k.sp.ry = 60.0;
        p.layers[0].tracks.set_all(0, &k);
        let hm = p.layer_homography(0, 0).expect("inclinada");
        assert!(p.has_tilt_at(0));
        let [tl, tr, br, bl] = corners(400.0, 200.0).map(|c| project(&hm, c).unwrap());
        // Ry positivo aleja el lado derecho: ese borde se ve más corto que el izquierdo.
        assert!((br[1] - tr[1]) < (bl[1] - tl[1]) * 0.9, "izquierdo {} derecho {}", bl[1] - tl[1], br[1] - tr[1]);
        // Rx = 180°: la capa se voltea verticalmente (el borde de arriba queda abajo).
        let mut v = XKey::default();
        v.sp.rx = 180.0;
        p.layers[0].tracks = Default::default();
        p.layers[0].tracks.set_all(0, &v);
        let hm = p.layer_homography(0, 0).expect("volteada");
        let (top, bottom) = (project(&hm, [200.0, 0.0]).unwrap(), project(&hm, [200.0, 200.0]).unwrap());
        assert!(top[1] > bottom[1] + 150.0, "espejo vertical: {top:?} {bottom:?}");
    }

    #[test]
    fn una_capa_2d_una_coleccion_y_la_camara_no_reciben_homografia() {
        let mut p = scene();
        let mut k = XKey::default();
        k.sp.ry = 40.0;
        p.layers[0].tracks.set_all(0, &k);
        assert!(p.layer_homography(0, 0).is_some());
        p.layers[0].is3d = false;
        assert!(p.layer_homography(0, 0).is_none(), "2D");
        p.layers[0].is3d = true;
        p.layers[0].kind = LayerKind::Collection;
        assert!(p.layer_homography(0, 0).is_none(), "colección");
        p.layers[0].kind = LayerKind::Camera;
        assert!(p.layer_homography(0, 0).is_none(), "cámara");
    }

    #[test]
    fn de_canto_o_con_numeros_rotos_no_hay_homografia_ni_panico() {
        let mut p = scene();
        let mut k = XKey::default();
        k.sp.ry = 90.0;
        p.layers[0].tracks.set_all(0, &k);
        assert!(p.layer_homography(0, 0).is_none() && p.layer_warp(0, 0) == Warp::Hidden, "de canto se omite");
        let l = &mut p.layers[0];
        l.tracks = Default::default();
        l.tracks.set(Prop::RotX, 0, [f32::NAN, 0.0], Interp::Linear);
        assert_eq!(p.layer_warp(0, 0), Warp::Hidden, "NaN");
    }

    #[test]
    fn el_anclaje_z_y_la_escala_y_piden_homografia() {
        let mut p = scene();
        let mut k = XKey::default();
        k.sp.ky = 2.0;
        p.layers[0].tracks.set_all(0, &k);
        let hm = p.layer_homography(0, 0).expect("escala Y distinta");
        // El alto se duplica y el ancho no: de arriba a abajo del encuadre hay el doble de distancia.
        let (a, b) = (project(&hm, [200.0, 0.0]).unwrap(), project(&hm, [200.0, 200.0]).unwrap());
        let (c, d) = (project(&hm, [0.0, 100.0]).unwrap(), project(&hm, [400.0, 100.0]).unwrap());
        assert!(near(b[1] - a[1], 400.0, 0.01) && near(d[0] - c[0], 400.0, 0.01));
        // Anclaje Z: la capa se aleja o se acerca de la cámara aunque no esté inclinada.
        let mut z = XKey::default();
        z.sp.az = 400.0;
        p.layers[0].tracks = Default::default();
        p.layers[0].tracks.set_all(0, &z);
        let hm = p.layer_homography(0, 0).expect("anclaje Z");
        let w = project(&hm, [0.0, 100.0]).unwrap()[0];
        let w2 = project(&hm, [400.0, 100.0]).unwrap()[0];
        assert!((w2 - w).abs() > 400.0 * 1.1, "más cerca de la cámara se ve más grande");
    }

    /// Agrega una cámara en su sitio por defecto (z = -CAM_DIST) del tipo dado.
    fn add_camera(p: &mut Project, kind: CameraKind) -> usize {
        let mut cam = Layer::new("cam");
        cam.kind = LayerKind::Camera;
        cam.is3d = true;
        cam.depth = -CAM_DIST;
        cam.cam = kind;
        p.layers.push(cam);
        p.layers.len() - 1
    }

    fn screen_corners(p: &Project, f: u32) -> Vec<[f32; 2]> {
        let t = p.effective_flat_at(0, f);
        let hm = p.homography_of(0, f, &t).expect("homografía");
        corners(400.0, 200.0).iter().map(|c| { let q = project(&hm, *c).expect("delante"); [q[0], q[1]] }).collect()
    }

    #[test]
    fn dos_nodos_con_interes_en_el_origen_ve_lo_mismo_que_un_nodo_sin_rotacion() {
        let mut p = scene();
        p.layers[0].depth = -300.0;
        let ci = add_camera(&mut p, CameraKind::OneNode);
        let uno = screen_corners(&p, 0);
        p.layers[ci].cam = CameraKind::TwoNode;
        let dos = screen_corners(&p, 0);
        for (a, b) in uno.iter().zip(&dos) {
            assert!(near(a[0], b[0], 1e-3) && near(a[1], b[1], 1e-3), "{a:?} vs {b:?}");
        }
        // Y sigue por el camino afín: ni una ni otra piden homografía.
        assert!(!p.camera_rig(0).tilted && p.layer_warp(0, 0) == Warp::Flat);
    }

    #[test]
    fn un_nodo_con_roty_corre_lo_que_ve_a_la_izquierda_y_las_2d_no_se_mueven() {
        let mut p = scene();
        let ci = add_camera(&mut p, CameraKind::OneNode);
        p.layers.push({
            let mut l = Layer::new("fija");
            l.kind = LayerKind::Solid;
            l
        });
        let antes = screen_corners(&p, 0);
        assert!(p.layer_homography(0, 0).is_none(), "sin rotación de cámara, camino afín");
        p.layers[ci].tracks.set(Prop::RotY, 0, [30.0, 0.0], Interp::Linear);
        assert!(p.camera_rig(0).tilted);
        let despues = screen_corners(&p, 0);
        let (cx0, cx1) = (antes.iter().map(|c| c[0]).sum::<f32>() / 4.0, despues.iter().map(|c| c[0]).sum::<f32>() / 4.0);
        assert!(cx1 < cx0 - 100.0, "se corre a la izquierda: {cx0} -> {cx1}");
        // La perspectiva ya no es simétrica: el borde izquierdo y el derecho miden distinto.
        let (hl, hr) = (despues[3][1] - despues[0][1], despues[2][1] - despues[1][1]);
        assert!((hl - hr).abs() > 1.0, "{hl} vs {hr}");
        assert!(p.layer_homography(0, 0).is_some());
        // La 2D (la segunda) sigue fija a la cámara.
        assert_eq!(p.layer_warp(2, 0), Warp::Flat);
        assert_eq!(p.effective_at(2, 0), p.effective_flat_at(2, 0));
    }

    #[test]
    fn dos_nodos_mover_el_interes_gira_la_vista_de_forma_continua_y_sin_saltos() {
        let mut p = scene();
        let ci = add_camera(&mut p, CameraKind::TwoNode);
        p.layers[ci].tracks.set(Prop::Interest, 0, [0.0, 0.0], Interp::Linear);
        p.layers[ci].tracks.set(Prop::Interest, 24, [400.0, 0.0], Interp::Linear);
        let xs: Vec<f32> = (0..=24).map(|f| screen_corners(&p, f).iter().map(|c| c[0]).sum::<f32>() / 4.0).collect();
        // Mirar a la derecha corre la imagen a la izquierda, siempre en el mismo sentido y sin saltos grandes.
        assert!(xs.windows(2).all(|w| w[1] < w[0]), "monótono: {xs:?}");
        assert!(xs.windows(2).all(|w| (w[1] - w[0]).abs() < 40.0), "sin saltos: {xs:?}");
        assert!(xs[0] - xs[24] > 100.0);
    }

    #[test]
    fn interes_igual_a_la_camara_no_da_nan_y_cae_a_un_nodo() {
        let t = XKey { x: 10.0, y: 20.0, sp: crate::model::Space3 { poi: [10.0, 20.0, -CAM_DIST], ..Default::default() }, ..XKey::default() };
        let rig = Rig::new(&t, -CAM_DIST, CameraKind::TwoNode);
        assert!(rig.rot.iter().flatten().all(|v| v.is_finite()) && rig.interest.is_none() && !rig.tilted);
        // Mirando justo arriba (paralelo a «arriba del mundo») la base sigue siendo válida.
        let up = XKey { sp: crate::model::Space3 { poi: [0.0, -500.0, -CAM_DIST], ..Default::default() }, ..XKey::default() };
        let r = Rig::new(&up, -CAM_DIST, CameraKind::TwoNode);
        assert!(r.rot.iter().flatten().all(|v| v.is_finite()));
        let n = norm([r.rot[0][2], r.rot[1][2], r.rot[2][2]]);
        assert!(near(n, 1.0, 1e-4));
    }

    #[test]
    fn cambiar_el_tipo_conserva_posicion_y_claves_y_no_salta_la_imagen() {
        let mut p = scene();
        p.layers[0].depth = -300.0;
        let ci = add_camera(&mut p, CameraKind::OneNode);
        p.layers[ci].tracks.set(Prop::Position, 0, [0.0, 0.0], Interp::Linear);
        p.layers[ci].tracks.set(Prop::Position, 12, [0.0, 0.0], Interp::Linear);
        p.layers[ci].tracks.set(Prop::RotY, 5, [10.0, 0.0], Interp::Linear);
        let tracks = p.layers[ci].tracks.clone();
        let antes = screen_corners(&p, 0);
        p.layers[ci].cam = CameraKind::TwoNode;
        p.layers[ci].cam = CameraKind::OneNode;
        assert_eq!(p.layers[ci].tracks, tracks, "las claves, incluidas las de las filas ocultas, se conservan");
        assert_eq!(screen_corners(&p, 0), antes);
        // Con la cámara en su sitio y el punto de interés por defecto no hay salto al cambiar de tipo.
        let mut q = scene();
        q.layers[0].depth = -300.0;
        let qi = add_camera(&mut q, CameraKind::OneNode);
        let a = screen_corners(&q, 0);
        q.layers[qi].cam = CameraKind::TwoNode;
        for (x, y) in a.iter().zip(screen_corners(&q, 0)) {
            assert!(near(x[0], y[0], 1e-3) && near(x[1], y[1], 1e-3));
        }
    }

    #[test]
    fn el_tipo_de_camara_viaja_en_el_archivo_y_los_viejos_abren_de_un_nodo() {
        let mut p = scene();
        let ci = add_camera(&mut p, CameraKind::OneNode);
        let json = serde_json::to_string(&p.layers[ci]).unwrap();
        assert!(!json.contains("\"cam\":"), "un nodo no escribe el campo (archivo idéntico al de antes)");
        let viejo: Layer = serde_json::from_str(&json).unwrap();
        assert_eq!(viejo.cam, CameraKind::OneNode);
        // Una capa que no es cámara tampoco lo escribe.
        assert!(!serde_json::to_string(&p.layers[0]).unwrap().contains("\"cam\":"));
        p.layers[ci].cam = CameraKind::TwoNode;
        let json = serde_json::to_string(&p.layers[ci]).unwrap();
        assert!(json.contains("\"cam\":"));
        assert_eq!(serde_json::from_str::<Layer>(&json).unwrap().cam, CameraKind::TwoNode);
    }

    #[test]
    fn la_homografia_con_giro_de_camara_se_calcula_solo_cuando_hace_falta() {
        let mut p = scene();
        let ci = add_camera(&mut p, CameraKind::OneNode);
        assert!(p.layer_homography(0, 0).is_none());
        p.layers[ci].tracks.set(Prop::Orient, 0, [0.0, 15.0], Interp::Linear);
        assert!(p.layer_homography(0, 0).is_some());
        p.layers[ci].cam = CameraKind::TwoNode; // Orientación no cuenta en dos nodos
        assert!(p.layer_homography(0, 0).is_none());
        p.layers[ci].tracks.set(Prop::Interest, 0, [300.0, 0.0], Interp::Linear);
        assert!(p.layer_homography(0, 0).is_some());
    }
}
