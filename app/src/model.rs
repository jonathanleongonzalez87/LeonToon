//! Datos del proyecto: escena, capas, fotogramas clave y trazos vectoriales.

use crate::tracks::{Prop, Tracks};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

pub type Rgba = [u8; 4];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum ShapeKind {
    Free,
    Line,
    Rect,
    Ellipse,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Stroke {
    pub kind: ShapeKind,
    pub points: Vec<[f32; 2]>,
    pub color: Rgba,
    pub width: f32,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub fill: Option<Rgba>,
    /// Presión del lápiz en cada punto, de 0 a 1 (vacía si no se capturó). Es parte de la geometría: sirve para
    /// recalcular el grosor si cambia el estilo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pressure: Vec<f32>,
    /// Estilo del trazo vectorial (extremos, uniones, perfil de grosor, respuesta a la presión). None es el trazo
    /// de siempre: grosor constante con extremos y uniones redondos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<crate::vector::VStyle>,
    /// Aspecto con el que se dibujó, guardado la primera vez que se edita el trazo (para restaurarlo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Box<crate::vector::Look>>,
    /// Curva Bézier editable (nodos con tiradores). Si existe, points y pressure se calculan a partir de ella.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Vec<crate::vector::bezier::Node>>,
}

fn dist_seg(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 { ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a[0] + abx * t - p[0], a[1] + aby * t - p[1]);
    (cx * cx + cy * cy).sqrt()
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

pub fn point_in_polygon(p: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
            if p[0] < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Puntos de una figura (línea, rectángulo, elipse) entre dos esquinas.
pub fn shape_points(kind: ShapeKind, a: [f32; 2], b: [f32; 2]) -> (Vec<[f32; 2]>, bool) {
    match kind {
        ShapeKind::Free | ShapeKind::Line => (vec![a, b], false),
        ShapeKind::Rect => (vec![a, [b[0], a[1]], b, [a[0], b[1]]], true),
        ShapeKind::Ellipse => {
            let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let r = [(b[0] - a[0]).abs() * 0.5, (b[1] - a[1]).abs() * 0.5];
            let n = 72;
            let pts = (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32 * std::f32::consts::TAU;
                    [c[0] + r[0] * t.cos(), c[1] + r[1] * t.sin()]
                })
                .collect();
            (pts, true)
        }
    }
}

impl Stroke {
    pub fn shape(kind: ShapeKind, a: [f32; 2], b: [f32; 2], color: Rgba, width: f32, fill: Option<Rgba>) -> Self {
        let (points, closed) = shape_points(kind, a, b);
        let fill = if closed { fill } else { None };
        Stroke { kind, points, color, width, closed, fill, pressure: Vec::new(), style: None, original: None, nodes: None }
    }

    /// Recalcula la polilínea (y la presión) a partir de los nodos, si el trazo es una curva.
    pub fn regen(&mut self) {
        if let Some(nodes) = &self.nodes {
            let (pts, pr) = crate::vector::bezier::flatten(nodes, self.closed);
            self.points = pts;
            self.pressure = pr;
        }
    }

    /// Aplica una transformación a los puntos y también a los nodos y tiradores de la curva.
    fn map_geometry(&mut self, f: impl Fn([f32; 2]) -> [f32; 2]) {
        for p in &mut self.points {
            *p = f(*p);
        }
        if let Some(ns) = self.nodes.as_mut() {
            for n in ns {
                n.map(&f);
            }
        }
    }

    /// Aspecto actual (grosor, color y estilo).
    pub fn look(&self) -> crate::vector::Look {
        crate::vector::Look { width: self.width, color: self.color, style: self.style.clone() }
    }

    /// 	rue si se dibuja con el trazo rápido de siempre (grosor constante, extremos y uniones redondos).
    pub fn is_plain(&self) -> bool {
        crate::vector::is_plain(self.style.as_ref(), &self.pressure)
    }

    /// Polígonos convexos del trazo de grosor variable, en las coordenadas del dibujo (vectorial: no se rasteriza).
    pub fn pieces(&self) -> Vec<Vec<[f32; 2]>> {
        let st = self.style.clone().unwrap_or_default().clamped();
        let w = crate::vector::widths(&self.points, &self.pressure, self.width, &st, self.closed);
        crate::vector::pieces(&self.points, &w, self.closed, st.cap, st.join)
    }

    /// Deja la presión y el estilo en un estado válido (largo igual al de los puntos, valores en rango).
    pub fn fix_attrs(&mut self) {
        if self.pressure.len() != self.points.len() {
            self.pressure.clear();
        }
        for p in &mut self.pressure {
            *p = if p.is_finite() { p.clamp(0.0, 1.0) } else { 1.0 };
        }
        if let Some(s) = self.style.take() {
            self.style = Some(s.clamped());
        }
        // Una curva dañada (nodos que no son números) vuelve a ser una polilínea; si no, se recalcula desde sus nodos.
        if let Some(ns) = self.nodes.take() {
            if ns.len() >= 2 && ns.iter().all(|n| n.is_finite()) {
                self.nodes = Some(ns);
                self.regen();
            }
        }
        if let Some(o) = self.original.as_mut() {
            o.width = if o.width.is_finite() { o.width.clamp(0.1, 500.0) } else { self.width };
            o.style = o.style.take().map(|s| s.clamped());
        }
    }

    /// Simplifica la línea sin perder la presión de los puntos que se quedan.
    pub fn simplify_in_place(&mut self, eps: f32) {
        let keep = if self.pressure.len() == self.points.len() {
            simplify_idx_attr(&self.points, Some((&self.pressure, self.width * 0.5)), eps)
        } else {
            simplify_idx(&self.points, eps)
        };
        if self.pressure.len() == self.points.len() {
            self.pressure = keep.iter().map(|&i| self.pressure[i]).collect();
        }
        self.points = keep.iter().map(|&i| self.points[i]).collect();
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.map_geometry(|p| [p[0] + dx, p[1] + dy]);
    }

    /// Caja que envuelve el trazo (sin grosor): [x0, y0, x1, y1].
    pub fn bounds(&self) -> [f32; 4] {
        self.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }

    /// Escala respecto a un punto fijo (el grosor sigue la escala media).
    pub fn scale_about(&mut self, c: [f32; 2], sx: f32, sy: f32) {
        self.map_geometry(|p| [c[0] + (p[0] - c[0]) * sx, c[1] + (p[1] - c[1]) * sy]);
        let k = (sx.abs() + sy.abs()) * 0.5;
        self.width = (self.width * k).clamp(0.1, 500.0);
        if let Some(o) = self.original.as_mut() {
            o.width = (o.width * k).clamp(0.1, 500.0);
        }
    }

    /// Gira `deg` grados alrededor de `c`.
    pub fn rotate_about(&mut self, c: [f32; 2], deg: f32) {
        let (s, co) = deg.to_radians().sin_cos();
        self.map_geometry(|p| {
            let (x, y) = (p[0] - c[0], p[1] - c[1]);
            [c[0] + x * co - y * s, c[1] + x * s + y * co]
        });
    }

    /// Distancia del punto al contorno del trazo (sin contar el grosor).
    pub fn outline_distance(&self, p: [f32; 2]) -> f32 {
        match self.points.len() {
            0 => f32::MAX,
            1 => dist(p, self.points[0]),
            n => {
                let mut d = f32::MAX;
                for i in 0..n - 1 {
                    d = d.min(dist_seg(p, self.points[i], self.points[i + 1]));
                }
                if self.closed {
                    d = d.min(dist_seg(p, self.points[n - 1], self.points[0]));
                }
                d
            }
        }
    }

    pub fn hits_outline(&self, p: [f32; 2], radius: f32) -> bool {
        self.outline_distance(p) <= radius + self.width * 0.5
    }

    pub fn hits_fill(&self, p: [f32; 2]) -> bool {
        self.fill.is_some() && self.closed && point_in_polygon(p, &self.points)
    }

    /// Borra la parte del trazo que toca el círculo (p, r). Devuelve los trozos que quedan.
    fn erase(&self, p: [f32; 2], r: f32) -> Option<Vec<Stroke>> {
        let touched = self.hits_outline(p, r) || self.hits_fill(p);
        if !touched {
            return None;
        }
        if self.fill.is_some() || self.points.len() <= 1 {
            return Some(Vec::new());
        }
        // Presión de cada punto. Si el trazo tenía perfil de grosor (afilado) o respuesta a la presión, se «hornea» en
        // la presión de los trozos que quedan, para que se vean igual que antes de borrar y no se afilen de nuevo.
        let (src_p, out_style): (Option<Vec<f32>>, Option<crate::vector::VStyle>) = match &self.style {
            Some(st) if !self.is_plain() => {
                let f = crate::vector::widths(&self.points, &self.pressure, 1.0, st, self.closed);
                (Some(f), Some(crate::vector::VStyle { pressure: true, min_width: 0.0, curve: 1.0, profile: crate::vector::Profile::Uniform, ..st.clone() }))
            }
            _ if self.pressure.len() == self.points.len() => (Some(self.pressure.clone()), self.style.clone()),
            _ => (None, self.style.clone()),
        };
        let has_p = src_p.is_some();
        let pr = |i: usize| src_p.as_ref().map_or(1.0, |v| v[i % v.len()]);
        // Densificar la línea para poder cortar en cualquier punto.
        let mut src = self.points.clone();
        let mut idx: Vec<usize> = (0..self.points.len()).collect();
        if self.closed {
            src.push(self.points[0]);
            idx.push(0);
        }
        let step = (r * 0.4).max(0.5);
        let mut dense: Vec<([f32; 2], f32)> = Vec::with_capacity(src.len() * 2);
        for (k, w) in src.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let (pa, pb) = (pr(idx[k]), pr(idx[k + 1]));
            let n = (dist(a, b) / step).ceil().max(1.0) as usize;
            for i in 0..n {
                let t = i as f32 / n as f32;
                dense.push(([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], pa + (pb - pa) * t));
            }
        }
        dense.push((*src.last().unwrap(), pr(*idx.last().unwrap())));
        let limit = r + self.width * 0.5;
        let mut out: Vec<Vec<([f32; 2], f32)>> = Vec::new();
        let mut run: Vec<([f32; 2], f32)> = Vec::new();
        for q in dense {
            if dist(q.0, p) <= limit {
                if run.len() >= 2 {
                    out.push(std::mem::take(&mut run));
                } else {
                    run.clear();
                }
            } else {
                run.push(q);
            }
        }
        if run.len() >= 2 {
            out.push(run);
        }
        Some(
            out.into_iter()
                .map(|run| {
                    let pts: Vec<[f32; 2]> = run.iter().map(|q| q.0).collect();
                    let prs: Vec<f32> = run.iter().map(|q| q.1).collect();
                    let keep = if has_p { simplify_idx_attr(&pts, Some((&prs, self.width * 0.5)), 0.35) } else { simplify_idx(&pts, 0.35) };
                    Stroke {
                        kind: ShapeKind::Free,
                        points: keep.iter().map(|&i| pts[i]).collect(),
                        color: self.color,
                        width: self.width,
                        closed: false,
                        fill: None,
                        pressure: if has_p { keep.iter().map(|&i| prs[i]).collect() } else { Vec::new() },
                        style: out_style.clone(),
                        original: None, nodes: None,
                    }
                })
                .collect(),
        )
    }
}

/// Igual que simplify, pero devuelve los índices de los puntos que se quedan (para llevar datos aparte, como la presión).
pub fn simplify_idx(pts: &[[f32; 2]], eps: f32) -> Vec<usize> {
    simplify_idx_attr(pts, None, eps)
}

/// Ramer–Douglas–Peucker que también cuida un valor por punto (la presión o el grosor): un punto se conserva si se
/// desvía de la línea, o si su valor, multiplicado por scale (el grosor en px), se desvía de lo que daría la
/// interpolación entre los puntos que lo rodean. Así un trazo afilado o con presión no pierde su perfil.
pub fn simplify_idx_attr(pts: &[[f32; 2]], attr: Option<(&[f32], f32)>, eps: f32) -> Vec<usize> {
    if pts.len() < 3 {
        return (0..pts.len()).collect();
    }
    let attr = attr.filter(|(a, _)| a.len() == pts.len());
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        let mut best = (0.0f32, 0usize);
        for i in s + 1..e {
            let mut d = dist_seg(pts[i], pts[s], pts[e]);
            if let Some((a, scale)) = attr {
                // Valor esperado en i si el valor cambiara de forma lineal a lo largo de la línea entre s y e.
                let (ls, le) = (dist(pts[s], pts[i]), dist(pts[i], pts[e]));
                let t = if ls + le > 1e-9 { ls / (ls + le) } else { 0.0 };
                let want = a[s] + (a[e] - a[s]) * t;
                d = d.max((a[i] - want).abs() * scale);
            }
            if d > best.0 {
                best = (d, i);
            }
        }
        if best.0 > eps {
            keep[best.1] = true;
            stack.push((s, best.1));
            stack.push((best.1, e));
        }
    }
    keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect()
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Drawing {
    pub strokes: Vec<Stroke>,
    /// Píxeles de las capas de mapa de bits (las capas vectoriales no lo usan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raster: Option<Arc<crate::raster::Raster>>,
    /// Distinto de 0 cuando el dibujo se reutiliza: sus usos en la capa comparten número y se editan juntos. Se guarda para
    /// volver a unirlos al abrir; los programas anteriores lo ignoran.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub share: u64,
}

/// Un dibujo abierto para editarlo. Al soltarlo, los demás usos del mismo dibujo reciben el cambio.
pub struct DrawingMut<'a> {
    keys: &'a mut BTreeMap<u32, Arc<Drawing>>,
    at: u32,
    twins: Vec<u32>,
}

impl std::ops::Deref for DrawingMut<'_> {
    type Target = Drawing;
    fn deref(&self) -> &Drawing {
        &self.keys[&self.at]
    }
}

impl std::ops::DerefMut for DrawingMut<'_> {
    fn deref_mut(&mut self) -> &mut Drawing {
        Arc::make_mut(self.keys.get_mut(&self.at).expect("la clave existe mientras el dibujo está abierto"))
    }
}

impl Drop for DrawingMut<'_> {
    fn drop(&mut self) {
        if self.twins.is_empty() {
            return;
        }
        let d = self.keys[&self.at].clone();
        for k in &self.twins {
            self.keys.insert(*k, d.clone());
        }
    }
}

/// Una copia independiente: deja de estar unida a otros usos.
fn detached(d: &Drawing) -> Arc<Drawing> {
    Arc::new(Drawing { share: 0, ..d.clone() })
}

impl Drawing {
    /// Sin trazos ni píxeles visibles.
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.raster.as_ref().map_or(true, |r| r.is_blank())
    }

    pub fn erase(&mut self, p: [f32; 2], r: f32) -> bool {
        let mut changed = false;
        let mut out = Vec::with_capacity(self.strokes.len());
        for s in self.strokes.drain(..) {
            match s.erase(p, r) {
                Some(pieces) => {
                    changed = true;
                    out.extend(pieces);
                }
                None => out.push(s),
            }
        }
        self.strokes = out;
        changed
    }

    #[allow(dead_code)]
    pub fn translate(&mut self, dx: f32, dy: f32) {
        for s in &mut self.strokes {
            s.translate(dx, dy);
        }
    }

    /// Color visible en el punto (el trazo de más arriba primero).
    pub fn pick(&self, p: [f32; 2]) -> Option<Rgba> {
        for s in self.strokes.iter().rev() {
            if s.hits_outline(p, 1.0) {
                return Some(s.color);
            }
            if s.hits_fill(p) {
                return s.fill;
            }
        }
        self.raster.as_ref().and_then(|r| r.pick(p))
    }
}

/// Dónde se suelta una capa arrastrada: dentro de una colección, o antes o después de otra capa.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerDrop {
    Into(usize),
    Before(usize),
    After(usize),
}

/// Modo de fusión de una capa con lo que hay debajo (los ocho del prototipo).
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Difference,
    Add,
}

impl Blend {
    pub const ALL: [Blend; 8] = [Blend::Normal, Blend::Multiply, Blend::Screen, Blend::Overlay, Blend::Darken, Blend::Lighten, Blend::Difference, Blend::Add];
    pub fn label(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiplicar",
            Blend::Screen => "Pantalla",
            Blend::Overlay => "Superponer",
            Blend::Darken => "Oscurecer",
            Blend::Lighten => "Aclarar",
            Blend::Difference => "Diferencia",
            Blend::Add => "Añadir",
        }
    }
}

/// Cómo se pasa de una clave de animación a la siguiente.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Interp {
    #[default]
    Linear,
    Ease,
    Step,
}

/// Clave de animación de una capa: posición, giro (grados), escala y opacidad.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub struct XKey {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub s: f32,
    pub o: f32,
    #[serde(default)]
    pub i: Interp,
    /// Punto de anclaje: desplazamiento del centro de giro y escala respecto al centro de la cámara.
    #[serde(default)]
    pub ax: f32,
    #[serde(default)]
    pub ay: f32,
    /// Profundidad animada (eje Z): se suma a la profundidad de la capa 3D. Las capas 2D la ignoran.
    #[serde(default)]
    pub dz: f32,
    /// Lo que solo tienen las capas 3D y la cámara (anclaje Z, escala Y/Z, orientación, rotaciones X/Y, punto de interés).
    #[serde(default, skip_serializing_if = "Space3::is_default")]
    pub sp: Space3,
}

/// Propiedades 3D de una transformación (ver docs/planes/propiedades-3d-camara.md). Las capas 2D las dejan en su valor por defecto.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Space3 {
    /// Anclaje Z.
    pub az: f32,
    /// Escala Y y Z como proporción de la escala X (1 = uniforme).
    pub ky: f32,
    pub kz: f32,
    /// Rotación X e Y (grados).
    pub rx: f32,
    pub ry: f32,
    /// Orientación X, Y y Z (grados).
    pub ox: f32,
    pub oy: f32,
    pub oz: f32,
    /// Punto de interés de la cámara de dos nodos.
    pub poi: [f32; 3],
}

impl Default for Space3 {
    fn default() -> Self {
        Space3 { az: 0.0, ky: 1.0, kz: 1.0, rx: 0.0, ry: 0.0, ox: 0.0, oy: 0.0, oz: 0.0, poi: [0.0; 3] }
    }
}

impl Space3 {
    pub fn is_default(&self) -> bool {
        *self == Space3::default()
    }
}

impl Default for XKey {
    fn default() -> Self {
        XKey { x: 0.0, y: 0.0, r: 0.0, s: 1.0, o: 1.0, i: Interp::Linear, ax: 0.0, ay: 0.0, dz: 0.0, sp: Space3::default() }
    }
}

impl XKey {
    pub fn is_identity(&self) -> bool {
        self.x == 0.0 && self.y == 0.0 && self.r == 0.0 && self.s == 1.0 && self.o == 1.0 && self.ax == 0.0 && self.ay == 0.0 && self.dz == 0.0 && self.sp.is_default()
    }
    /// Punto del dibujo → punto de la escena (giro y escala alrededor del punto de anclaje, que por defecto es el centro de la cámara).
    pub fn apply(&self, w: f32, h: f32, p: [f32; 2]) -> [f32; 2] {
        let (cx, cy) = (w / 2.0 + self.ax, h / 2.0 + self.ay);
        let (x, y) = ((p[0] - cx) * self.s, (p[1] - cy) * self.s);
        let (sn, cs) = self.r.to_radians().sin_cos();
        [x * cs - y * sn + cx + self.x, x * sn + y * cs + cy + self.y]
    }
    /// Dónde cae en la escena el centro del dibujo (el de la cámara).
    pub fn center(&self, w: f32, h: f32) -> [f32; 2] {
        self.apply(w, h, [w / 2.0, h / 2.0])
    }
    /// La transformación de una capa hija dentro de su madre: primero la de la hija y después la de la madre. Es otra
    /// transformación del mismo tipo (con el anclaje en el centro de la cámara), así que todo lo que usa XKey sirve igual.
    pub fn compose(&self, parent: &XKey, w: f32, h: f32) -> XKey {
        // Con inclinación 3D la capa gira alrededor de su anclaje (no solo en el plano): se conserva el anclaje y se mueve la posición.
        if !self.sp.is_default() {
            let c = parent.apply(w, h, [w / 2.0 + self.ax + self.x, h / 2.0 + self.ay + self.y]);
            return XKey { x: c[0] - w / 2.0 - self.ax, y: c[1] - h / 2.0 - self.ay, r: self.r + parent.r, s: self.s * parent.s, o: self.o, i: self.i, ax: self.ax, ay: self.ay, dz: self.dz + parent.dz, sp: self.sp };
        }
        let c = parent.apply(w, h, self.apply(w, h, [w / 2.0, h / 2.0]));
        XKey { x: c[0] - w / 2.0, y: c[1] - h / 2.0, r: self.r + parent.r, s: self.s * parent.s, o: self.o, i: self.i, ax: 0.0, ay: 0.0, dz: self.dz + parent.dz, sp: self.sp }
    }

    /// Punto de la escena → punto del dibujo (lo contrario de `apply`).
    pub fn invert(&self, w: f32, h: f32, p: [f32; 2]) -> [f32; 2] {
        let (cx, cy) = (w / 2.0 + self.ax, h / 2.0 + self.ay);
        let (x, y) = (p[0] - cx - self.x, p[1] - cy - self.y);
        let (sn, cs) = (-self.r).to_radians().sin_cos();
        let s = if self.s.abs() < 1e-4 { 1e-4 } else { self.s };
        [(x * cs - y * sn) / s + cx, (x * sn + y * cs) / s + cy]
    }
}

/// Curva suave (cúbica de entrada y salida).
pub fn ease(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Movimiento de cámara de un plano: acercar (zoom) y desplazar la imagen del principio al final del plano. Se aplica en el
/// animatic y al exportarlo.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub struct CamMove {
    pub s0: f32,
    pub x0: f32,
    pub y0: f32,
    pub s1: f32,
    pub x1: f32,
    pub y1: f32,
    /// Arranque y frenado suaves (si no, velocidad constante).
    pub ease: bool,
}

impl Default for CamMove {
    fn default() -> Self {
        CamMove { s0: 1.0, x0: 0.0, y0: 0.0, s1: 1.2, x1: 0.0, y1: 0.0, ease: true }
    }
}

/// Plano del StoryBoard.
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct Panel {
    pub title: String,
    pub dur: f32,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub dialogue: String,
    #[serde(default)]
    pub camera: String,
    #[serde(default)]
    pub trans: String,
    #[serde(default)]
    pub notes: String,
    /// Aspecto del plano en el cuadro 1 (miniaturas, animatic): se recalcula al salir de la composición del plano.
    #[serde(default)]
    pub drawing: Arc<Drawing>,
    /// Composición del plano (sus capas), en `Project::comps`. Se crea al abrir el plano por primera vez.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comp: Option<u64>,
    /// Escena a la que pertenece el plano (texto libre: «2», «2B»…). Vacía si no se usa.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scene: String,
    /// Número del plano dentro de la escena (texto libre: «30», «30A»). Vacío = el número de orden, 1, 2, 3…
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub num: String,
    /// Movimiento de la cámara durante el plano (pista de cámara del storyboard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cam: Option<CamMove>,
}

impl Panel {
    pub fn new(n: usize) -> Self {
        Panel { title: format!("Plano {n}"), dur: 2.0, ..Default::default() }
    }

    /// El número que se ve del plano en la posición `i`: «escena·plano» o solo el plano; sin número propio, el de orden.
    pub fn label(&self, i: usize) -> String {
        let n = if self.num.trim().is_empty() { (i + 1).to_string() } else { self.num.trim().to_string() };
        if self.scene.trim().is_empty() {
            n
        } else {
            format!("{}·{n}", self.scene.trim())
        }
    }
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn default_plane() -> u8 {
    1
}

/// Distancia de cada plano pictórico (prototipo): BG al fondo, MG en el centro, FG delante.
pub fn plane_z(plane: u8) -> f32 {
    match plane {
        0 => 900.0,
        2 => -380.0,
        _ => 0.0,
    }
}

pub fn plane_name(plane: u8) -> &'static str {
    match plane {
        0 => "BG",
        2 => "FG",
        _ => "MG",
    }
}

/// Distancia de la cámara a la escena y su «zoom» (prototipo: 2400).
pub const CAM_DIST: f32 = 2400.0;

/// Tipo de capa (menú «Agregar capa», Mayús+A, del prototipo v0.3).
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum LayerKind {
    #[default]
    Vector,
    Bitmap,
    Solid,
    Null,
    Text,
    Light,
    Camera,
    /// Secuencia de fotos (Stop Motion): sus fotos viven en una carpeta elegida por la persona.
    StopMotion,
    /// Colección (grupo o carpeta): organiza capas de una misma composición, sin tiempo propio (ver `Layer::group`).
    Collection,
    /// Precomposición: su contenido es otra composición (ver `Layer::precomp`), con sus propias capas y su duración.
    Precomp,
    /// Audio: un archivo de sonido (ver `Layer::audio`). Su barra es el tramo que suena; la opacidad es el volumen y el ojo lo apaga.
    Audio,
    /// Video importado (ver `Layer::video`): sus cuadros salen de la caché local; no se dibuja dentro de él.
    Video,
    /// Time Code: imprime el tiempo exacto sobre la imagen (ver `Layer::tc`).
    TimeCode,
}

/// Propiedades de una capa de Texto (los subtítulos del animatic son capas de Texto generadas desde el «Diálogo» de cada plano).
#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct TextParams {
    pub text: String,
    /// 0 Space Grotesk, 1 Inter.
    pub font: u8,
    pub size: f32,
    /// Anclaje en la escena, de 0 a 8 por filas (7 = abajo en el centro).
    pub anchor: u8,
    pub margin: [f32; 2],
    pub color: Rgba,
    /// Fondo de la caja (el cuarto valor es su opacidad).
    pub bg: Rgba,
    /// Si es un subtítulo generado: la composición del plano del que sale (o un número alto si el plano no tiene composición).
    pub panel: Option<u64>,
    /// Editado a mano: al rehacer el animatic no se vuelve a generar.
    pub edited: bool,
}

impl Default for TextParams {
    fn default() -> Self {
        TextParams { text: String::new(), font: 1, size: 40.0, anchor: 7, margin: [60.0, 56.0], color: [255, 255, 255, 255], bg: [0x26, 0x26, 0x26, 170], panel: None, edited: false }
    }
}

/// Formato del tiempo que imprime una capa Time Code.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum TcFormat {
    /// HH:MM:SS:FF
    #[default]
    Full,
    /// MM:SS:FF (minutos acumulados)
    MinSecFrames,
    /// SS:FF (segundos acumulados)
    SecFrames,
    /// Número de cuadro.
    Frames,
    /// Segundos con decimales.
    Seconds,
}

/// De dónde sale el tiempo: de toda la composición o de dentro de cada plano.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum TcSource {
    #[default]
    Global,
    PerPanel,
}

/// Propiedades de una capa Time Code. Los valores por defecto son los de la marca: Space Grotesk, crema sobre ink translúcido y naranja.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct TimeCodeParams {
    pub format: TcFormat,
    pub source: TcSource,
    /// Las horas empiezan en 1 en vez de 0.
    pub hours_from_one: bool,
    /// Los cuadros se cuentan desde 1 en vez de 0.
    pub frames_from_one: bool,
    /// Cuadros que se suman al tiempo (por ejemplo 01:00:00:00 de emisión).
    pub offset_frames: u32,
    pub show_total: bool,
    pub show_panel: bool,
    /// 0 Space Grotesk, 1 Inter.
    pub font: u8,
    pub size: f32,
    /// Anclaje en la escena, de 0 a 8 por filas (8 = abajo a la derecha).
    pub anchor: u8,
    pub margin: [f32; 2],
    pub text: Rgba,
    pub bg: Rgba,
    pub accent: Rgba,
}

impl Default for TimeCodeParams {
    fn default() -> Self {
        TimeCodeParams {
            format: TcFormat::Full,
            source: TcSource::Global,
            hours_from_one: false,
            frames_from_one: false,
            offset_frames: 0,
            show_total: false,
            show_panel: false,
            font: 0,
            size: 36.0,
            anchor: 8,
            margin: [36.0, 32.0],
            text: [0xf6, 0xef, 0xe2, 255],
            bg: [0x26, 0x26, 0x26, 200],
            accent: [0xfd, 0x67, 0x24, 255],
        }
    }
}

/// Los valores de una capa de audio mientras no están animados (con claves, manda la pista de la propiedad).
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(default)]
pub struct AudioParams {
    /// Ganancia en dB.
    pub gain_db: f32,
    /// Paneo de -1 a 1.
    pub pan: f32,
    /// Ecualizador en dB: agudos, medios y graves.
    pub eq_hi: f32,
    pub eq_mid: f32,
    pub eq_lo: f32,
    /// Cuánta reverberación y cuánto eco se mezclan (0 a 1).
    pub reverb: f32,
    pub echo: f32,
}

impl AudioParams {
    pub fn get(&self, p: Prop) -> f32 {
        match p {
            Prop::Gain => self.gain_db,
            Prop::Pan => self.pan,
            Prop::EqHi => self.eq_hi,
            Prop::EqMid => self.eq_mid,
            Prop::EqLo => self.eq_lo,
            Prop::Reverb => self.reverb,
            Prop::Echo => self.echo,
            _ => 0.0,
        }
    }

    pub fn set(&mut self, p: Prop, v: f32) {
        let (lo, hi) = p.audio_range();
        let v = v.clamp(lo, hi);
        match p {
            Prop::Gain => self.gain_db = v,
            Prop::Pan => self.pan = v,
            Prop::EqHi => self.eq_hi = v,
            Prop::EqMid => self.eq_mid = v,
            Prop::EqLo => self.eq_lo = v,
            Prop::Reverb => self.reverb = v,
            Prop::Echo => self.echo = v,
            _ => {}
        }
    }
}

/// Referencia al archivo de audio de una capa de audio (el sonido nunca se guarda dentro del proyecto).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
pub struct AudioRef {
    /// Ruta completa del archivo cuando se importó.
    pub path: String,
    /// Ruta relativa a la carpeta del proyecto, si el archivo está junto a él.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    pub name: String,
    /// Segundos del principio del archivo que se recortan: la capa empieza a sonar desde ese punto del archivo.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub offset: f32,
    /// Ganancia, paneo, ecualizador y efectos mientras no están animados.
    #[serde(default)]
    pub params: AudioParams,
    /// Si es el sonido de un video: la huella de su caché, de donde sale el WAV (`path` y `rel` apuntan al video original).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_key: Option<String>,
    /// El archivo lo eligió la persona en esta sesión (no se guarda): solo entonces se admite una ruta de red.
    #[serde(skip)]
    pub picked: bool,
    /// En el sonido de un video: cómo se sacó, para rehacer la caché aunque su capa de video ya no esté.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VideoSource>,
}

/// Lo que, con la ruta del video, permite volver a sacar su caché igual que al importarlo.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
pub struct VideoSource {
    pub per_frame: bool,
    pub rate: f32,
    pub base_fps: u32,
}

impl AudioRef {
    /// El video del que sale este sonido, con lo justo para rehacer su caché (sin cuadros contados).
    pub fn video_ref(&self) -> Option<VideoRef> {
        let (key, s) = (self.video_key.clone()?, self.source?);
        Some(VideoRef { path: self.path.clone(), rel: self.rel.clone(), name: self.name.clone(), key, per_frame: s.per_frame, rate: s.rate, base_fps: s.base_fps, audio: true, ..Default::default() })
    }
}

/// El video de una capa de video (ni los cuadros ni el sonido se guardan en el proyecto: salen de la caché).
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(default)]
pub struct VideoRef {
    /// Ruta completa del video cuando se importó.
    pub path: String,
    /// Ruta relativa a la carpeta del proyecto, si el video está junto a él.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    pub name: String,
    /// Huella: el nombre de su carpeta en la caché.
    pub key: String,
    /// Cada cuadro del video es un cuadro del proyecto.
    pub per_frame: bool,
    /// Cuadros en caché por segundo de video.
    pub rate: f32,
    /// Fps del proyecto al importar (para volver a sacar la caché igual).
    pub base_fps: u32,
    /// Cuadros en caché.
    pub frames: u32,
    /// Cuadro en caché que se ve en la entrada de la capa (el recorte del principio).
    pub start: u32,
    /// ¿Traía sonido?
    pub audio: bool,
}

impl VideoRef {
    /// Cuántos cuadros de la caché avanza cada cuadro del proyecto.
    fn step(&self, fps: u32) -> f64 {
        if self.per_frame {
            1.0
        } else {
            self.rate as f64 / fps.max(1) as f64
        }
    }

    /// El cuadro en caché que se ve `d` cuadros del proyecto después de la entrada.
    pub fn frame_after(&self, d: u32, fps: u32) -> u32 {
        let n = self.start as u64 + (d as f64 * self.step(fps) + 1e-6).floor() as u64;
        n.min(self.frames.saturating_sub(1) as u64) as u32
    }

    /// Cuántos cuadros del proyecto quedan de video desde `start`.
    pub fn span(&self, fps: u32) -> u32 {
        let left = self.frames.saturating_sub(self.start) as f64;
        ((left / self.step(fps) - 1e-6).ceil() as u32).max(1)
    }
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

impl AudioRef {
    /// La ruta del archivo en este equipo: la completa si existe, o la relativa a la carpeta del proyecto. El sonido de un video
    /// sale solo de la caché (puede estar estirado: el original no sirve en su lugar).
    pub fn resolve(&self, base: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        if let Some(key) = &self.video_key {
            let wav = crate::media::audio_path(&crate::media::cache_root()?, key);
            return (crate::media::valid_key(key) && wav.is_file()).then_some(wav);
        }
        // Una ruta de red escrita en un proyecto ajeno conectaría con ese equipo solo por mirar si existe.
        let abs = std::path::PathBuf::from(&self.path);
        if (self.picked || crate::media::safe_to_probe(&abs, base)) && abs.is_file() {
            return Some(abs);
        }
        let joined = base.zip(self.rel.as_ref()).map(|(b, r)| b.join(r))?;
        (crate::media::safe_to_probe(&joined, base) && joined.is_file()).then_some(joined)
    }
}

impl LayerKind {
    pub const ALL: [LayerKind; 13] = [
        LayerKind::Vector,
        LayerKind::Bitmap,
        LayerKind::Solid,
        LayerKind::Null,
        LayerKind::Text,
        LayerKind::Light,
        LayerKind::Camera,
        LayerKind::StopMotion,
        LayerKind::Collection,
        LayerKind::Precomp,
        LayerKind::Audio,
        LayerKind::Video,
        LayerKind::TimeCode,
    ];
    pub fn label(self) -> &'static str {
        match self {
            LayerKind::Vector => "Vectorial",
            LayerKind::Bitmap => "Mapa de bits",
            LayerKind::Solid => "Color sólido",
            LayerKind::Null => "Nulo",
            LayerKind::Text => "Texto",
            LayerKind::Light => "Luz",
            LayerKind::Camera => "Cámara",
            LayerKind::StopMotion => "Stop Motion",
            LayerKind::Collection => "Colección",
            LayerKind::Precomp => "Precomposición",
            LayerKind::Audio => "Audio",
            LayerKind::Video => "Video",
            LayerKind::TimeCode => "Time Code",
        }
    }
    /// Letra de la etiqueta en la lista de capas.
    pub fn badge(self) -> &'static str {
        match self {
            LayerKind::Vector => "V",
            LayerKind::Bitmap => "B",
            LayerKind::Solid => "S",
            LayerKind::Null => "N",
            LayerKind::Text => "T",
            LayerKind::Light => "L",
            LayerKind::Camera => "C",
            LayerKind::StopMotion => "M",
            LayerKind::Collection => "G",
            LayerKind::Precomp => "P",
            LayerKind::Audio => "A",
            LayerKind::Video => "Vi",
            LayerKind::TimeCode => "TC",
        }
    }
    /// Color de etiqueta del prototipo.
    pub fn tint(self) -> Rgba {
        match self {
            LayerKind::Vector => [0xfd, 0x67, 0x24, 255],
            LayerKind::Bitmap => [0x8f, 0xb3, 0xcf, 255],
            LayerKind::Solid => [0xc5, 0x8f, 0x5e, 255],
            LayerKind::Null | LayerKind::Camera => [0xb7, 0xa2, 0xe6, 255],
            LayerKind::Text => [0xe9, 0xa0, 0x7a, 255],
            LayerKind::Light => [0xf2, 0xd2, 0x7a, 255],
            LayerKind::StopMotion => [0x7a, 0xc9, 0xa4, 255],
            LayerKind::Collection => [0xa8, 0xcf, 0x8f, 255],
            LayerKind::Precomp => [0xf0, 0xb0, 0x80, 255],
            LayerKind::Audio => [0x6f, 0xc3, 0xd8, 255],
            LayerKind::Video => [0x6f, 0x9a, 0xe8, 255],
            LayerKind::TimeCode => [0xfd, 0x67, 0x24, 255],
        }
    }
    /// Capas de dibujos, con papel cebolla propio.
    pub fn has_onion(self) -> bool {
        matches!(self, LayerKind::Vector | LayerKind::Bitmap)
    }

    /// Se crean y se guardan, pero aún no se dibujan ni actúan en la escena (necesitan 3D o texto).
    pub fn pending(self) -> bool {
        matches!(self, LayerKind::Light | LayerKind::Null)
    }
}

/// Tipo de cámara (solo cuenta en las capas Cámara): de un nodo se orienta con Orientación y Rotaciones X/Y/Z; de dos nodos mira a un
/// punto de interés (y solo conserva la Rotación Z como alabeo).
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum CameraKind {
    #[default]
    OneNode,
    TwoNode,
}

impl CameraKind {
    pub const ALL: [CameraKind; 2] = [CameraKind::OneNode, CameraKind::TwoNode];

    pub fn label(self) -> &'static str {
        match self {
            CameraKind::OneNode => "Un nodo",
            CameraKind::TwoNode => "Dos nodos",
        }
    }

    pub fn is_default(&self) -> bool {
        *self == CameraKind::OneNode
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    #[serde(default)]
    pub kind: LayerKind,
    /// Color de las capas de color sólido.
    #[serde(default)]
    pub solid: Rgba,
    /// Capa 3D (eje de profundidad Y del prototipo): plano 0 BG, 1 MG, 2 FG y distancia en px.
    #[serde(default)]
    pub is3d: bool,
    #[serde(default = "default_plane")]
    pub plane: u8,
    #[serde(default)]
    pub depth: f32,
    /// Tipo de cámara (solo las capas Cámara); los proyectos anteriores abren como de un nodo.
    #[serde(default, skip_serializing_if = "CameraKind::is_default")]
    pub cam: CameraKind,
    /// Fotogramas clave: cada dibujo se mantiene hasta la siguiente clave.
    /// Los dibujos se comparten (Arc) para que deshacer no copie todo el proyecto.
    pub keys: BTreeMap<u32, Arc<Drawing>>,
    /// Pistas de animación: una por propiedad (punto de anclaje, posición, escala, rotación y opacidad).
    #[serde(default, skip_serializing_if = "Tracks::is_empty")]
    pub tracks: Tracks,
    /// Solo para leer proyectos anteriores, que guardaban una sola pista con todo junto. Al abrir se convierte en 	racks.
    #[serde(default, rename = "xform", skip_serializing)]
    legacy_xform: BTreeMap<u32, XKey>,
    /// El archivo de sonido (solo en capas de audio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioRef>,
    /// El video (solo en capas de video).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoRef>,
    /// Capas enlazadas (un video y su sonido): las dos tienen el mismo número.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<u64>,
    /// Propiedades del Time Code (solo en capas Time Code).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tc: Option<TimeCodeParams>,
    /// Propiedades del texto (solo en capas de Texto).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextParams>,
    /// Referencia a la carpeta de la secuencia (solo en capas Stop Motion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopmotion: Option<crate::stopmotion::SmRef>,
    /// Barra de la capa: primer cuadro en que se ve (entrada).
    #[serde(default)]
    pub in_f: u32,
    /// Último cuadro en que se ve (salida); sin valor, hasta el final del proyecto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_f: Option<u32>,
    /// Solo: si alguna capa está en solo, únicamente se ven las que lo están.
    #[serde(default)]
    pub solo: bool,
    /// Tímida: se puede ocultar de las listas con el botón maestro (no afecta al dibujo).
    #[serde(default)]
    pub shy: bool,
    /// Papel cebolla de esta capa (con el general activo). Solo se guarda cuando se desactiva.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub onion: bool,
    /// Etiqueta de color (índice en LABELS; 0 = sin etiqueta).
    #[serde(default)]
    pub label: u8,
    /// Modo de fusión con lo que hay debajo.
    #[serde(default)]
    pub blend: Blend,
    /// Identificador de la capa (0 = aún sin asignar); lo usan los vínculos para no depender del orden de las capas.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uid: u64,
    /// Capa madre (su uid): la hija hereda su posición, giro y escala.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
    /// Colección a la que pertenece (el uid de una capa de tipo Colección). Solo un nivel: una colección no está en otra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u64>,
    /// Colección plegada en las listas (sus capas se siguen dibujando).
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    /// Composición que contiene una capa de tipo Precomposición (su `id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precomp: Option<u64>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// Colores de etiqueta de las capas (el primero es «sin etiqueta»).
pub const LABELS: [Rgba; 8] = [[138, 138, 138, 255], [253, 103, 36, 255], [242, 210, 122, 255], [143, 179, 207, 255], [168, 207, 143, 255], [183, 162, 230, 255], [233, 160, 122, 255], [197, 143, 94, 255]];

impl Layer {
    pub fn new(name: impl Into<String>) -> Self {
        Layer {
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            kind: LayerKind::Vector,
            solid: [246, 239, 226, 255],
            is3d: false,
            plane: 1,
            depth: 0.0,
            cam: CameraKind::OneNode,
            keys: BTreeMap::new(),
            tracks: Tracks::default(),
            legacy_xform: BTreeMap::new(),
            audio: None,
            video: None,
            link: None,
            tc: None,
            text: None,
            stopmotion: None,
            in_f: 0,
            out_f: None,
            solo: false,
            shy: false,
            onion: true,
            label: 0,
            blend: Blend::Normal,
            uid: 0,
            parent: None,
            group: None,
            collapsed: false,
            precomp: None,
        }
    }

    /// Profundidad en el cuadro f: la de la capa más lo que anima su pista de profundidad (sea o no 3D).
    pub fn depth_at(&self, f: u32) -> f32 {
        self.depth + self.tracks.value_at(Prop::Depth, f).0[0]
    }

    /// Profundidad con la que se ve la capa en el cuadro f: 0 para las 2D (fijas al tamaño de la cámara).
    pub fn z_at(&self, f: u32) -> f32 {
        if self.is3d || self.kind == LayerKind::Camera {
            self.depth_at(f)
        } else {
            0.0
        }
    }

    /// Pasa al siguiente espacio: 2D → BG → MG → FG → 2D. Una capa 2D queda fija al tamaño de la cámara; una 3D tiene eje Z.
    pub fn next_space(&mut self) {
        let idx = if self.is3d { 1 + self.plane as usize } else { 0 };
        match (idx + 1) % 4 {
            0 => self.is3d = false,
            n => {
                self.is3d = true;
                self.plane = (n - 1) as u8;
                self.depth = plane_z(self.plane);
            }
        }
    }

    /// Transformación de la capa en el fotograma `f`, interpolada entre claves.
    pub fn transform_at(&self, f: u32) -> XKey {
        self.tracks.eval(f)
    }

    /// ¿La barra de la capa cubre el cuadro `f`?
    pub fn active_at(&self, f: u32) -> bool {
        f >= self.in_f && self.out_f.map_or(true, |o| f <= o)
    }

    /// ¿Se dibuja la capa en el cuadro `f`? Visible, dentro de su barra y, si hay capas en solo, que esté en solo.
    #[allow(dead_code)]
    pub fn shows_at(&self, f: u32, any_solo: bool) -> bool {
        self.visible && self.active_at(f) && (!any_solo || self.solo)
    }

    /// Último cuadro de la barra dentro de un proyecto de `len` cuadros.
    pub fn out_frame(&self, len: u32) -> u32 {
        let last = len.saturating_sub(1);
        self.out_f.map_or(last, |o| o.min(last))
    }

    /// Primer cuadro que usa la capa (dibujos, claves, entrada o secuencia).
    fn first_used_frame(&self) -> u32 {
        let mut m = self.in_f;
        if let Some(k) = self.keys.keys().next() {
            m = m.min(*k);
        }
        if let Some(k) = self.tracks.first_frame() {
            m = m.min(k);
        }
        if let Some(r) = &self.stopmotion {
            m = m.min(r.start);
        }
        m
    }

    /// Mueve toda la capa en el tiempo `d` cuadros (la barra con sus dibujos y claves). No pasa del cuadro 0. Devuelve lo que se movió de verdad.
    /// El valor de una propiedad de audio en el cuadro `f`: el de su pista si está animada, o el fijo de la capa.
    pub fn audio_value(&self, p: Prop, f: u32) -> f32 {
        if self.tracks.has(p) {
            self.tracks.value_at(p, f).0[0]
        } else {
            self.audio.as_ref().map_or(p.default_value()[0], |a| a.params.get(p))
        }
    }

    /// Cambia una propiedad de audio: con cronómetro, pone clave en el cuadro `f`; sin él, cambia el valor fijo.
    pub fn audio_set(&mut self, p: Prop, f: u32, v: f32) {
        let (lo, hi) = p.audio_range();
        let v = v.clamp(lo, hi);
        if self.tracks.has(p) {
            self.tracks.set(p, f, [v, 0.0], p.audio_interp());
        } else if let Some(a) = &mut self.audio {
            a.params.set(p, v);
        }
    }

    /// El cronómetro de una propiedad de audio: al encenderlo se pone una clave con el valor actual; al apagarlo se borran las claves y
    /// el valor de este cuadro pasa a ser el fijo.
    pub fn audio_stopwatch(&mut self, p: Prop, f: u32) {
        let v = self.audio_value(p, f);
        if self.tracks.has(p) {
            self.tracks.clear_prop(p);
            if let Some(a) = &mut self.audio {
                a.params.set(p, v);
            }
        } else {
            self.tracks.set(p, f, [v, 0.0], p.audio_interp());
        }
    }

    pub fn shift_time(&mut self, d: i32) -> i32 {
        let d = d.max(-(self.first_used_frame() as i32));
        if d == 0 {
            return 0;
        }
        let mv = |k: u32| (k as i64 + d as i64).max(0) as u32;
        self.keys = std::mem::take(&mut self.keys).into_iter().map(|(k, x)| (mv(k), x)).collect();
        self.tracks.shift_all(d);
        self.in_f = mv(self.in_f);
        self.out_f = self.out_f.map(mv);
        if let Some(r) = self.stopmotion.as_mut() {
            r.start = mv(r.start);
        }
        d
    }

    /// Recorta el principio de la barra hasta el cuadro `new_in` (sin pasar del final de la capa en una composición de `len` cuadros).
    /// En un audio, la capa empieza más tarde pero sigue sonando lo mismo desde ese punto del archivo: `offset` avanza lo recortado
    /// y no se puede ir antes del principio del archivo.
    pub fn trim_in(&mut self, new_in: u32, len: u32, fps: f32) {
        let new_in = new_in.min(self.out_frame(len));
        // Un video muestra desde más adelante (o desde antes, sin pasar de su primer cuadro). `fps` son los del proyecto.
        if let Some(v) = self.video.as_mut() {
            let step = v.step(fps.round() as u32);
            let delta = new_in as i64 - self.in_f as i64;
            let start = (v.start as f64 + delta as f64 * step + 1e-6).floor().clamp(0.0, v.frames.saturating_sub(1) as f64);
            let applied = ((start - v.start as f64) / step).round() as i64;
            v.start = start as u32;
            self.in_f = (self.in_f as i64 + applied).max(0) as u32;
            return;
        }
        match (self.kind, self.audio.as_mut()) {
            (LayerKind::Audio, Some(a)) => {
                let delta = (new_in as f32 - self.in_f as f32) / fps.max(1.0);
                let off = (a.offset + delta).max(0.0);
                let applied = ((off - a.offset) * fps.max(1.0)).round() as i64;
                a.offset = off;
                self.in_f = (self.in_f as i64 + applied).max(0) as u32;
            }
            _ => self.in_f = new_in,
        }
    }

    /// El cuadro en caché que se ve en el cuadro `f` del proyecto (solo capas de video).
    pub fn video_frame(&self, f: u32, fps: u32) -> Option<u32> {
        self.video.as_ref().map(|v| v.frame_after(f.saturating_sub(self.in_f), fps))
    }

    /// La salida de una capa de video nunca pasa del último cuadro del video. Se llama después de cambiar la barra.
    pub fn clamp_video_out(&mut self, fps: u32) {
        if let Some(v) = &self.video {
            let max = self.in_f.saturating_add(v.span(fps) - 1);
            self.out_f = Some(self.out_f.map_or(max, |o| o.min(max)).max(self.in_f));
        }
    }

    /// Descarta referencias de video imposibles (un archivo dañado o ajeno).
    fn sanitize_media(&mut self, fps: u32) {
        let ok = |v: &VideoRef| crate::media::valid_key(&v.key) && v.rate.is_finite() && (1.0..=120.0).contains(&v.rate) && v.frames <= crate::media::MAX_FRAMES && v.start < v.frames && (1..=120).contains(&v.base_fps);
        if self.video.as_ref().map_or(false, |v| !ok(v)) {
            self.video = None;
        }
        if let Some(a) = self.audio.as_mut() {
            let fine = |s: &VideoSource| (1.0..=120.0).contains(&s.rate) && (1..=120).contains(&s.base_fps);
            a.source = a.source.filter(fine);
        }
        if self.audio.as_ref().and_then(|a| a.video_key.as_deref()).map_or(false, |k| !crate::media::valid_key(k)) {
            self.audio = None;
        }
        self.clamp_video_out(fps);
    }

    /// Pone al día las rutas relativas del video cuando el proyecto se guarda en `dir`.
    pub fn refresh_video_paths(&mut self, dir: Option<&std::path::Path>) {
        let rel = |path: &str| dir.and_then(|d| std::path::Path::new(path).strip_prefix(d).ok()).map(|r| r.to_string_lossy().to_string());
        if let Some(v) = self.video.as_mut() {
            v.rel = rel(&v.path);
        }
        if let Some(a) = self.audio.as_mut().filter(|a| a.video_key.is_some()) {
            a.rel = rel(&a.path);
        }
    }

    /// Convierte las claves de proyectos anteriores (una sola pista) en pistas por propiedad.
    pub fn migrate_legacy(&mut self) {
        if !self.legacy_xform.is_empty() {
            if self.tracks.is_empty() {
                self.tracks = Tracks::from_legacy(&self.legacy_xform);
            }
            self.legacy_xform.clear();
        }
    }

    fn shift_from(&mut self, f: u32, up: bool) {
        let moved: Vec<(u32, Arc<Drawing>)> = self.keys.split_off(&f).into_iter().collect();
        for (k, d) in moved {
            self.keys.insert(if up { k + 1 } else { k.saturating_sub(1) }, d);
        }
        self.tracks.shift_from(f, up);
    }

    /// Los dibujos de la capa como bloques `(entrada, duración, dibujo)`; el último dura hasta el final de la escena.
    pub fn drawing_blocks(&self, len: u32) -> Vec<(u32, u32, Arc<Drawing>)> {
        let mut out: Vec<(u32, u32, Arc<Drawing>)> = self.keys.iter().map(|(k, d)| (*k, 0, d.clone())).collect();
        for i in 0..out.len() {
            let end = out.get(i + 1).map_or(len.max(out[i].0 + 1), |n| n.0);
            out[i].1 = end - out[i].0;
        }
        out
    }

    /// Como `drawing_blocks`, pero para moverlos o copiarlos: el último, que solo "sostiene" hasta el final, no arrastra esa
    /// cola, sino que dura como el anterior (o un fotograma si es el único).
    fn movable_blocks(&self, len: u32) -> Vec<(u32, u32, Arc<Drawing>)> {
        let mut b = self.drawing_blocks(len);
        let n = b.len();
        if n > 0 {
            let prev = if n > 1 { b[n - 2].1 } else { 1 };
            b[n - 1].1 = b[n - 1].1.min(prev);
        }
        b
    }

    /// Las entradas de los dibujos que se ven en algún fotograma de `a..=b`.
    pub fn blocks_in(&self, a: u32, b: u32, len: u32) -> BTreeSet<u32> {
        self.drawing_blocks(len).iter().filter(|x| x.0 <= b && x.0 + x.1 > a).map(|x| x.0).collect()
    }

    /// Coloca los bloques seguidos desde `from` y devuelve la entrada de cada uno.
    fn lay_blocks(&mut self, from: u32, blocks: impl IntoIterator<Item = (u32, Arc<Drawing>)>) -> Vec<u32> {
        let mut f = from;
        let mut out = Vec::new();
        self.keys.clear();
        for (dur, d) in blocks {
            self.keys.insert(f, d);
            out.push(f);
            f += dur;
        }
        out
    }

    /// Mueve los dibujos elegidos (por su entrada) delante del que hoy está en el puesto `to` (o al final). El resto se corre
    /// para hacerles sitio. Devuelve las nuevas entradas de los movidos, o `None` si nada cambia de orden.
    pub fn move_blocks(&mut self, sel: &BTreeSet<u32>, to: usize, len: u32) -> Option<BTreeSet<u32>> {
        let blocks = self.movable_blocks(len);
        let first = blocks.first()?.0;
        let mut order: Vec<usize> = (0..blocks.len()).filter(|i| !sel.contains(&blocks[*i].0)).collect();
        let at = order.iter().filter(|i| **i < to).count();
        let moved: Vec<usize> = (0..blocks.len()).filter(|i| sel.contains(&blocks[*i].0)).collect();
        let n = moved.len();
        order.splice(at..at, moved);
        if n == 0 || order.windows(2).all(|w| w[0] < w[1]) {
            return None;
        }
        let starts = self.lay_blocks(first, order.iter().map(|i| (blocks[*i].1, blocks[*i].2.clone())));
        Some(starts[at..at + n].iter().copied().collect())
    }

    /// Copia de los dibujos elegidos con lo que dura cada uno.
    pub fn copy_blocks(&self, sel: &BTreeSet<u32>, len: u32) -> Vec<(u32, Arc<Drawing>)> {
        self.movable_blocks(len).into_iter().filter(|b| sel.contains(&b.0)).map(|b| (b.1, b.2)).collect()
    }

    /// Quita los dibujos elegidos y cierra el hueco.
    pub fn remove_blocks(&mut self, sel: &BTreeSet<u32>, len: u32) {
        let blocks = self.movable_blocks(len);
        let Some(first) = blocks.first().map(|b| b.0) else { return };
        self.lay_blocks(first, blocks.into_iter().filter(|b| !sel.contains(&b.0)).map(|b| (b.1, b.2)));
    }

    /// Inserta los bloques en el fotograma `at` sin borrar nada: lo posterior se corre. A mitad de un dibujo que no es el
    /// último, entran a continuación de él. Devuelve las entradas de lo insertado.
    pub fn insert_blocks(&mut self, clip: &[(u32, Arc<Drawing>)], at: u32, len: u32) -> BTreeSet<u32> {
        let total: u32 = clip.iter().map(|c| c.0).sum();
        let blocks = self.drawing_blocks(len);
        let mut point = at;
        let mut shift = total;
        match blocks.first() {
            Some(first) if at < first.0 => shift = (at + total).saturating_sub(first.0),
            _ => {
                if let Some((i, b)) = blocks.iter().enumerate().find(|(_, b)| at > b.0 && at < b.0 + b.1) {
                    if i + 1 < blocks.len() {
                        point = b.0 + b.1;
                    }
                }
            }
        }
        let later: Vec<(u32, Arc<Drawing>)> = self.keys.split_off(&point).into_iter().collect();
        for (k, d) in later {
            self.keys.insert(k + shift, d);
        }
        let mut f = point;
        let mut out = BTreeSet::new();
        for (dur, d) in clip {
            self.keys.insert(f, detached(d));
            out.insert(f);
            f += dur;
        }
        out
    }

    pub fn key_at_or_before(&self, f: u32) -> Option<u32> {
        self.keys.range(..=f).next_back().map(|(k, _)| *k)
    }

    pub fn drawing_at(&self, f: u32) -> Option<&Drawing> {
        self.keys.range(..=f).next_back().map(|(_, d)| &**d)
    }

    pub fn drawing_at_mut(&mut self, f: u32) -> Option<DrawingMut<'_>> {
        let at = self.key_at_or_before(f)?;
        let d = &self.keys[&at];
        let twins = if d.share == 0 { Vec::new() } else { self.keys.iter().filter(|(k, x)| **k != at && Arc::ptr_eq(x, d)).map(|(k, _)| *k).collect() };
        Some(DrawingMut { keys: &mut self.keys, at, twins })
    }

    /// Marca como reutilizado el dibujo de la clave `k` y lo devuelve para ponerlo en otro fotograma.
    pub fn reuse(&mut self, k: u32) -> Option<Arc<Drawing>> {
        let cur = self.keys.get(&k)?.clone();
        if cur.share != 0 {
            return Some(cur);
        }
        let share = self.keys.values().map(|d| d.share).max().unwrap_or(0) + 1;
        let new = Arc::new(Drawing { share, ..(*cur).clone() });
        for d in self.keys.values_mut() {
            if Arc::ptr_eq(d, &cur) {
                *d = new.clone();
            }
        }
        Some(new)
    }

    /// En cuántos fotogramas clave está el dibujo que empieza en `k`.
    pub fn uses(&self, k: u32) -> usize {
        self.keys.get(&k).map_or(0, |d| self.keys.values().filter(|x| Arc::ptr_eq(x, d)).count())
    }

    /// Separa el uso de la clave `k`: desde ahora se edita solo.
    pub fn make_unique(&mut self, k: u32) {
        if let Some(d) = self.keys.get(&k) {
            let own = detached(d);
            self.keys.insert(k, own);
        }
    }

    /// Al abrir un proyecto: vuelve a unir los usos de cada dibujo reutilizado. Solo si siguen siendo idénticos.
    fn relink(&mut self) {
        let mut first: BTreeMap<u64, (Arc<Drawing>, Vec<u8>)> = BTreeMap::new();
        for d in self.keys.values_mut() {
            if d.share == 0 {
                continue;
            }
            let bytes = serde_json::to_vec(&**d).unwrap_or_default();
            match first.get(&d.share) {
                Some((same, b)) if *b == bytes => *d = same.clone(),
                Some(_) => *d = detached(d),
                None => {
                    first.insert(d.share, (d.clone(), bytes));
                }
            }
        }
    }

    /// Inserta un fotograma tras `f`: alarga la exposición del dibujo actual.
    pub fn insert_frame(&mut self, f: u32) {
        self.shift_from(f + 1, true);
    }

    /// Quita el fotograma `f`: acorta la exposición.
    pub fn remove_frame(&mut self, f: u32) {
        if self.keys.contains_key(&f) && self.keys.contains_key(&(f + 1)) {
            self.keys.remove(&f);
        }
        self.tracks.remove_frame_keys(f);
        self.shift_from(f + 1, false);
    }

    /// Dibujos distintos de la capa en orden de aparición: los fotogramas que muestran
    /// el mismo dibujo (sustitución) comparten número. Devuelve (primer fotograma, dibujo).
    pub fn unique_drawings(&self) -> Vec<(u32, Arc<Drawing>)> {
        let mut out: Vec<(u32, Arc<Drawing>)> = Vec::new();
        for (k, d) in &self.keys {
            if !out.iter().any(|(_, e)| Arc::ptr_eq(e, d)) {
                out.push((*k, d.clone()));
            }
        }
        out
    }

    /// Número (desde 0) del dibujo que empieza en la clave `k`.
    pub fn drawing_number(&self, k: u32) -> Option<usize> {
        let d = self.keys.get(&k)?;
        self.unique_drawings().iter().position(|(_, e)| Arc::ptr_eq(e, d))
    }

    /// Dibujos (clave de inicio) dentro de [a, b], en orden.
    pub fn keys_in(&self, a: u32, b: u32) -> Vec<u32> {
        self.keys.range(a..=b).map(|(k, _)| *k).collect()
    }

    /// Duplica la duración de cada dibujo (×2).
    pub fn double_timing(&mut self) {
        self.keys = std::mem::take(&mut self.keys).into_iter().map(|(k, d)| (k * 2, d)).collect();
        self.tracks.double();
    }

    /// Invierte el orden de los dibujos entre a y b, conservando cuándo empieza cada uno.
    pub fn reverse_range(&mut self, a: u32, b: u32) {
        let ks = self.keys_in(a, b);
        let ds: Vec<Arc<Drawing>> = ks.iter().map(|k| self.keys[k].clone()).collect();
        for (k, d) in ks.iter().zip(ds.into_iter().rev()) {
            self.keys.insert(*k, d);
        }
    }

    /// Ida y vuelta: tras b repite los dibujos de a..b al revés (sin repetir los extremos).
    pub fn swing_range(&mut self, a: u32, b: u32, length: u32) -> u32 {
        let ks = self.keys_in(a, b);
        if ks.len() < 3 {
            return length;
        }
        let end = self.keys.range(b + 1..).next().map(|(k, _)| *k).unwrap_or(length).max(b + 1);
        // La vuelta usa los mismos dibujos, no copias (los extremos no se repiten).
        for k in &ks[1..ks.len() - 1] {
            self.reuse(*k);
        }
        let mut timings: Vec<(u32, Arc<Drawing>)> = Vec::new();
        for (i, k) in ks.iter().enumerate() {
            let next = ks.get(i + 1).copied().unwrap_or(end);
            timings.push((next - k, self.keys[k].clone()));
        }
        let back: Vec<(u32, Arc<Drawing>)> = timings[1..timings.len() - 1].iter().rev().cloned().collect();
        let total: u32 = back.iter().map(|t| t.0).sum();
        // Hacer sitio después del bloque
        let moved: Vec<(u32, Arc<Drawing>)> = self.keys.split_off(&end).into_iter().collect();
        for (k, d) in moved {
            self.keys.insert(k + total, d);
        }
        let mut f = end;
        for (dur, d) in back {
            self.keys.insert(f, d);
            f += dur;
        }
        debug_assert!(f == end + total);
        if end < length {
            length + total
        } else {
            end + total
        }
    }

    /// Vacía los fotogramas a..b: quita los dibujos que empiezan ahí y deja un hueco.
    pub fn clear_range(&mut self, a: u32, b: u32) {
        let after = self.drawing_at(b + 1).cloned();
        let resume = self.keys.contains_key(&(b + 1));
        for k in self.keys_in(a, b) {
            self.keys.remove(&k);
        }
        self.keys.insert(a, Arc::new(Drawing::default()));
        if !resume {
            if let Some(d) = after {
                self.keys.insert(b + 1, detached(&d));
            }
        }
    }
}

/// La otra capa del mismo enlace (un video con su sonido).
fn partner(layers: &[Layer], li: usize) -> Option<usize> {
    let l = layers.get(li)?;
    let link = l.link?;
    let want = match l.kind {
        LayerKind::Video => LayerKind::Audio,
        LayerKind::Audio => LayerKind::Video,
        _ => return None,
    };
    layers.iter().position(|o| o.kind == want && o.link == Some(link))
}

/// En una pareja, la capa de video; en una capa suelta, ella misma.
fn video_side(layers: &[Layer], li: usize) -> usize {
    match partner(layers, li) {
        Some(j) if layers[j].kind == LayerKind::Video => j,
        _ => li,
    }
}

/// El sonido enlazado queda con la misma entrada, salida y recorte que su video.
fn mirror_video(layers: &mut [Layer], v: usize) {
    if layers[v].kind != LayerKind::Video {
        return;
    }
    let Some(a) = partner(layers, v) else { return };
    let (in_f, out_f) = (layers[v].in_f, layers[v].out_f);
    // El sonido extraído va en el mismo tiempo que los cuadros de la caché.
    let secs = layers[v].video.as_ref().map(|x| (x.key.clone(), x.start as f32 / if x.per_frame { x.base_fps as f32 } else { x.rate }));
    let l = &mut layers[a];
    (l.in_f, l.out_f) = (in_f, out_f);
    if let (Some(audio), Some((key, offset))) = (l.audio.as_mut(), secs) {
        if audio.video_key.as_ref() == Some(&key) {
            audio.offset = offset;
        }
    }
}

/// La capa de sonido de la capa de video `l`, con su misma barra.
fn sound_layer(l: &Layer, v: &VideoRef) -> Layer {
    let mut a = Layer::new(format!("{} (audio)", v.name));
    a.kind = LayerKind::Audio;
    let source = Some(VideoSource { per_frame: v.per_frame, rate: v.rate, base_fps: v.base_fps });
    a.audio = Some(AudioRef { path: v.path.clone(), rel: v.rel.clone(), name: v.name.clone(), video_key: Some(v.key.clone()), source, ..Default::default() });
    (a.link, a.group, a.in_f, a.out_f) = (l.link, l.group, l.in_f, l.out_f);
    a
}

/// Cambia el video en una composición. Si el anterior no tenía sonido y el nuevo sí, se añade su capa debajo, enlazada con
/// números desde `link`. Devuelve dónde quedaron las capas añadidas, de arriba abajo.
fn relink_in(layers: &mut Vec<Layer>, old: &str, new: &VideoRef, fps: u32, link: &mut u64) -> Vec<usize> {
    let (mut videos, mut silent) = (Vec::new(), Vec::new());
    for (i, l) in layers.iter_mut().enumerate() {
        if let Some(v) = l.video.as_mut().filter(|v| v.key == old) {
            if new.audio && !v.audio {
                silent.push(i);
            }
            let start = v.start.min(new.frames.saturating_sub(1));
            *v = VideoRef { start, name: v.name.clone(), ..new.clone() };
            l.clamp_video_out(fps);
            videos.push(i);
        }
        if l.audio.as_ref().and_then(|a| a.video_key.as_deref()) == Some(old) {
            if let Some(a) = l.audio.as_mut().filter(|_| new.audio) {
                (a.path, a.rel, a.video_key) = (new.path.clone(), new.rel.clone(), Some(new.key.clone()));
                a.source = Some(VideoSource { per_frame: new.per_frame, rate: new.rate, base_fps: new.base_fps });
            } else {
                l.audio = None;
            }
        }
    }
    for v in videos {
        if !new.audio {
            if let Some(a) = partner(layers, v) {
                layers[a].link = None;
                layers[v].link = None;
            }
        }
        mirror_video(layers, v);
    }
    silent.retain(|&v| partner(layers, v).is_none());
    // De abajo arriba: añadir una no mueve las que faltan.
    for &v in silent.iter().rev() {
        layers[v].link = Some(*link);
        *link += 1;
        let Some(video) = layers[v].video.clone() else { continue };
        let sound = sound_layer(&layers[v], &video);
        layers.insert(v + 1, sound);
        mirror_video(layers, v);
    }
    silent.iter().enumerate().map(|(k, &v)| v + 1 + k).collect()
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Project {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub length: u32,
    pub background: Rgba,
    /// La capa 0 es la de más arriba.
    pub layers: Vec<Layer>,
    pub palette: Vec<Rgba>,
    /// Planos del StoryBoard.
    #[serde(default)]
    pub storyboard: Vec<Panel>,
    /// Rango de reproducción (primer y último fotograma, desde 0).
    #[serde(default)]
    pub range: Option<(u32, u32)>,
    /// Paletas de la escena, con colores con nombre.
    #[serde(default)]
    pub palettes: Vec<NamedPalette>,
    /// Conjunto de salas con el que se creó el proyecto (trad, cutout, mg, story, animatic).
    #[serde(default)]
    pub room_set: String,
    /// Salas abiertas (pestañas), en orden: tipo de sala y nombre propio si se renombró.
    #[serde(default)]
    pub rooms: Vec<RoomTab>,
    /// Editores elegidos en los huecos de las salas, de este proyecto: «sala/hueco» → identificador del editor. Lo que no está aquí
    /// es el preset de la sala, así que un proyecto nuevo siempre arranca con las salas de fábrica.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, String>,
    /// Pinceles guardados del proyecto (los incluidos con el programa no se guardan aquí).
    #[serde(default)]
    pub brush_presets: Vec<crate::presets::BrushPreset>,
    /// Imágenes de punta y de textura que usan el pincel y los presets.
    #[serde(default)]
    pub brush_images: Vec<crate::presets::BrushImage>,
    /// Pincel que estaba en uso al guardar.
    #[serde(default)]
    pub brush_state: Option<crate::presets::BrushState>,
    /// Exportar con el look de la mesa. Sin valor, encendido si la hoja tiene un papel de estudio (ver `look_on`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_look: Option<bool>,
    /// Cambiar el papel con cada dibujo nuevo (depende del anterior). Sin valor, encendido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vary_paper: Option<bool>,
    /// Los valores de la mesa para la exportación en marcha (no se guarda): solo los lleva la copia que se exporta.
    #[serde(skip)]
    pub table: Option<std::sync::Arc<crate::look::TableLook>>,
    /// Carpeta donde está el archivo del proyecto (no se guarda): sirve para encontrar las carpetas de Stop Motion.
    #[serde(skip)]
    pub base_dir: Option<std::path::PathBuf>,
    /// Caché de las secuencias Stop Motion abiertas (no se guarda).
    #[serde(skip)]
    pub sm: crate::stopmotion::SmCache,
    /// Composiciones de las precomposiciones (la principal es `layers`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comps: Vec<Composition>,
    /// Precomposiciones abiertas para editarlas, de fuera adentro (no se guarda).
    #[serde(skip)]
    pub stack: Vec<Level>,
}

/// Una composición guardada: las capas de una precomposición y su duración (mismo tamaño y velocidad que el proyecto).
#[derive(Clone, Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Composition {
    pub id: u64,
    pub name: String,
    pub layers: Vec<Layer>,
    pub length: u32,
    /// Es la composición de un plano del storyboard (no una precomposición).
    #[serde(skip_serializing_if = "is_false")]
    pub panel: bool,
}

/// Un nivel de la pila de «entrar en la capa»: lo que había fuera de la composición que se está editando. Mientras se edita una
/// precomposición, sus capas ocupan `Project::layers` y las de fuera esperan aquí (no se guarda: se guarda siempre la principal).
#[derive(Clone, Debug)]
pub struct Level {
    pub comp_id: u64,
    pub layers: Vec<Layer>,
    pub length: u32,
    /// Capa y cuadro que había elegidos fuera, para volver a ellos al salir.
    pub cl: usize,
    pub frame: u32,
}

/// Una pestaña de sala guardada en el proyecto.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct RoomTab {
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Swatch {
    pub name: String,
    pub color: Rgba,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct NamedPalette {
    pub name: String,
    pub colors: Vec<Swatch>,
}

fn sw(name: &str, c: [u8; 3]) -> Swatch {
    Swatch { name: name.into(), color: [c[0], c[1], c[2], 255] }
}

/// Paletas de escena por defecto: Boceto, Limpieza y Color.
pub fn default_palettes() -> Vec<NamedPalette> {
    vec![
        NamedPalette {
            name: "Boceto".into(),
            colors: vec![sw("Azul boceto", [70, 120, 220]), sw("Rojo boceto", [220, 70, 70]), sw("Gris", [128, 128, 132])],
        },
        NamedPalette { name: "Limpieza".into(), colors: vec![sw("Negro", [0, 0, 0]), sw("Línea vectorizada", [20, 20, 24])] },
        NamedPalette {
            name: "Color".into(),
            colors: vec![
                sw("Negro", [0, 0, 0]),
                sw("Blanco", [255, 255, 255]),
                sw("Rojo", [179, 57, 57]),
                sw("Verde", [63, 131, 63]),
                sw("Azul", [63, 63, 149]),
                sw("Azul claro", [58, 70, 191]),
                sw("Violeta", [158, 72, 159]),
                sw("Amarillo", [253, 216, 53]),
                sw("Naranja", [251, 140, 0]),
                sw("Piel", [255, 204, 170]),
                sw("Marrón", [141, 85, 36]),
                sw("Cielo", [207, 232, 255]),
            ],
        },
    ]
}

pub fn default_palette() -> Vec<Rgba> {
    vec![
        [20, 20, 24, 255],
        [255, 255, 255, 255],
        [128, 128, 132, 255],
        [200, 200, 204, 255],
        [229, 57, 53, 255],
        [251, 140, 0, 255],
        [253, 216, 53, 255],
        [124, 179, 66, 255],
        [46, 125, 50, 255],
        [0, 172, 193, 255],
        [30, 136, 229, 255],
        [57, 73, 171, 255],
        [142, 36, 170, 255],
        [216, 27, 96, 255],
        [255, 204, 170, 255],
        [141, 85, 36, 255],
    ]
}

impl Project {
    pub fn blank(width: u32, height: u32, fps: u32, length: u32) -> Self {
        Project {
            width,
            height,
            fps,
            length,
            background: [255, 255, 255, 255],
            layers: vec![Layer::new("Capa 1")],
            palette: default_palette(),
            storyboard: Vec::new(),
            slots: BTreeMap::new(),
            range: None,
            palettes: default_palettes(),
            room_set: String::new(),
            rooms: Vec::new(),
            brush_presets: Vec::new(),
            brush_images: Vec::new(),
            brush_state: None,
            table_look: None,
            vary_paper: None,
            table: None,
            base_dir: None,
            sm: Default::default(),
            comps: Vec::new(),
            stack: Vec::new(),
        }
    }

    /// Una copia con los mismos ajustes (tamaño, velocidad, fondo y caché de Stop Motion) pero sin capas ni composiciones.
    pub fn shell(&self) -> Project {
        Project {
            width: self.width,
            height: self.height,
            fps: self.fps,
            length: self.length,
            background: self.background,
            layers: Vec::new(),
            palette: Vec::new(),
            storyboard: Vec::new(),
            slots: BTreeMap::new(),
            range: None,
            palettes: Vec::new(),
            room_set: String::new(),
            rooms: Vec::new(),
            brush_presets: Vec::new(),
            brush_images: Vec::new(),
            brush_state: None,
            table_look: None,
            vary_paper: None,
            table: None,
            base_dir: self.base_dir.clone(),
            sm: self.sm.clone(),
            comps: Vec::new(),
            stack: Vec::new(),
        }
    }


    /// ¿Se exporta con el look de la mesa? Hace falta un papel de estudio en la hoja.
    pub fn look_on(&self) -> bool {
        crate::paper::for_background(self.background).is_some() && self.table_look.unwrap_or(true)
    }

    /// ¿El papel cambia con cada dibujo nuevo (al reproducir y al exportar)?
    pub fn vary_on(&self) -> bool {
        self.look_on() && self.vary_paper.unwrap_or(true)
    }

    /// Índice de la capa con ese uid.
    pub fn index_of_uid(&self, uid: u64) -> Option<usize> {
        (uid != 0).then(|| self.layers.iter().position(|l| l.uid == uid)).flatten()
    }

    /// Transformación con la que se dibuja la capa li en el cuadro f: la suya compuesta con la de sus madres (con un tope de
    /// profundidad por si un archivo roto trae un ciclo).
    /// ¿La capa li muestra papel cebolla (con el general activo)? Las capas de dibujos lo deciden cada una; las demás
    /// siguen como antes: solo mientras son la capa actual.
    pub fn shows_onion(&self, li: usize, current: usize) -> bool {
        let l = &self.layers[li];
        if l.kind.has_onion() {
            l.onion
        } else {
            li == current
        }
    }


    /// Dónde cae en la escena el punto de anclaje de la capa li en el cuadro f (con sus madres y colecciones).
    pub fn pivot_at(&self, li: usize, f: u32) -> [f32; 2] {
        let (w, h) = (self.width as f32, self.height as f32);
        let own = self.layers[li].transform_at(f);
        self.effective_at(li, f).apply(w, h, [w / 2.0 + own.ax, h / 2.0 + own.ay])
    }

    /// Lleva el punto de anclaje de la capa li al punto `to` de la escena sin cambiar lo que se ve en el cuadro f.
    pub fn move_pivot(&mut self, li: usize, f: u32, to: [f32; 2]) {
        let (w, h) = (self.width as f32, self.height as f32);
        let p = self.effective_at(li, f).invert(w, h, to);
        self.layers[li].tracks.move_anchor(f, [p[0] - w / 2.0, p[1] - h / 2.0]);
    }

    /// Profundidad de la cámara en el cuadro f (la de la primera capa de cámara visible; sin ella, la distancia por defecto).
    pub fn camera_z_at(&self, f: u32) -> f32 {
        self.layers.iter().find(|l| l.kind == LayerKind::Camera && l.visible).map_or(-CAM_DIST, |c| c.depth_at(f))
    }

    /// Escala de perspectiva de la capa li en el cuadro f: 1 para las 2D y las que están a la distancia por defecto; más
    /// chica cuanto más lejos de la cámara, más grande cuanto más cerca.
    pub fn perspective_at(&self, li: usize, f: u32) -> f32 {
        let l = &self.layers[li];
        if !l.is3d || l.kind == LayerKind::Camera {
            return 1.0;
        }
        CAM_DIST / (l.z_at(f) - self.camera_z_at(f)).max(40.0)
    }

    /// Transformación con la que se ve la capa li en el cuadro f: la de `effective_flat_at` más la perspectiva de su
    /// profundidad. Es la del visor 2D, la exportación y la edición.
    pub fn effective_at(&self, li: usize, f: u32) -> XKey {
        let t = self.effective_flat_at(li, f);
        let l = &self.layers[li];
        if !l.is3d || l.kind == LayerKind::Camera {
            return t;
        }
        // La cámara (su posición X/Y y su giro) mueve y gira lo que ve; la perspectiva lo achica o agranda según la distancia.
        let k = self.perspective_at(li, f);
        let rig = self.camera_rig(f);
        if k == 1.0 && rig.pos[0] == 0.0 && rig.pos[1] == 0.0 && rig.roll == 0.0 {
            return t;
        }
        let (sn, cs) = (-rig.roll).to_radians().sin_cos();
        let (px, py) = (-rig.pos[0] * k, -rig.pos[1] * k);
        let view = XKey { s: k, r: -rig.roll, x: px * cs - py * sn, y: px * sn + py * cs, ..XKey::default() };
        let (w, h) = (self.width as f32, self.height as f32);
        t.compose(&view, w, h)
    }

    /// Como `effective_at` pero sin perspectiva: dónde está la capa en el espacio 3D (la vista 3D proyecta ella misma).
    pub fn effective_flat_at(&self, li: usize, f: u32) -> XKey {
        self.effective_inner(li, f, 0)
    }

    fn effective_inner(&self, li: usize, f: u32, depth: u8) -> XKey {
        let (w, h) = (self.width as f32, self.height as f32);
        // Sin inclinación 3D, la orientación Z es un giro más (ver `XKey::folded`).
        let mut t = self.layers[li].transform_at(f).folded();
        let mut cur = li;
        for _ in 0..16 {
            let Some(pi) = self.layers[cur].parent.and_then(|u| self.index_of_uid(u)) else { break };
            if pi == li {
                break;
            }
            t = t.compose(&self.layers[pi].transform_at(f).folded(), w, h);
            cur = pi;
        }
        // Una capa de una colección se mueve con ella, y la colección con la suya, a cualquier profundidad.
        if let Some(ci) = self.collection_of(li) {
            if ci != li && depth < 32 {
                t = t.compose(&self.effective_inner(ci, f, depth + 1), w, h);
            }
        }
        t
    }

    /// ¿Vincular child a parent crearía un ciclo (o la capa a sí misma)?
    pub fn would_cycle(&self, child: usize, parent: usize) -> bool {
        let mut cur = parent;
        for _ in 0..=self.layers.len() {
            if cur == child {
                return true;
            }
            match self.layers[cur].parent.and_then(|u| self.index_of_uid(u)) {
                Some(p) => cur = p,
                None => return false,
            }
        }
        true
    }

    pub fn next_uid(&self) -> u64 {
        self.layers.iter().map(|l| l.uid).max().unwrap_or(0) + 1
    }

    /// Vincula la capa child a parent (o la suelta con None). Devuelve false si crearía un ciclo.
    pub fn set_parent(&mut self, child: usize, parent: Option<usize>) -> bool {
        let Some(p) = parent else {
            self.layers[child].parent = None;
            return true;
        };
        if p >= self.layers.len() || self.would_cycle(child, p) {
            return false;
        }
        if self.layers[p].uid == 0 {
            self.layers[p].uid = self.next_uid();
        }
        self.layers[child].parent = Some(self.layers[p].uid);
        true
    }

    /// Suelta a las hijas de la capa li (antes de borrarla).
    pub fn release_children(&mut self, li: usize) {
        let uid = self.layers[li].uid;
        if uid != 0 {
            for l in &mut self.layers {
                if l.parent == Some(uid) {
                    l.parent = None;
                }
            }
        }
    }

    /// Deja los vínculos válidos (por si el archivo está editado o dañado): uid únicos, madres que existen y sin ciclos.
    pub fn fix_links(&mut self) {
        let mut seen = std::collections::HashSet::new();
        for l in &mut self.layers {
            if l.uid != 0 && !seen.insert(l.uid) {
                l.uid = 0;
            }
        }
        for i in 0..self.layers.len() {
            let Some(u) = self.layers[i].parent else { continue };
            let ok = self.index_of_uid(u).map_or(false, |p| p != i && !self.would_cycle(i, p));
            if !ok {
                self.layers[i].parent = None;
            }
        }
    }

    /// La colección (índice) a la que pertenece directamente la capa li, si tiene una que existe.
    pub fn collection_of(&self, li: usize) -> Option<usize> {
        self.layers[li].group.and_then(|u| self.index_of_uid(u)).filter(|&ci| self.layers[ci].kind == LayerKind::Collection)
    }

    /// Las colecciones que contienen a la capa li, de la más cercana a la más lejana (sin límite de profundidad).
    pub fn ancestors(&self, li: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = li;
        for _ in 0..self.layers.len() {
            match self.collection_of(cur) {
                Some(ci) if ci != li && !out.contains(&ci) => {
                    out.push(ci);
                    cur = ci;
                }
                _ => break,
            }
        }
        out
    }

    /// Cuántas colecciones envuelven a la capa li.
    pub fn depth_of(&self, li: usize) -> usize {
        self.ancestors(li).len()
    }

    /// ¿Alguna colección que envuelve a la capa li está plegada?
    pub fn is_hidden_by_fold(&self, li: usize) -> bool {
        self.ancestors(li).iter().any(|&a| self.layers[a].collapsed)
    }

    /// Las capas que están directamente en la colección ci, de arriba abajo.
    pub fn members_of(&self, ci: usize) -> Vec<usize> {
        let uid = self.layers[ci].uid;
        if uid == 0 || self.layers[ci].kind != LayerKind::Collection {
            return Vec::new();
        }
        (0..self.layers.len()).filter(|&i| self.layers[i].group == Some(uid)).collect()
    }

    /// Cuántas capas hay en el árbol de li (ella incluida): una colección con todo lo que contiene, a cualquier profundidad.
    pub fn subtree_len(&self, li: usize) -> usize {
        let mut n = 1;
        while li + n < self.layers.len() && self.ancestors(li + n).contains(&li) {
            n += 1;
        }
        n
    }

    /// ¿Se dibuja la capa li en el cuadro f? Las colecciones no dibujan nada por sí mismas; una capa dentro de colecciones
    /// necesita además que todas estén visibles y dentro de su barra, y vale el solo de cualquiera de ellas.
    pub fn shows(&self, li: usize, f: u32, any_solo: bool) -> bool {
        let l = &self.layers[li];
        if l.kind == LayerKind::Collection {
            return false;
        }
        let anc = self.ancestors(li);
        l.visible && l.active_at(f) && anc.iter().all(|&a| self.layers[a].visible && self.layers[a].active_at(f)) && (!any_solo || l.solo || anc.iter().any(|&a| self.layers[a].solo))
    }

    /// ¿Hay algo que el visor no sabe dibujar capa a capa en el cuadro f? Un modo de fusión que no es Normal, o una colección
    /// con opacidad o fusión propias (se componen aparte y luego se mezclan como una unidad).
    pub fn has_blend_at(&self, f: u32) -> bool {
        let any_solo = self.layers.iter().any(|l| l.solo);
        let shown: Vec<usize> = (0..self.layers.len()).filter(|&i| self.shows(i, f, any_solo)).collect();
        // Una precomposición se dibuja componiendo su contenido aparte, igual que las colecciones con fusión.
        if shown.iter().any(|&i| self.layers[i].blend != Blend::Normal || self.layers[i].kind == LayerKind::Precomp) {
            return true;
        }
        (0..self.layers.len()).any(|c| {
            let l = &self.layers[c];
            l.kind == LayerKind::Collection && l.visible && l.active_at(f) && (l.blend != Blend::Normal || l.opacity < 1.0 || l.tracks.has(Prop::Opacity)) && shown.iter().any(|&m| self.ancestors(m).contains(&c))
        })
    }

    /// Mete la capa li (o la colección li con todo lo que contiene) en una colección nueva, justo donde estaba y dentro de la
    /// misma colección que ella. Devuelve el índice de la colección nueva; lo agrupado queda debajo.
    pub fn group_layer(&mut self, li: usize) -> Option<usize> {
        if li >= self.layers.len() {
            return None;
        }
        let n = self.layers.iter().filter(|l| l.kind == LayerKind::Collection).count() + 1;
        let mut c = Layer::new(format!("Colección {n}"));
        c.kind = LayerKind::Collection;
        c.uid = self.next_uid();
        c.group = self.collection_of(li).map(|ci| self.layers[ci].uid);
        let uid = c.uid;
        self.layers.insert(li, c);
        self.layers[li + 1].group = Some(uid);
        Some(li)
    }

    /// Mete varias capas a la vez en una colección nueva, en el sitio de la de más arriba y dentro de su misma colección, con el
    /// orden que tenían. Si una de las elegidas es una colección y también lo está lo que contiene, solo se mueve la colección (con
    /// su contenido). Devuelve el índice de la colección nueva.
    pub fn group_layers(&mut self, idx: &[usize]) -> Option<usize> {
        let n = self.layers.len();
        let mut sel: Vec<usize> = idx.iter().copied().filter(|&i| i < n).collect();
        sel.sort_unstable();
        sel.dedup();
        match sel.len() {
            0 => return None,
            1 => return self.group_layer(sel[0]),
            _ => {}
        }
        let roots: Vec<usize> = sel.iter().copied().filter(|&i| !self.ancestors(i).iter().any(|a| sel.contains(a))).collect();
        let first = roots[0];
        let count = self.layers.iter().filter(|l| l.kind == LayerKind::Collection).count() + 1;
        let mut c = Layer::new(format!("Colección {count}"));
        c.kind = LayerKind::Collection;
        c.uid = self.next_uid();
        c.group = self.collection_of(first).map(|ci| self.layers[ci].uid);
        let uid = c.uid;
        // Se sacan los árboles de abajo arriba para que los índices de los de arriba no cambien.
        let mut trees: Vec<Vec<Layer>> = Vec::new();
        for &r in roots.iter().rev() {
            let len = self.subtree_len(r);
            trees.push(self.layers.drain(r..r + len).collect());
        }
        trees.reverse();
        self.layers.insert(first, c);
        let mut at = first + 1;
        for mut tree in trees {
            tree[0].group = Some(uid);
            for l in tree {
                self.layers.insert(at, l);
                at += 1;
            }
        }
        let map = self.normalize_groups();
        Some(map[first])
    }

    /// ¿Se puede soltar la capa li en ese sitio? No sobre sí misma ni dentro de su propio contenido, y «dentro» solo en
    /// colecciones.
    pub fn can_drop(&self, li: usize, d: LayerDrop) -> bool {
        let n = self.layers.len();
        let r = match d {
            LayerDrop::Into(r) | LayerDrop::Before(r) | LayerDrop::After(r) => r,
        };
        if li >= n || r >= n || r == li || self.ancestors(r).contains(&li) {
            return false;
        }
        !matches!(d, LayerDrop::Into(_)) || self.layers[r].kind == LayerKind::Collection
    }

    /// Mueve la capa li (con todo lo que contiene, si es una colección) a otro sitio de la lista: dentro de una colección
    /// (la primera de sus capas), o antes o después de otra capa, en la misma colección que esa. Devuelve el nuevo índice de li.
    pub fn move_layer_tree(&mut self, li: usize, d: LayerDrop) -> Option<usize> {
        if !self.can_drop(li, d) {
            return None;
        }
        let fresh = self.next_uid();
        let len = self.subtree_len(li);
        let mut moved: Vec<Layer> = self.layers.drain(li..li + len).collect();
        let adj = |i: usize| if i >= li + len { i - len } else { i };
        let (group, at) = match d {
            LayerDrop::Into(c) => {
                let c = adj(c);
                if self.layers[c].uid == 0 {
                    self.layers[c].uid = fresh;
                }
                (Some(self.layers[c].uid), c + 1)
            }
            LayerDrop::Before(r) => {
                let r = adj(r);
                (self.layers[r].group, r)
            }
            LayerDrop::After(r) => {
                let r = adj(r);
                (self.layers[r].group, r + self.subtree_len(r))
            }
        };
        moved[0].group = group;
        for (k, l) in moved.into_iter().enumerate() {
            self.layers.insert(at + k, l);
        }
        self.normalize_groups();
        Some(at)
    }

    /// Mueve la capa li a la colección ci. Devuelve el nuevo índice de la capa.
    pub fn move_to_collection(&mut self, li: usize, ci: usize) -> Option<usize> {
        self.move_layer_tree(li, LayerDrop::Into(ci))
    }

    /// Saca la capa li de su colección (queda justo debajo de ella, en la colección de fuera). Devuelve el nuevo índice.
    pub fn leave_collection(&mut self, li: usize) -> Option<usize> {
        let ci = self.collection_of(li)?;
        self.move_layer_tree(li, LayerDrop::After(ci))
    }

    /// Deshace la colección ci: lo que contiene pasa a la colección de fuera (o queda suelto). Devuelve el índice donde queda
    /// lo primero que contenía.
    pub fn ungroup(&mut self, ci: usize) -> Option<usize> {
        if ci >= self.layers.len() || self.layers[ci].kind != LayerKind::Collection {
            return None;
        }
        self.release_members(ci);
        self.release_children(ci);
        self.layers.remove(ci);
        Some(ci.min(self.layers.len().saturating_sub(1)))
    }

    /// Pasa lo que contiene la colección ci a la colección de fuera (antes de borrarla).
    pub fn release_members(&mut self, ci: usize) {
        let uid = self.layers[ci].uid;
        let up = self.layers[ci].group;
        if uid != 0 {
            for l in &mut self.layers {
                if l.group == Some(uid) {
                    l.group = up;
                }
            }
        }
    }

    /// Deja las colecciones en orden: lo que contiene cada una, justo debajo de ella (a cualquier profundidad), sin ciclos y sin
    /// referencias a colecciones que no existen. Devuelve dónde queda cada capa (índice antiguo → nuevo).
    pub fn normalize_groups(&mut self) -> Vec<usize> {
        let n = self.layers.len();
        let mut by_uid: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
        for (i, l) in self.layers.iter().enumerate() {
            if l.kind == LayerKind::Collection && l.uid != 0 {
                by_uid.entry(l.uid).or_insert(i);
            }
        }
        for l in &mut self.layers {
            if l.group.map_or(false, |g| !by_uid.contains_key(&g)) {
                l.group = None;
            }
        }
        // Sin ciclos: una capa que se contiene a sí misma por el camino se suelta.
        for i in 0..n {
            let mut cur = i;
            for _ in 0..=n {
                match self.layers[cur].group.map(|g| by_uid[&g]) {
                    Some(p) if p == i => {
                        self.layers[i].group = None;
                        break;
                    }
                    Some(p) => cur = p,
                    None => break,
                }
            }
        }
        let mut children: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
        for j in 0..n {
            if let Some(p) = self.layers[j].group.map(|g| by_uid[&g]) {
                children.entry(p).or_default().push(j);
            }
        }
        fn visit(i: usize, children: &std::collections::HashMap<usize, Vec<usize>>, seen: &mut Vec<bool>, order: &mut Vec<usize>) {
            if std::mem::replace(&mut seen[i], true) {
                return;
            }
            order.push(i);
            for &c in children.get(&i).map(|v| v.as_slice()).unwrap_or(&[]) {
                visit(c, children, seen, order);
            }
        }
        let mut seen = vec![false; n];
        let mut order: Vec<usize> = Vec::with_capacity(n);
        for i in 0..n {
            if self.layers[i].group.is_none() {
                visit(i, &children, &mut seen, &mut order);
            }
        }
        for i in 0..n {
            if !seen[i] {
                self.layers[i].group = None;
                visit(i, &children, &mut seen, &mut order);
            }
        }
        if order.iter().enumerate().all(|(k, &i)| k == i) {
            return (0..n).collect();
        }
        let mut map = vec![0usize; n];
        for (new, &old) in order.iter().enumerate() {
            map[old] = new;
        }
        let old_layers = std::mem::take(&mut self.layers);
        self.layers = order.iter().map(|&i| old_layers[i].clone()).collect();
        map
    }
    // ---------- Precomposiciones ----------

    /// La composición guardada con ese id (no está si es una que se está editando ahora mismo).
    pub fn comp(&self, id: u64) -> Option<&Composition> {
        self.comps.iter().find(|c| c.id == id)
    }

    fn next_comp_id(&self) -> u64 {
        self.comps.iter().map(|c| c.id).chain(self.stack.iter().map(|l| l.comp_id)).max().unwrap_or(0) + 1
    }

    /// ¿Se está editando una precomposición (y no la composición principal)?
    pub fn in_comp(&self) -> bool {
        !self.stack.is_empty()
    }

    /// El camino hasta lo que se está editando: «Escena» y cada precomposición abierta.
    pub fn comp_path(&self) -> Vec<String> {
        let mut v = vec!["Escena".to_string()];
        for lv in &self.stack {
            v.push(self.comp(lv.comp_id).map_or_else(|| self.open_comp_name(lv.comp_id), |c| c.name.clone()));
        }
        v
    }

    /// El nombre de una composición abierta: su capa en la composición de fuera.
    fn open_comp_name(&self, id: u64) -> String {
        for (k, lv) in self.stack.iter().enumerate() {
            if let Some(l) = lv.layers.iter().find(|l| l.precomp == Some(id)) {
                let _ = k;
                return l.name.clone();
            }
        }
        for l in &self.layers {
            if l.precomp == Some(id) {
                return l.name.clone();
            }
        }
        "Precomposición".into()
    }

    /// Entra a editar la precomposición de la capa li: sus capas pasan a ser ``layers`` y las de fuera esperan en la pila.
    /// ``cl`` y ``frame`` son lo que había elegido fuera, para volver a ello. Devuelve false si la capa no es una
    /// precomposición que se pueda abrir.
    pub fn enter_comp(&mut self, li: usize, cl: usize, frame: u32) -> bool {
        let Some(id) = self.layers.get(li).filter(|l| l.kind == LayerKind::Precomp).and_then(|l| l.precomp) else { return false };
        self.enter_comp_id(id, cl, frame)
    }

    /// Entra a editar la composición con ese id (una precomposición o la de un plano del storyboard).
    pub fn enter_comp_id(&mut self, id: u64, cl: usize, frame: u32) -> bool {
        let Some(ci) = self.comps.iter().position(|c| c.id == id) else { return false };
        if self.stack.iter().any(|l| l.comp_id == id) {
            return false;
        }
        let inner = std::mem::take(&mut self.comps[ci].layers);
        let len = self.comps[ci].length.max(1);
        let outer = std::mem::replace(&mut self.layers, inner);
        self.stack.push(Level { comp_id: id, layers: outer, length: self.length, cl, frame });
        self.length = len;
        if self.layers.is_empty() {
            self.layers.push(Layer::new("Capa 1"));
        }
        true
    }

    /// Sale de la precomposición que se edita: lo hecho dentro se guarda en su composición y vuelven las capas de fuera.
    /// Devuelve la capa y el cuadro que había elegidos fuera.
    pub fn exit_comp(&mut self) -> Option<(usize, u32)> {
        let lv = self.stack.pop()?;
        // Al salir de la composición de un plano, su aspecto (miniatura y animatic) se recalcula con lo que se dibujó dentro.
        if self.comps.iter().any(|c| c.id == lv.comp_id && c.panel) {
            let d = self.panel_look();
            if let Some(p) = self.storyboard.iter_mut().find(|p| p.comp == Some(lv.comp_id)) {
                p.drawing = Arc::new(d);
            }
        }
        let inner = std::mem::replace(&mut self.layers, lv.layers);
        let mut new_length = None;
        if let Some(c) = self.comps.iter_mut().find(|c| c.id == lv.comp_id) {
            c.layers = inner;
            if c.panel && c.length != self.length {
                new_length = Some(self.length);
            }
            c.length = self.length;
        }
        self.length = lv.length;
        // Cambiar la duración desde dentro del plano cambia también su barra en el animatic.
        if let Some(frames) = new_length {
            if let Some(i) = self.storyboard.iter().position(|p| p.comp == Some(lv.comp_id)) {
                self.set_panel_duration(i, frames);
            }
        }
        Some((lv.cl, lv.frame))
    }

    // ---------- Planos del storyboard como composiciones ----------

    /// El aspecto del plano que se está editando, para su miniatura: los trazos aplanados o, si tiene capas de mapa de bits, la
    /// composición entera ya dibujada (con los píxeles).
    fn panel_look(&self) -> Drawing {
        let has_bitmap = self.layers.iter().any(|l| l.kind == LayerKind::Bitmap && l.visible && l.drawing_at(0).map_or(false, |d| d.raster.as_ref().map_or(false, |r| !r.is_blank())));
        if has_bitmap {
            if let Some(pm) = crate::render::render_scene_opts(self, 0, 1.0, true) {
                return Drawing { share: 0, strokes: Vec::new(), raster: Some(Arc::new(crate::raster::Raster::from_pixmap(pm))) };
            }
        }
        self.flatten(0)
    }

    /// La composición del plano `i`; si aún no la tiene, la crea con una capa «Dibujo» que contiene lo que ya había dibujado.
    pub fn ensure_panel_comp(&mut self, i: usize) -> Option<u64> {
        let p = self.storyboard.get(i)?;
        if let Some(id) = p.comp {
            if self.comps.iter().any(|c| c.id == id) {
                return Some(id);
            }
        }
        let id = self.next_comp_id();
        let mut l = Layer::new("Dibujo");
        l.keys.insert(0, p.drawing.clone());
        let length = ((p.dur * self.fps as f32).round() as u32).max(1);
        let name = p.title.clone();
        self.comps.push(Composition { id, name, layers: vec![l], length, panel: true });
        self.storyboard[i].comp = Some(id);
        Some(id)
    }

    /// Entra a editar el plano `i`: sus capas pasan a ser las del proyecto. Devuelve false si ya está abierto.
    pub fn open_panel(&mut self, i: usize, cl: usize, frame: u32) -> bool {
        match self.ensure_panel_comp(i) {
            Some(id) => self.enter_comp_id(id, cl, frame),
            None => false,
        }
    }

    #[cfg(test)]
    /// Duplica el plano `i` con una copia propia de su composición. Devuelve el índice de la copia.
    /// Corta la capa `li` en el cuadro `at`: la capa se queda con lo anterior (hasta `at - 1`) y una copia, encima, con lo que
    /// sigue (desde `at`). En un audio, la segunda parte sigue sonando desde el mismo punto del archivo. Devuelve el sitio de la
    /// segunda parte, o `None` si el cuadro no está dentro de la barra (o es una colección). Si la capa está enlazada, se cortan
    /// las dos.
    pub fn split_layer(&mut self, li: usize, at: u32) -> Option<usize> {
        self.split_layers(&[li], at).into_iter().find(|&(from, _)| from == li).map(|(_, second)| second)
    }

    /// Corta en `at` las capas `targets` y sus parejas enlazadas (cada una una sola vez). Las segundas mitades de una pareja quedan
    /// enlazadas entre sí. Devuelve, por cada capa cortada y de arriba abajo, dónde estaba y dónde quedó su segunda mitad.
    pub fn split_layers(&mut self, targets: &[usize], at: u32) -> Vec<(usize, usize)> {
        let len = self.length;
        let mut all: Vec<usize> = targets.to_vec();
        all.extend(targets.iter().filter_map(|&li| self.linked(li)));
        all.sort_unstable();
        all.dedup();
        all.retain(|&li| !self.link_blocked(li) && self.layers.get(li).map_or(false, |l| l.kind != LayerKind::Collection && at > l.in_f && at <= l.out_frame(len)));
        // De abajo arriba: cortar una no mueve las que quedan por cortar.
        for &li in all.iter().rev() {
            self.split_one(li, at);
        }
        let done: Vec<(usize, usize)> = all.iter().enumerate().map(|(k, &li)| (li, li + k)).collect();
        let mut links: Vec<(u64, u64, usize)> = Vec::new();
        let mut next = self.next_link();
        for &(_, second) in &done {
            let Some(old) = self.layers[second].link else { continue };
            match links.iter_mut().find(|x| x.0 == old) {
                Some(x) => x.2 += 1,
                None => {
                    links.push((old, next, 1));
                    next += 1;
                }
            }
        }
        for &(_, second) in &done {
            let l = &mut self.layers[second];
            l.link = l.link.and_then(|old| links.iter().find(|x| x.0 == old && x.2 > 1).map(|x| x.1));
        }
        done
    }

    fn split_one(&mut self, li: usize, at: u32) {
        let fps = self.fps.max(1);
        let in_f = self.layers[li].in_f;
        let mut second = self.layers[li].clone();
        second.uid = 0;
        second.in_f = at;
        if let Some(a) = second.audio.as_mut() {
            a.offset += (at - in_f) as f32 / fps as f32;
        }
        if let Some(v) = second.video.as_mut() {
            v.start = v.frame_after(at - in_f, fps);
        }
        self.layers[li].out_f = Some(at - 1);
        self.layers.insert(li, second);
    }

    // ---------- Capas enlazadas (un video y su sonido) ----------

    /// La pareja de la capa `li` en esta composición, si la tiene.
    pub fn linked(&self, li: usize) -> Option<usize> {
        partner(&self.layers, li)
    }

    /// ¿La pareja impide editar la barra? (Basta con que una de las dos esté bloqueada.)
    pub fn link_blocked(&self, li: usize) -> bool {
        self.linked(li).map_or(false, |j| self.layers[li].locked || self.layers[j].locked)
    }

    /// Separa la capa `li` de su pareja. Devuelve si estaba enlazada.
    pub fn unlink(&mut self, li: usize) -> bool {
        if let Some(j) = self.linked(li) {
            self.layers[j].link = None;
        }
        self.layers.get_mut(li).map_or(false, |l| l.link.take().is_some())
    }

    /// Un identificador de enlace que no use ninguna capa del proyecto.
    fn next_link(&self) -> u64 {
        let comps = self.comps.iter().flat_map(|c| c.layers.iter());
        let outside = self.stack.iter().flat_map(|l| l.layers.iter());
        self.layers.iter().chain(comps).chain(outside).filter_map(|l| l.link).max().unwrap_or(0) + 1
    }

    /// Recorta el principio de la capa (y de su pareja) para que empiece en `new_in`. `false` si la pareja está bloqueada.
    pub fn trim_layer_in(&mut self, li: usize, new_in: u32) -> bool {
        if self.link_blocked(li) || li >= self.layers.len() {
            return false;
        }
        let (len, fps) = (self.length, self.fps.max(1));
        // En una pareja manda el video: su recorte va por cuadros y el sonido lo sigue.
        let main = video_side(&self.layers, li);
        self.layers[main].trim_in(new_in, len, fps as f32);
        self.layers[main].clamp_video_out(fps);
        mirror_video(&mut self.layers, main);
        true
    }

    /// Cambia la salida de la capa (y de su pareja); `None` = hasta el final. Un video no pasa de su último cuadro.
    pub fn trim_layer_out(&mut self, li: usize, out: Option<u32>) -> bool {
        if self.link_blocked(li) || li >= self.layers.len() {
            return false;
        }
        let fps = self.fps.max(1);
        let main = video_side(&self.layers, li);
        let l = &mut self.layers[main];
        l.out_f = out.map(|o| o.max(l.in_f));
        l.clamp_video_out(fps);
        mirror_video(&mut self.layers, main);
        true
    }

    /// Mueve la capa entera (y su pareja) `d` cuadros. Devuelve lo que se movió, o `None` si la pareja está bloqueada.
    pub fn shift_layer(&mut self, li: usize, d: i32) -> Option<i32> {
        if self.link_blocked(li) || li >= self.layers.len() {
            return None;
        }
        let Some(j) = self.linked(li) else { return Some(self.layers[li].shift_time(d)) };
        // Ninguna de las dos puede pasar del primer cuadro: se mueven lo mismo.
        let d = d.max(-(self.layers[li].first_used_frame() as i32)).max(-(self.layers[j].first_used_frame() as i32));
        self.layers[j].shift_time(d);
        Some(self.layers[li].shift_time(d))
    }

    /// Mueve juntas en el tiempo las capas `sel` (y sus parejas enlazadas): todas lo mismo, sin que ninguna pase del primer
    /// cuadro. Las bloqueadas se quedan. Devuelve cuánto se movieron y si alguna se quedó por estar bloqueada.
    pub fn shift_layers(&mut self, sel: &[usize], d: i32) -> (i32, bool) {
        let mut set = std::collections::BTreeSet::new();
        let mut skipped = false;
        for &li in sel.iter().filter(|&&i| i < self.layers.len()) {
            if self.layers[li].locked || self.link_blocked(li) {
                skipped = true;
                continue;
            }
            set.insert(li);
            set.extend(self.linked(li));
        }
        let Some(room) = set.iter().map(|&i| self.layers[i].first_used_frame()).min() else { return (0, skipped) };
        let d = d.max(-(room as i32));
        for i in set {
            self.layers[i].shift_time(d);
        }
        (d, skipped)
    }

    /// Las huellas de video que usa el proyecto, en cualquiera de sus composiciones.
    pub fn video_keys(&self) -> std::collections::HashSet<String> {
        let comps = self.comps.iter().flat_map(|c| c.layers.iter());
        let outside = self.stack.iter().flat_map(|l| l.layers.iter());
        self.layers
            .iter()
            .chain(comps)
            .chain(outside)
            .flat_map(|l| [l.video.as_ref().map(|v| v.key.clone()), l.audio.as_ref().and_then(|a| a.video_key.clone())])
            .flatten()
            .collect()
    }

    /// Cambia en todo el proyecto el video de huella `old` por `new` (otro sitio u otro archivo). Cada capa conserva su nombre,
    /// su barra y su recorte en lo que quepa. Si el nuevo no tiene sonido, las capas de sonido se quedan vacías y sin enlace;
    /// si lo tiene y el anterior no, se le añade su capa. Devuelve dónde quedaron las añadidas en la composición abierta.
    pub fn relink_video(&mut self, old: &str, new: &VideoRef) -> Vec<usize> {
        let fps = self.fps.max(1);
        let mut link = self.next_link();
        let added = relink_in(&mut self.layers, old, new, fps, &mut link);
        for c in &mut self.comps {
            relink_in(&mut c.layers, old, new, fps, &mut link);
        }
        for level in &mut self.stack {
            relink_in(&mut level.layers, old, new, fps, &mut link);
        }
        added
    }

    /// Los videos de los que sale algo del proyecto, una vez cada huella: nombre de la capa, huella y cómo rehacer su caché. Las
    /// capas de video van primero; después, los sonidos cuyo video ya no está (sin `source` no hay forma de rehacerlos).
    pub fn video_sources(&self) -> Vec<(String, String, Option<VideoRef>)> {
        let comps = self.comps.iter().flat_map(|c| c.layers.iter());
        let outside = self.stack.iter().flat_map(|l| l.layers.iter());
        let layers: Vec<&Layer> = self.layers.iter().chain(comps).chain(outside).collect();
        let videos = layers.iter().filter_map(|l| l.video.as_ref().map(|v| (l.name.clone(), v.key.clone(), Some(v.clone()))));
        let sounds = layers.iter().filter_map(|l| l.audio.as_ref().and_then(|a| Some((l.name.clone(), a.video_key.clone()?, a.video_ref()))));
        let mut seen = std::collections::HashSet::new();
        videos.chain(sounds).filter(|x| seen.insert(x.1.clone())).collect()
    }

    /// Anota en los sonidos de video lo necesario para rehacerlos, tomado de su capa de video (proyectos que no lo traían).
    pub fn fill_sound_sources(&mut self) {
        let sources: std::collections::HashMap<String, VideoSource> = self
            .video_sources()
            .into_iter()
            .filter_map(|(_, key, v)| v.map(|v| (key, VideoSource { per_frame: v.per_frame, rate: v.rate, base_fps: v.base_fps })))
            .collect();
        let comps = self.comps.iter_mut().flat_map(|c| c.layers.iter_mut());
        let outside = self.stack.iter_mut().flat_map(|l| l.layers.iter_mut());
        for a in self.layers.iter_mut().chain(comps).chain(outside).filter_map(|l| l.audio.as_mut()) {
            if a.source.is_none() {
                a.source = a.video_key.as_ref().and_then(|k| sources.get(k)).copied();
            }
        }
    }

    /// Pone un video importado como capa de video en `li` y, si tiene sonido, su capa de audio justo debajo, las dos desde el
    /// cuadro `at` y con la misma duración. El proyecto se alarga si hace falta. Devuelve el sitio de la capa de video.
    pub fn insert_video(&mut self, li: usize, at: u32, video: VideoRef) -> usize {
        let li = li.min(self.layers.len());
        let mut l = Layer::new(video.name.clone());
        l.kind = LayerKind::Video;
        l.in_f = at;
        let span = video.span(self.fps);
        let out = at.saturating_add(span - 1);
        l.out_f = Some(out);
        l.link = video.audio.then(|| self.next_link());
        let sound = video.audio.then(|| sound_layer(&l, &video));
        l.video = Some(video);
        self.layers.insert(li, l);
        if let Some(a) = sound {
            self.layers.insert(li + 1, a);
        }
        self.length = self.length.max(out.saturating_add(1)).min(100_000);
        li
    }

    pub fn duplicate_panel(&mut self, i: usize) -> Option<usize> {
        let id = self.ensure_panel_comp(i)?;
        if self.stack.iter().any(|l| l.comp_id == id) {
            return None;
        }
        let mut c = self.comps.iter().find(|c| c.id == id)?.clone();
        c.id = self.next_comp_id();
        let mut p = self.storyboard[i].clone();
        p.title = format!("{} copia", p.title);
        p.num.clear(); // la copia toma el número de orden: dos planos no se llaman igual
        c.name = p.title.clone();
        p.comp = Some(c.id);
        self.comps.push(c);
        self.storyboard.insert(i + 1, p);
        Some(i + 1)
    }

    /// Duplica los planos `sel` (cada copia queda detrás de su original) y devuelve dónde están las copias.
    pub fn duplicate_panels(&mut self, sel: &[usize]) -> Vec<usize> {
        let mut made = Vec::new();
        for &i in sel {
            // Cada copia anterior corrió un lugar a los que venían detrás.
            if let Some(j) = self.duplicate_panel(i + made.len()) {
                made.push(j);
            }
        }
        made
    }

    /// Quita los planos `sel` (de menor a mayor). Devuelve false si no quitó ninguno.
    pub fn remove_panels(&mut self, sel: &[usize]) -> bool {
        let mut any = false;
        for &i in sel.iter().rev() {
            any |= self.remove_panel(i);
        }
        any
    }

    /// Junta los planos `sel` (de menor a mayor) delante del que hoy está en `at` y devuelve sus posiciones nuevas.
    pub fn move_panels(&mut self, sel: &[usize], at: usize) -> Vec<usize> {
        let sel: Vec<usize> = sel.iter().copied().filter(|&i| i < self.storyboard.len()).collect();
        let at = at.min(self.storyboard.len()) - sel.iter().filter(|&&i| i < at).count();
        let mut moved: Vec<Panel> = sel.iter().rev().map(|&i| self.storyboard.remove(i)).collect();
        moved.reverse();
        let n = moved.len();
        self.storyboard.splice(at..at, moved);
        (at..at + n).collect()
    }

    /// Corre cada plano de `sel` un lugar (atrás o adelante) sin saltar sobre otro elegido. Devuelve las posiciones nuevas.
    pub fn step_panels(&mut self, sel: &[usize], forward: bool) -> Vec<usize> {
        let n = self.storyboard.len();
        let mut now: Vec<usize> = sel.to_vec();
        let order: Vec<usize> = if forward { (0..now.len()).rev().collect() } else { (0..now.len()).collect() };
        for k in order {
            let i = now[k];
            let j = if forward { i + 1 } else { i.wrapping_sub(1) };
            if i < n && j < n && !now.contains(&j) {
                self.storyboard.swap(i, j);
                now[k] = j;
            }
        }
        now
    }

    /// Lo que cambió en el plano `from` respecto de `before` (duración, textos, transición, cámara y escena) se copia a `to`.
    /// El título y el número de cada plano no se tocan.
    pub fn spread_panel_changes(&mut self, from: usize, before: &Panel, to: &[usize]) {
        let Some(new) = self.storyboard.get(from).cloned() else { return };
        macro_rules! copy {
            ($p:ident, $f:ident) => {
                if new.$f != before.$f {
                    $p.$f = new.$f.clone();
                }
            };
        }
        for &i in to.iter().filter(|&&i| i != from) {
            let Some(p) = self.storyboard.get_mut(i) else { continue };
            copy!(p, dur);
            copy!(p, action);
            copy!(p, dialogue);
            copy!(p, camera);
            copy!(p, trans);
            copy!(p, notes);
            copy!(p, scene);
            copy!(p, cam);
        }
    }

    /// Numera los planos de `step` en `step` (10, 20, 30…, para poder intercalar) o de uno en uno; la escena no se toca.
    pub fn renumber_panels(&mut self, step: u32) {
        for (i, p) in self.storyboard.iter_mut().enumerate() {
            p.num = ((i as u32 + 1) * step.max(1)).to_string();
        }
    }

    /// Quita el plano `i` y su composición. Devuelve false si no existe o está abierto.
    pub fn remove_panel(&mut self, i: usize) -> bool {
        let Some(p) = self.storyboard.get(i) else { return false };
        if let Some(id) = p.comp {
            if self.stack.iter().any(|l| l.comp_id == id) {
                return false;
            }
            self.comps.retain(|c| c.id != id);
        }
        self.storyboard.remove(i);
        true
    }

    /// Pone un dibujo como todo el contenido del plano `i` (su composición queda con una sola capa «Dibujo»).
    pub fn set_panel_drawing(&mut self, i: usize, d: Drawing) {
        let Some(p) = self.storyboard.get_mut(i) else { return };
        p.drawing = Arc::new(d);
        let (drawing, comp) = (p.drawing.clone(), p.comp);
        if let Some(c) = comp.and_then(|id| self.comps.iter_mut().find(|c| c.id == id && !c.layers.is_empty())) {
            let mut l = Layer::new("Dibujo");
            l.keys.insert(0, drawing);
            c.layers = vec![l];
        }
    }

    /// Las capas-clip del animatic con la composición viva de cada plano: se crean las que falten y se ajusta su duración para que
    /// cubra el plano y el fundido que lo precede (la barra del clip empieza antes cuando entra con fundido).
    pub fn build_animatic(&mut self) -> crate::animatic::Built {
        let fps = self.fps.max(1);
        for i in 0..self.storyboard.len() {
            self.ensure_panel_comp(i);
            let frames = crate::animatic::panel_frames(&self.storyboard[i], fps) + crate::animatic::fade_frames(fps);
            if let Some(id) = self.storyboard[i].comp {
                if let Some(c) = self.comps.iter_mut().find(|c| c.id == id && !c.layers.is_empty()) {
                    c.length = frames;
                }
            }
        }
        crate::animatic::build_sized(&self.storyboard, fps, self.width as f32)
    }

    /// La composición donde está la barra del plano `i` (`None`: la que está abierta) y la posición de esa barra.
    fn panel_clip(&self, i: usize) -> Option<(Option<u64>, usize)> {
        let id = self.storyboard.get(i)?.comp?;
        let at = |ls: &[Layer]| ls.iter().position(|l| l.kind == LayerKind::Precomp && l.precomp == Some(id));
        if let Some(li) = at(&self.layers) {
            return Some((None, li));
        }
        self.comps.iter().filter(|c| c.name == crate::animatic::NAME).find_map(|c| at(&c.layers).map(|li| (Some(c.id), li)))
    }

    /// Lo que la entrada de la barra del plano `i` se adelanta por su transición.
    fn panel_overlap(&self, i: usize) -> u32 {
        use crate::animatic::{fade_frames, kind, Trans};
        let solapa = i > 0 && matches!(kind(&self.storyboard[i].trans), Trans::Fade | Trans::Slide | Trans::Push);
        if solapa { fade_frames(self.fps.max(1)) } else { 0 }
    }

    /// Dónde empieza el plano `i` en el animatic y cuántos cuadros dura según su barra.
    pub fn panel_clip_frames(&self, i: usize) -> Option<(u32, u32)> {
        let (comp, li) = self.panel_clip(i)?;
        let (layers, length) = match comp.and_then(|id| self.comp(id)) {
            Some(c) => (&c.layers, c.length),
            None => (&self.layers, self.length),
        };
        let l = &layers[li];
        let total = (l.out_frame(length) + 1).saturating_sub(l.in_f).max(1);
        let over = self.panel_overlap(i).min(total - 1);
        Some((l.in_f + over, total - over))
    }

    /// Guarda en el storyboard lo que dura ahora la barra `li`, si es la de un plano.
    pub fn sync_panel_from_clip(&mut self, li: usize) {
        let Some(id) = self.layers.get(li).filter(|l| l.kind == LayerKind::Precomp).and_then(|l| l.precomp) else { return };
        let Some(i) = self.storyboard.iter().position(|p| p.comp == Some(id)) else { return };
        if let Some((_, frames)) = self.panel_clip_frames(i) {
            self.storyboard[i].dur = frames as f32 / self.fps.max(1) as f32;
        }
    }

    /// Cambia cuánto dura el plano `i`. Si tiene barra en el animatic, la alarga o acorta y corre lo que viene después
    /// (el audio se queda donde está).
    pub fn set_panel_duration(&mut self, i: usize, frames: u32) {
        let frames = frames.max(1);
        let fps = self.fps.max(1);
        let clip = self.panel_clip(i);
        let shown = self.panel_clip_frames(i);
        let Some(p) = self.storyboard.get_mut(i) else { return };
        p.dur = frames as f32 / fps as f32;
        let id = p.comp;
        if let Some(c) = self.comps.iter_mut().find(|c| Some(c.id) == id) {
            c.length = c.length.max(frames);
        }
        let (Some((comp, li)), Some((_, old))) = (clip, shown) else { return };
        let delta = frames as i32 - old as i32;
        if delta == 0 {
            return;
        }
        let (layers, length) = match comp {
            Some(cid) => match self.comps.iter_mut().find(|c| c.id == cid) {
                Some(c) => (&mut c.layers, &mut c.length),
                None => return,
            },
            None => (&mut self.layers, &mut self.length),
        };
        let start = layers[li].in_f;
        let end = (layers[li].out_frame(*length) as i64 + delta as i64).max(start as i64) as u32;
        for (k, l) in layers.iter_mut().enumerate() {
            let own_subtitle = l.kind == LayerKind::Text && l.text.as_ref().map_or(false, |t| id.is_some() && t.panel == id);
            if k == li || own_subtitle {
                l.out_f = Some(end.max(l.in_f));
            } else if l.kind != LayerKind::Audio && l.in_f > start {
                l.shift_time(delta);
            }
        }
        *length = (*length as i64 + delta as i64).max(end as i64 + 1) as u32;
    }

    /// ¿Hay una composición «Animatic» en la que se está trabajando (abierta, o como capa de la composición actual)?
    pub fn has_animatic(&self) -> bool {
        let named = |id: u64| self.comp(id).map_or(false, |c| c.name == crate::animatic::NAME);
        self.stack.last().map_or(false, |lv| named(lv.comp_id)) || self.layers.iter().any(|l| l.kind == LayerKind::Precomp && l.precomp.map_or(false, named))
    }

    /// Subtítulos del animatic: una capa de Texto por plano con «Diálogo», que dura todo el plano. Los que se editaron a mano
    /// (`edited`) se conservan y solo siguen al plano en el tiempo; el resto se vuelve a generar desde el «Diálogo».
    pub fn merge_subtitles(&self, old: &[Layer]) -> Vec<Layer> {
        let fps = self.fps.max(1);
        let mut out = Vec::new();
        let mut start = 0u32;
        for (i, pn) in self.storyboard.iter().enumerate() {
            let len = crate::animatic::panel_frames(pn, fps);
            let key = pn.comp.unwrap_or(u64::MAX - i as u64);
            let prev = old.iter().find(|l| l.kind == LayerKind::Text && l.text.as_ref().map_or(false, |t| t.panel == Some(key)));
            if let Some(l) = prev.filter(|l| l.text.as_ref().map_or(false, |t| t.edited)) {
                let mut k = l.clone();
                k.in_f = start;
                k.out_f = Some(start + len - 1);
                out.push(k);
            } else if !pn.dialogue.trim().is_empty() {
                let mut l = Layer::new(format!("Subtítulo {}", pn.label(i)));
                l.kind = LayerKind::Text;
                l.text = Some(TextParams { text: pn.dialogue.trim().to_string(), panel: Some(key), ..Default::default() });
                l.in_f = start;
                l.out_f = Some(start + len - 1);
                out.push(l);
            }
            start += len;
        }
        out
    }

    /// Rehace las capas del animatic con los planos tal como están ahora (duraciones, transiciones, cámara y orden), tanto si está
    /// abierto para editarlo como si es una capa de la composición actual. Devuelve false si no hay animatic que rehacer.
    pub fn refresh_animatic(&mut self) -> bool {
        if !self.has_animatic() {
            return false;
        }
        let built = self.build_animatic();
        let open = self.stack.last().map_or(false, |lv| self.comp(lv.comp_id).map_or(false, |c| c.name == crate::animatic::NAME));
        if open {
            let audio: Vec<Layer> = self.layers.iter().filter(|l| l.kind == LayerKind::Audio).cloned().collect();
            let mut tcs: Vec<Layer> = self.layers.iter().filter(|l| matches!(l.kind, LayerKind::TimeCode | LayerKind::Video) || (l.kind == LayerKind::Text && l.text.as_ref().map_or(true, |t| t.panel.is_none()))).cloned().collect();
            let subs = self.merge_subtitles(&self.layers);
            tcs.extend(subs);
            self.layers = tcs;
            self.layers.extend(built.layers);
            self.layers.extend(audio);
            self.length = built.length;
            true
        } else {
            self.set_animatic(built).is_some()
        }
    }

    /// Para exportar un storyboard sin haber pulsado «Crear animatic»: si la línea de tiempo no tiene nada que ver (solo
    /// audio o dibujos vacíos), monta los planos en esta copia; si no, saldría un video en blanco. Devuelve si lo hizo.
    pub fn mount_storyboard_for_export(&mut self) -> bool {
        let nothing_to_see = self.layers.iter().all(|l| match l.kind {
            LayerKind::Audio | LayerKind::Camera | LayerKind::Null | LayerKind::Light | LayerKind::Collection | LayerKind::TimeCode => true,
            LayerKind::Vector | LayerKind::Bitmap => l.keys.values().all(|d| d.is_empty()),
            _ => false,
        });
        if self.storyboard.is_empty() || self.has_animatic() || !nothing_to_see {
            return false;
        }
        let built = self.build_animatic();
        self.length = self.length.max(built.length);
        self.set_animatic(built).is_some()
    }

    /// El proyecto tal como se guarda y se exporta: la composición principal, aunque se esté editando una precomposición.
    pub fn root_clone(&self) -> Project {
        let mut p = self.clone();
        while p.exit_comp().is_some() {}
        p
    }

    /// Pone el animatic en el proyecto: la composición «Animatic» con las capas-clip dadas (se actualiza si ya existía, en vez de duplicarla) y su capa de precomposición arriba del todo. Devuelve el índice de esa capa, o `None` si la composición está abierta ahora mismo.
    pub fn set_animatic(&mut self, built: crate::animatic::Built) -> Option<usize> {
        let existing = self.layers.iter().position(|l| l.kind == LayerKind::Precomp && l.precomp.and_then(|id| self.comp(id)).map_or(false, |c| c.name == crate::animatic::NAME));
        if let Some(i) = existing {
            let id = self.layers[i].precomp?;
            if self.stack.iter().any(|lv| lv.comp_id == id) {
                return None;
            }
            let subs = self.merge_subtitles(&self.comp(id)?.layers);
            let c = self.comps.iter_mut().find(|c| c.id == id)?;
            // Los audios que se pusieron en el animatic se conservan al rehacer los clips.
            let audio: Vec<Layer> = c.layers.iter().filter(|l| l.kind == LayerKind::Audio).cloned().collect();
            let mut tcs: Vec<Layer> = c.layers.iter().filter(|l| matches!(l.kind, LayerKind::TimeCode | LayerKind::Video) || (l.kind == LayerKind::Text && l.text.as_ref().map_or(true, |t| t.panel.is_none()))).cloned().collect();
            tcs.extend(subs);
            c.layers = tcs;
            c.layers.extend(built.layers);
            c.layers.extend(audio);
            c.length = built.length;
            return Some(i);
        }
        if self.stack.iter().any(|lv| self.comp(lv.comp_id).map_or(false, |c| c.name == crate::animatic::NAME)) {
            return None;
        }
        let id = self.next_comp_id();
        // Un animatic nuevo trae su capa Time Code, arriba de todo.
        let mut layers = built.layers;
        let mut subs = self.merge_subtitles(&[]);
        subs.reverse();
        for s in subs {
            layers.insert(0, s);
        }
        let mut tc = Layer::new("Time Code");
        tc.kind = LayerKind::TimeCode;
        tc.tc = Some(TimeCodeParams::default());
        layers.insert(0, tc);
        self.comps.push(Composition { id, name: crate::animatic::NAME.into(), layers, length: built.length, panel: false });
        let mut pl = Layer::new(crate::animatic::NAME);
        pl.kind = LayerKind::Precomp;
        pl.precomp = Some(id);
        pl.uid = self.next_uid();
        self.layers.insert(0, pl);
        self.normalize_groups();
        Some(0)
    }

    /// Convierte las capas elegidas (o una colección con su contenido) en una precomposición nueva, en el sitio de la de más
    /// arriba y con el mismo aspecto que antes. Devuelve el índice de la capa de precomposición, o ``None`` si hay una cámara.
    pub fn precompose(&mut self, idx: &[usize]) -> Option<usize> {
        let n = self.layers.len();
        let mut sel: Vec<usize> = idx.iter().copied().filter(|&i| i < n).collect();
        sel.sort_unstable();
        sel.dedup();
        if sel.is_empty() || sel.iter().any(|&i| self.layers[i].kind == LayerKind::Camera) {
            return None;
        }
        let roots: Vec<usize> = sel.iter().copied().filter(|&i| !self.ancestors(i).iter().any(|a| sel.contains(a))).collect();
        let first = roots[0];
        let id = self.next_comp_id();
        let name = format!("Precomp {}", self.comps.iter().filter(|c| !c.panel).count() + self.stack.len() + 1);
        let group = self.collection_of(first).map(|ci| self.layers[ci].uid);
        let mut trees: Vec<Vec<Layer>> = Vec::new();
        for &r in roots.iter().rev() {
            let len = self.subtree_len(r);
            trees.push(self.layers.drain(r..r + len).collect());
        }
        trees.reverse();
        for t in &mut trees {
            t[0].group = None; // ya no está en la colección de fuera
        }
        let mut inner: Vec<Layer> = trees.into_iter().flatten().collect();
        // Los vínculos que cruzan el límite de la composición se sueltan en los dos sentidos.
        let moved: std::collections::HashSet<u64> = inner.iter().filter(|l| l.uid != 0).map(|l| l.uid).collect();
        for l in &mut inner {
            if l.parent.map_or(false, |p| !moved.contains(&p)) {
                l.parent = None;
            }
        }
        for l in &mut self.layers {
            if l.parent.map_or(false, |p| moved.contains(&p)) {
                l.parent = None;
            }
        }
        self.comps.push(Composition { id, name: name.clone(), layers: inner, length: self.length, panel: false });
        let mut pl = Layer::new(name);
        pl.kind = LayerKind::Precomp;
        pl.precomp = Some(id);
        pl.group = group;
        pl.uid = self.next_uid();
        self.layers.insert(first, pl);
        let map = self.normalize_groups();
        Some(map[first])
    }

    /// Deshace la precomposición de la capa li: sus capas vuelven a la composición de fuera, en su sitio y en su tiempo (se
    /// pierden los ajustes propios de la capa de precomposición, como su opacidad o su fusión). Devuelve el índice de la primera.
    pub fn unprecompose(&mut self, li: usize) -> Option<usize> {
        let l = self.layers.get(li).filter(|l| l.kind == LayerKind::Precomp)?;
        let id = l.precomp?;
        let (group, shift) = (l.group, l.in_f as i32);
        let comp = self.comps.iter().find(|c| c.id == id)?.clone();
        if self.stack.iter().any(|lv| lv.comp_id == id) {
            return None;
        }
        // La composición se borra si ninguna otra capa la usa (una precomposición duplicada la comparte).
        let shared = self.layers.iter().enumerate().any(|(i, o)| i != li && o.precomp == Some(id)) || self.comps.iter().any(|c| c.layers.iter().any(|o| o.precomp == Some(id)));
        if !shared {
            self.comps.retain(|c| c.id != id);
        }
        // Los identificadores de las capas de dentro no pueden chocar con los de fuera.
        let mut base = self.next_uid();
        let mut remap: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        let mut inner = comp.layers;
        for l in &mut inner {
            if l.uid != 0 {
                remap.insert(l.uid, base);
                l.uid = base;
                base += 1;
            }
        }
        for l in &mut inner {
            l.group = l.group.and_then(|g| remap.get(&g).copied());
            l.parent = l.parent.and_then(|p| remap.get(&p).copied());
            l.shift_time(shift);
        }
        for l in &mut inner {
            if l.group.is_none() {
                l.group = group;
            }
        }
        self.layers.remove(li);
        for (k, l) in inner.into_iter().enumerate() {
            self.layers.insert(li + k, l);
        }
        let map = self.normalize_groups();
        Some(map[li])
    }

    /// Dibujo con todo lo visible en el fotograma `f` (para los planos del StoryBoard).
    pub fn flatten(&self, f: u32) -> Drawing {
        let (w, h) = (self.width as f32, self.height as f32);
        let mut out = Drawing::default();
        let any_solo = self.layers.iter().any(|l| l.solo);
        for (li, l) in self.layers.iter().enumerate().rev() {
            if !self.shows(li, f, any_solo) {
                continue;
            }
            let t = self.effective_at(li, f);
            if let Some(d) = l.drawing_at(f) {
                for s in &d.strokes {
                    let mut s = s.clone();
                    if !t.is_identity() {
                        for p in &mut s.points {
                            *p = t.apply(w, h, *p);
                        }
                        s.width *= t.s.abs();
                    }
                    out.strokes.push(s);
                }
            }
        }
        out
    }

    /// Proyecto de ejemplo (ver demo.rs): una pelota que rebota en bucle, un sol que va y viene y un paisaje con paralaje.
    pub fn demo() -> Self {
        crate::demo::build()
    }

    /// Repara valores imposibles tras abrir un archivo.
    pub fn sanitize(&mut self) {
        crate::presets::sanitize(&mut self.brush_presets, &mut self.brush_images);
        crate::presets::sanitize_state(&mut self.brush_state, &self.brush_images);
        self.width = self.width.clamp(16, 8192);
        self.height = self.height.clamp(16, 8192);
        self.fps = self.fps.clamp(1, 120);
        self.length = self.length.clamp(1, 100_000);
        if self.layers.is_empty() {
            self.layers.push(Layer::new("Capa 1"));
        }
        for l in &mut self.layers {
            l.opacity = l.opacity.clamp(0.0, 1.0);
            // Fotogramas imposibles (archivo dañado) se descartan.
            l.keys.retain(|k, _| *k < 1_000_000);
            if !l.opacity.is_finite() {
                l.opacity = 1.0;
            }
            for d in l.keys.values_mut() {
                let d = Arc::make_mut(d);
                d.strokes.retain(|s| !s.points.is_empty() && s.points.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
                for s in &mut d.strokes {
                    if !s.width.is_finite() {
                        s.width = 1.0;
                    }
                    s.width = s.width.clamp(0.1, 500.0);
                s.fix_attrs();
                }
            }
        }
        if self.palette.is_empty() {
            self.palette = default_palette();
        }
        // Proyectos anteriores: su paleta suelta pasa a ser la paleta «Mis colores».
        if self.palettes.is_empty() {
            self.palettes = default_palettes();
            let mine: Vec<Swatch> = self
                .palette
                .iter()
                .enumerate()
                .map(|(i, c)| Swatch { name: format!("Color {}", i + 1), color: *c })
                .collect();
            self.palettes.push(NamedPalette { name: "Mis colores".into(), colors: mine });
        }
        let cut = |s: &mut String| {
            if s.chars().count() > 120 {
                *s = s.chars().take(120).collect();
            }
        };
        for p in &mut self.palettes {
            cut(&mut p.name);
            for s in &mut p.colors {
                cut(&mut s.name);
            }
        }
        for l in &mut self.layers {
            l.migrate_legacy();
            l.tracks.sanitize();
            l.sanitize_media(self.fps);
        }
        self.fix_links();
        self.normalize_groups();
        // Las composiciones de las precomposiciones se reparan igual que la principal.
        for ci in 0..self.comps.len() {
            self.comps[ci].length = self.comps[ci].length.clamp(1, 100_000);
            for l in &mut self.comps[ci].layers {
                l.opacity = if l.opacity.is_finite() { l.opacity.clamp(0.0, 1.0) } else { 1.0 };
                l.keys.retain(|k, _| *k < 1_000_000);
                l.migrate_legacy();
                l.tracks.sanitize();
                l.sanitize_media(self.fps);
            }
            std::mem::swap(&mut self.layers, &mut self.comps[ci].layers);
            self.fix_links();
            self.normalize_groups();
            std::mem::swap(&mut self.layers, &mut self.comps[ci].layers);
        }
        let ids: std::collections::HashSet<u64> = self.comps.iter().map(|c| c.id).collect();
        for pn in &mut self.storyboard {
            if pn.comp.map_or(false, |id| !ids.contains(&id)) {
                pn.comp = None;
            }
            if !pn.dur.is_finite() {
                pn.dur = 2.0;
            }
            pn.dur = pn.dur.clamp(0.1, 3600.0);
        }
        // Los dibujos reutilizados vuelven a ser uno solo (lo de arriba y la lectura del archivo los separan).
        for l in self.layers.iter_mut().chain(self.comps.iter_mut().flat_map(|c| c.layers.iter_mut())) {
            l.relink();
        }
        if let Some((a, b)) = self.range {
            let b = b.min(self.length - 1);
            self.range = if a <= b { Some((a, b)) } else { None };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposure_and_frames() {
        let mut l = Layer::new("a");
        l.keys.insert(0, Arc::default());
        l.keys.insert(4, Arc::default());
        assert_eq!(l.key_at_or_before(3), Some(0));
        l.insert_frame(2);
        assert!(l.keys.contains_key(&5));
        l.remove_frame(2);
        assert!(l.keys.contains_key(&4));
    }

    #[test]
    fn undo_snapshots_share_drawings() {
        let p = Project::demo();
        let mut q = p.clone();
        let a = &p.layers[0].keys[&0];
        assert!(Arc::ptr_eq(a, &q.layers[0].keys[&0]));
        q.layers[0].drawing_at_mut(0).unwrap().strokes.clear();
        // Cambiar la copia no toca el original.
        assert!(!p.layers[0].keys[&0].strokes.is_empty());
    }

    #[test]
    fn save_format_roundtrip_and_repair() {
        let p = Project::demo();
        let json = serde_json::to_string(&p).unwrap();
        let mut back: Project = serde_json::from_str(&json).unwrap();
        back.sanitize();
        assert_eq!(back.layers.len(), p.layers.len());
        assert_eq!(back.layers[0].keys.len(), p.layers[0].keys.len());
        // Un archivo dañado se repara al abrirlo.
        let mut bad = p.clone();
        bad.fps = 0;
        bad.length = 0;
        bad.layers.clear();
        bad.sanitize();
        assert!(bad.fps >= 1 && bad.length >= 1 && !bad.layers.is_empty());
    }

    #[test]
    fn remove_frame_never_underflows() {
        let mut l = Layer::new("a");
        l.keys.insert(0, Arc::default());
        l.keys.insert(1, Arc::default());
        for _ in 0..5 {
            l.remove_frame(0);
        }
        assert!(l.keys.contains_key(&0));
    }

    #[test]
    fn transform_interpolates_and_inverts() {
        let mut l = Layer::new("a");
        l.tracks.set_all(0, &XKey::default());
        l.tracks.set_all(10, &XKey { x: 100.0, r: 90.0, s: 2.0, ..XKey::default() });
        let t = l.transform_at(5);
        assert!((t.x - 50.0).abs() < 1e-3 && (t.s - 1.5).abs() < 1e-3);
        let p = [300.0, 200.0];
        let q = t.invert(1280.0, 720.0, t.apply(1280.0, 720.0, p));
        assert!((q[0] - p[0]).abs() < 1e-2 && (q[1] - p[1]).abs() < 1e-2);
        l.tracks.set(Prop::Position, 0, [0.0, 0.0], Interp::Step);
        assert_eq!(l.transform_at(5).x, 0.0);
    }

    /// Dónde caen en la escena algunos puntos del dibujo de la capa li: si no cambian, la capa se ve igual.
    fn vista(p: &Project, li: usize, f: u32) -> Vec<[f32; 2]> {
        let t = p.effective_at(li, f);
        [[0.0, 0.0], [300.0, 120.0], [900.0, 600.0]].iter().map(|q| t.apply(p.width as f32, p.height as f32, *q)).collect()
    }

    fn igual(a: &[[f32; 2]], b: &[[f32; 2]]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01)
    }

    fn proyecto_con_madre_y_coleccion() -> Project {
        let mut p = Project::demo();
        p.layers.clear();
        p.layers.push(Layer::new("hija"));
        p.layers.push(Layer::new("madre"));
        p.layers[0].tracks.set_all(0, &XKey { x: 40.0, y: -25.0, r: 30.0, s: 1.5, ax: 60.0, ay: 10.0, ..XKey::default() });
        p.layers[1].tracks.set_all(0, &XKey { x: -80.0, y: 55.0, r: -70.0, s: 0.6, ax: -30.0, ay: 90.0, ..XKey::default() });
        assert!(p.set_parent(0, Some(1)));
        let c = p.group_layers(&[0, 1]).expect("colección");
        p.layers[c].tracks.set_all(0, &XKey { x: 15.0, r: 45.0, s: 1.2, ..XKey::default() });
        p
    }

    #[test]
    fn mover_el_anclaje_no_cambia_lo_que_se_ve_ni_con_madre_y_coleccion() {
        let mut p = proyecto_con_madre_y_coleccion();
        for li in 0..p.layers.len() {
            let antes: Vec<_> = (0..p.layers.len()).map(|i| vista(&p, i, 0)).collect();
            p.move_pivot(li, 0, [200.0, 150.0]);
            let pivot = p.pivot_at(li, 0);
            assert!((pivot[0] - 200.0).abs() < 0.01 && (pivot[1] - 150.0).abs() < 0.01, "el anclaje queda donde se soltó: {pivot:?}");
            for (i, a) in antes.iter().enumerate() {
                assert!(igual(a, &vista(&p, i, 0)), "al mover el anclaje de la capa {li} cambió la capa {i}");
            }
        }
    }

    #[test]
    fn girar_y_escalar_usan_el_nuevo_anclaje() {
        let mut p = proyecto_con_madre_y_coleccion();
        let li = p.layers.iter().position(|l| l.name == "hija").unwrap();
        p.move_pivot(li, 0, [333.0, 222.0]);
        let antes = vista(&p, li, 0);
        let old = p.layers[li].transform_at(0);
        let new = XKey { r: old.r + 90.0, s: old.s * 2.0, ..old };
        p.layers[li].tracks.set_changed(0, &new, &old);
        let pivot = p.pivot_at(li, 0);
        assert!((pivot[0] - 333.0).abs() < 0.01 && (pivot[1] - 222.0).abs() < 0.01, "el anclaje no se mueve: {pivot:?}");
        assert!(!igual(&antes, &vista(&p, li, 0)), "el resto sí gira y escala");
    }

    #[test]
    fn con_giro_y_escala_fijos_el_anclaje_no_altera_la_animacion_de_posicion() {
        let mut p = Project::demo();
        p.layers.clear();
        p.layers.push(Layer::new("capa"));
        p.layers[0].tracks.set_all(0, &XKey { r: 25.0, s: 1.4, ..XKey::default() });
        p.layers[0].tracks.set(Prop::Position, 12, [300.0, -90.0], Interp::Ease);
        let antes: Vec<_> = (0..=20).map(|f| vista(&p, 0, f)).collect();
        p.move_pivot(0, 6, [100.0, 80.0]);
        for (f, a) in antes.iter().enumerate() {
            assert!(igual(a, &vista(&p, 0, f as u32)), "cambió el cuadro {f}");
        }
        assert_eq!(p.layers[0].tracks.prop_frames(Prop::Position), vec![0, 12], "no aparecen claves nuevas de posición");
    }

    #[test]
    fn con_giro_animado_el_anclaje_no_cambia_el_cuadro_actual() {
        let mut p = Project::demo();
        p.layers.clear();
        p.layers.push(Layer::new("capa"));
        p.layers[0].tracks.set_all(0, &XKey::default());
        p.layers[0].tracks.set(Prop::Rotation, 10, [180.0, 0.0], Interp::Linear);
        let antes = vista(&p, 0, 5);
        p.move_pivot(0, 5, [120.0, 90.0]);
        assert!(igual(&antes, &vista(&p, 0, 5)));
    }

    #[test]
    fn el_anclaje_sin_giro_ni_escala_no_anima_la_posicion_y_sin_movimiento_no_crea_claves() {
        let mut p = Project::demo();
        p.layers.clear();
        p.layers.push(Layer::new("capa"));
        let en_su_sitio = p.pivot_at(0, 3);
        p.move_pivot(0, 3, en_su_sitio);
        assert!(p.layers[0].tracks.is_empty());
        p.move_pivot(0, 3, [100.0, 80.0]);
        assert!(p.layers[0].tracks.has(Prop::Anchor) && !p.layers[0].tracks.has(Prop::Position));
        // Se guarda con la capa.
        let back: Layer = serde_json::from_str(&serde_json::to_string(&p.layers[0]).unwrap()).unwrap();
        assert_eq!(back.tracks, p.layers[0].tracks);
    }

    /// Perspectiva real (Issue #209): más lejos de la cámara se ve más chica, más cerca más grande; las 2D no cambian.
    #[test]
    fn la_perspectiva_achica_lo_lejano_y_agranda_lo_cercano() {
        let mut p = Project::demo();
        p.layers.clear();
        for z in [0.0, 2400.0, -1200.0] {
            let mut l = Layer::new("capa");
            l.is3d = true;
            l.depth = z;
            p.layers.push(l);
        }
        p.layers.push(Layer::new("plana"));
        assert!((p.effective_at(0, 0).s - 1.0).abs() < 1e-4, "a la distancia por defecto no cambia");
        assert!((p.effective_at(1, 0).s - 0.5).abs() < 1e-4, "al doble de distancia, la mitad");
        assert!((p.effective_at(2, 0).s - 2.0).abs() < 1e-4, "a la mitad de distancia, el doble");
        assert_eq!(p.effective_at(3, 0).s, 1.0, "las 2D no cambian");
        assert_eq!(p.effective_flat_at(1, 0).s, 1.0, "sin perspectiva, para la vista 3D");
        // Animar Z cambia el tamaño cuadro a cuadro; mover la cámara también.
        p.layers[0].tracks.set(Prop::Depth, 0, [0.0, 0.0], Interp::Linear);
        p.layers[0].tracks.set(Prop::Depth, 10, [2400.0, 0.0], Interp::Linear);
        assert!(p.effective_at(0, 10).s < p.effective_at(0, 0).s);
    }

    /// La cámara (Issue #208): su posición X/Y desplaza lo que ve (más las capas cercanas que las lejanas) y su giro lo gira.
    #[test]
    fn la_camara_mueve_y_gira_lo_que_ve_pero_no_las_capas_2d() {
        let mut p = Project::demo();
        p.layers.clear();
        let mut near = Layer::new("cerca");
        near.is3d = true;
        near.depth = -1200.0;
        let mut far = Layer::new("lejos");
        far.is3d = true;
        far.depth = 2400.0;
        let flat = Layer::new("plana");
        let mut cam = Layer::new("Cámara");
        cam.kind = LayerKind::Camera;
        cam.is3d = true;
        cam.depth = -CAM_DIST;
        cam.tracks.set_all(0, &XKey { x: 100.0, ..XKey::default() });
        p.layers.extend([near, far, flat, cam]);
        let (w, h) = (p.width as f32, p.height as f32);
        let at = |i: usize| p.effective_at(i, 0).apply(w, h, [w / 2.0, h / 2.0])[0] - w / 2.0;
        assert!((at(0) + 200.0).abs() < 0.01, "cerca (x2): la cámara va a la derecha y la capa se corre el doble: {}", at(0));
        assert!((at(1) + 50.0).abs() < 0.01, "lejos (x0.5): se corre la mitad: {}", at(1));
        assert!(at(2).abs() < 0.01, "las 2D no se mueven");
        // Giro de la cámara: gira lo que ve alrededor del centro.
        p.layers[3].tracks.set_all(0, &XKey { r: 90.0, ..XKey::default() });
        assert!((p.effective_at(0, 0).r + 90.0).abs() < 0.01);
        assert_eq!(p.effective_at(2, 0).r, 0.0);
    }

    #[test]
    fn el_punto_de_anclaje_mueve_el_centro_de_giro_y_se_puede_invertir() {
        let mut k = XKey { r: 90.0, ..XKey::default() };
        let (w, h) = (1280.0, 720.0);
        // Sin anclaje, el centro de la cámara no se mueve al girar.
        let c = k.apply(w, h, [w / 2.0, h / 2.0]);
        assert!((c[0] - w / 2.0).abs() < 1e-3 && (c[1] - h / 2.0).abs() < 1e-3);
        // Con el anclaje desplazado, el punto de anclaje es el que se queda quieto.
        k.ax = 100.0;
        k.ay = -50.0;
        let a = k.apply(w, h, [w / 2.0 + 100.0, h / 2.0 - 50.0]);
        assert!((a[0] - (w / 2.0 + 100.0)).abs() < 1e-3 && (a[1] - (h / 2.0 - 50.0)).abs() < 1e-3);
        let p = [300.0, 200.0];
        let q = k.invert(w, h, k.apply(w, h, p));
        assert!((q[0] - p[0]).abs() < 1e-2 && (q[1] - p[1]).abs() < 1e-2);
    }

    #[test]
    fn una_capa_guardada_con_la_pista_antigua_se_abre_con_pistas_por_propiedad() {
        let json = r#"{"name":"a","visible":true,"locked":false,"opacity":1.0,"keys":{},
            "xform":{"0":{"x":0.0,"y":0.0,"r":0.0,"s":1.0,"o":1.0},"8":{"x":30.0,"y":0.0,"r":12.0,"s":1.1,"o":0.5,"i":"Ease"}}}"#;
        let mut l: Layer = serde_json::from_str(json).unwrap();
        l.migrate_legacy();
        assert_eq!(l.tracks.count(), 2);
        let t = l.transform_at(8);
        assert_eq!((t.x, t.r, t.o), (30.0, 12.0, 0.5));
        // Al guardar, ya no se escribe la pista antigua y se lee igual.
        let out = serde_json::to_string(&l).unwrap();
        assert!(!out.contains("\"xform\""), "la pista antigua no se vuelve a guardar");
        let back: Layer = serde_json::from_str(&out).unwrap();
        assert_eq!(back.tracks, l.tracks);
    }

    #[test]
    fn la_barra_de_la_capa_decide_cuando_se_ve_y_solo_oculta_las_demas() {
        let mut l = Layer::new("a");
        assert!(l.shows_at(0, false) && l.shows_at(999, false), "por defecto dura todo el proyecto");
        l.in_f = 4;
        l.out_f = Some(9);
        assert!(!l.shows_at(3, false) && l.shows_at(4, false) && l.shows_at(9, false) && !l.shows_at(10, false));
        assert_eq!(l.out_frame(24), 9);
        l.out_f = None;
        assert_eq!(l.out_frame(24), 23);
        l.visible = false;
        assert!(!l.shows_at(5, false), "oculta sigue siendo oculta");
        l.visible = true;
        // Con una capa en solo, las que no lo están no se ven.
        assert!(!l.shows_at(5, true));
        l.solo = true;
        assert!(l.shows_at(5, true));
    }

    #[test]
    fn mover_la_capa_en_el_tiempo_arrastra_dibujos_claves_y_barra() {
        let mut l = Layer::new("a");
        l.keys.insert(2, Arc::default());
        l.keys.insert(6, Arc::default());
        l.tracks.set(Prop::Position, 4, [10.0, 0.0], Interp::Linear);
        l.in_f = 2;
        l.out_f = Some(8);
        assert_eq!(l.shift_time(3), 3);
        assert_eq!(l.keys.keys().copied().collect::<Vec<_>>(), vec![5, 9]);
        assert_eq!(l.tracks.frames().into_iter().collect::<Vec<_>>(), vec![7]);
        assert_eq!((l.in_f, l.out_f), (5, Some(11)));
        // Hacia atrás no pasa del cuadro 0: lo primero que usa la capa es el cuadro 5.
        assert_eq!(l.shift_time(-20), -5);
        assert_eq!(l.keys.keys().copied().collect::<Vec<_>>(), vec![0, 4]);
        assert_eq!(l.in_f, 0);
    }

    #[test]
    fn una_capa_guardada_antes_de_la_barra_se_abre_dura_todo_el_proyecto() {
        let l: Layer = serde_json::from_str(r#"{"name":"a","visible":true,"locked":false,"opacity":1.0,"keys":{}}"#).unwrap();
        assert_eq!((l.in_f, l.out_f, l.solo, l.shy, l.label), (0, None, false, false, 0));
        assert!(l.shows_at(500, false));
    }

    #[test]
    fn la_transformacion_de_la_hija_dentro_de_la_madre_es_aplicar_una_y_luego_la_otra() {
        let (w, h) = (1280.0, 720.0);
        let child = XKey { x: 30.0, r: 20.0, s: 1.5, ax: 10.0, ay: -5.0, ..XKey::default() };
        let parent = XKey { x: -50.0, y: 40.0, r: -35.0, s: 0.8, ..XKey::default() };
        let c = child.compose(&parent, w, h);
        for p in [[0.0, 0.0], [300.0, 200.0], [1000.0, 600.0]] {
            let a = parent.apply(w, h, child.apply(w, h, p));
            let b = c.apply(w, h, p);
            assert!((a[0] - b[0]).abs() < 1e-2 && (a[1] - b[1]).abs() < 1e-2, "{p:?}: {a:?} frente a {b:?}");
        }
    }

    #[test]
    fn el_vinculo_hereda_el_movimiento_de_la_madre_sin_ciclos() {
        let mut p = Project::blank(1280, 720, 24, 10);
        p.layers = vec![Layer::new("hija"), Layer::new("madre"), Layer::new("abuela")];
        p.layers[1].tracks.set(Prop::Position, 0, [100.0, 0.0], Interp::Linear);
        p.layers[0].tracks.set(Prop::Position, 0, [5.0, 0.0], Interp::Linear);
        assert!(p.set_parent(0, Some(1)));
        assert_eq!(p.effective_at(0, 0).x, 105.0, "la hija suma su movimiento al de la madre");
        // La madre sin vínculo conserva su propio movimiento; la hija se sigue animando por su cuenta.
        assert_eq!(p.effective_at(1, 0).x, 100.0);
        // Cadena de tres y ciclos.
        assert!(p.set_parent(1, Some(2)));
        p.layers[2].tracks.set(Prop::Position, 0, [1000.0, 0.0], Interp::Linear);
        assert_eq!(p.effective_at(0, 0).x, 1105.0);
        assert!(!p.set_parent(2, Some(0)), "la abuela no puede colgar de su nieta");
        assert!(!p.set_parent(1, Some(1)), "ni una capa de sí misma");
        // Al quitar la madre, la hija queda libre.
        p.release_children(1);
        assert_eq!(p.effective_at(0, 0).x, 5.0);
    }

    #[test]
    fn un_archivo_con_vinculos_rotos_se_repara() {
        let mut p = Project::blank(1280, 720, 24, 10);
        p.layers = vec![Layer::new("a"), Layer::new("b")];
        p.layers[0].uid = 7;
        p.layers[1].uid = 7; // repetido
        p.layers[0].parent = Some(99); // madre que no existe
        p.layers[1].parent = Some(7); // apunta a sí misma o a la otra con el mismo uid
        p.fix_links();
        assert_eq!(p.layers[1].uid, 0, "el uid repetido se descarta");
        assert!(p.layers[0].parent.is_none() && p.layers[1].parent.map_or(true, |u| p.index_of_uid(u).is_some()));
    }

    fn layers_named(names: &[&str]) -> Project {
        let mut p = Project::blank(1280, 720, 24, 10);
        p.layers = names.iter().map(|n| Layer::new(*n)).collect();
        p
    }

    #[test]
    fn agrupar_crea_la_coleccion_donde_estaba_la_capa_y_desagrupar_la_deshace() {
        let mut p = layers_named(&["a", "b", "c"]);
        let ci = p.group_layer(1).unwrap();
        assert_eq!((ci, p.layers[ci].kind, p.layers[ci + 1].name.as_str()), (1, LayerKind::Collection, "b"));
        assert_eq!(p.layers.len(), 4);
        assert_eq!(p.collection_of(2), Some(1));
        assert!(p.collection_of(0).is_none() && p.collection_of(3).is_none());
        let first = p.ungroup(1).unwrap();
        assert_eq!(first, 1);
        assert_eq!(p.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["a", "b", "c"]);
        assert!(p.layers.iter().all(|l| l.group.is_none()));
    }

    #[test]
    fn mover_a_otra_coleccion_y_sacar_mantienen_las_capas_juntas() {
        let mut p = layers_named(&["a", "b", "c", "d"]);
        let c1 = p.group_layer(0).unwrap(); // [Col1, a, b, c, d]
        p.layers[c1].name = "Col1".into();
        let c2 = p.group_layer(4).unwrap(); // [Col1, a, b, c, Col2, d]
        assert_eq!(p.layers[c2].kind, LayerKind::Collection);
        // «b» pasa a la segunda colección: queda justo debajo de ella.
        let b = p.layers.iter().position(|l| l.name == "b").unwrap();
        let nb = p.move_to_collection(b, c2).unwrap();
        let names: Vec<&str> = p.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names[nb], "b");
        let c2 = p.layers.iter().position(|l| l.name == "Colección 2").unwrap();
        assert!(p.members_of(c2).contains(&nb) && nb > c2);
        assert!(p.members_of(c2).iter().all(|&m| m > c2), "las capas siguen debajo de su colección");
        // Sacarla la deja suelta justo después de su colección.
        let nb = p.leave_collection(nb).unwrap();
        assert!(p.layers[nb].group.is_none());
        // Una colección puede entrar en otra, pero no dentro de su propio contenido.
        let c1 = p.layers.iter().position(|l| l.name == "Col1").unwrap();
        p.move_to_collection(c1, c2).expect("una colección puede entrar en otra");
        let c2 = p.layers.iter().position(|l| l.name == "Colección 2").unwrap();
        let c1 = p.layers.iter().position(|l| l.name == "Col1").unwrap();
        assert_eq!(p.collection_of(c1), Some(c2));
        assert!(p.move_to_collection(c2, c1).is_none(), "no se mete una colección dentro de su propio contenido");
    }

    #[test]
    fn una_capa_de_una_coleccion_se_mueve_con_ella_y_hereda_su_visibilidad() {
        let mut p = layers_named(&["a", "b"]);
        let ci = p.group_layer(0).unwrap();
        p.layers[ci].tracks.set(Prop::Position, 0, [50.0, 0.0], Interp::Linear);
        p.layers[ci + 1].tracks.set(Prop::Position, 0, [5.0, 0.0], Interp::Linear);
        assert_eq!(p.effective_at(ci + 1, 0).x, 55.0, "suma el movimiento de la colección");
        let solo = |p: &Project, li: usize| p.shows(li, 0, false);
        assert!(solo(&p, ci + 1) && !solo(&p, ci), "la colección no dibuja nada por sí misma");
        p.layers[ci].visible = false;
        assert!(!solo(&p, ci + 1), "ocultar la colección oculta sus capas");
        p.layers[ci].visible = true;
        p.layers[ci].in_f = 5;
        assert!(!solo(&p, ci + 1), "fuera de la barra de la colección no se ve");
        // El solo de la colección vale para sus capas.
        p.layers[ci].in_f = 0;
        p.layers[ci].solo = true;
        let any = p.layers.iter().any(|l| l.solo);
        assert!(p.shows(ci + 1, 0, any) && !p.shows(ci + 2, 0, any));
    }

    #[test]
    fn la_fusion_o_la_opacidad_de_una_coleccion_piden_componer_aparte() {
        let mut p = layers_named(&["a", "b"]);
        let ci = p.group_layer(0).unwrap();
        assert!(!p.has_blend_at(0));
        p.layers[ci].opacity = 0.5;
        assert!(p.has_blend_at(0));
        p.layers[ci].opacity = 1.0;
        p.layers[ci].blend = Blend::Multiply;
        assert!(p.has_blend_at(0));
        // Una colección sin capas visibles no hace falta componerla.
        p.layers[ci + 1].visible = false;
        assert!(!p.has_blend_at(0));
    }

    #[test]
    fn borrar_una_coleccion_suelta_sus_capas() {
        let mut p = layers_named(&["a", "b"]);
        let ci = p.group_layer(0).unwrap();
        p.release_members(ci);
        p.layers.remove(ci);
        assert!(p.layers.iter().all(|l| l.group.is_none()));
    }

    #[test]
    fn las_colecciones_se_anidan_sin_limite_y_lo_heredan_todo_por_todos_los_niveles() {
        let mut p = layers_named(&["a", "b", "c"]);
        let c1 = p.group_layer(1).unwrap(); // [a, Col1, b, c]
        // Agrupar una capa que ya está dentro crea una colección dentro de la colección.
        let c2 = p.group_layer(c1 + 1).unwrap(); // [a, Col1, Col2, b, c]
        assert_eq!((p.collection_of(c2), p.collection_of(c2 + 1)), (Some(c1), Some(c2)));
        // Y se puede agrupar una colección entera, con lo que contiene.
        let c3 = p.group_layer(c1).unwrap(); // [a, Col3, Col1, Col2, b, c]
        let (c1, c2, b) = (c3 + 1, c3 + 2, c3 + 3);
        assert_eq!(p.layers[b].name, "b");
        assert_eq!(p.ancestors(b), vec![c2, c1, c3], "de la más cercana a la más lejana");
        assert_eq!(p.depth_of(b), 3);
        assert_eq!(p.subtree_len(c3), 4);
        // Movimiento, visibilidad, solo y plegado se heredan por todos los niveles.
        p.layers[c3].tracks.set(Prop::Position, 0, [100.0, 0.0], Interp::Linear);
        p.layers[c1].tracks.set(Prop::Position, 0, [10.0, 0.0], Interp::Linear);
        p.layers[b].tracks.set(Prop::Position, 0, [1.0, 0.0], Interp::Linear);
        assert_eq!(p.effective_at(b, 0).x, 111.0);
        p.layers[c3].visible = false;
        assert!(!p.shows(b, 0, false));
        p.layers[c3].visible = true;
        p.layers[c3].collapsed = true;
        assert!(p.is_hidden_by_fold(b) && !p.is_hidden_by_fold(c3));
        p.layers[c2].solo = true;
        assert!(p.shows(b, 0, true) && !p.shows(0, 0, true));
        // La opacidad de la colección más externa pide componer aparte.
        p.layers[c3].opacity = 0.5;
        assert!(p.has_blend_at(0));
        // Deshacer la colección del medio sube sus capas un nivel, no las suelta.
        let first = p.ungroup(c1).unwrap();
        let _ = first;
        let b = p.layers.iter().position(|l| l.name == "b").unwrap();
        assert_eq!(p.depth_of(b), 2);
    }

    #[test]
    fn soltar_una_capa_la_mete_en_una_coleccion_o_la_coloca_entre_filas() {
        let mut p = layers_named(&["a", "b", "c", "d"]);
        let ci = p.group_layer(1).unwrap(); // [a, Col, b, c, d]
        let names = |p: &Project| p.layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        // «d» dentro de la colección: queda la primera, justo debajo de ella.
        let d = p.layers.iter().position(|l| l.name == "d").unwrap();
        let n = p.move_layer_tree(d, LayerDrop::Into(ci)).unwrap();
        assert_eq!(n, ci + 1);
        assert_eq!(names(&p), vec!["a", "Colección 1", "d", "b", "c"]);
        assert_eq!(p.collection_of(n), Some(ci));
        // «a» después de «b» (que está dentro de la colección): queda dentro de esa misma colección.
        let b = p.layers.iter().position(|l| l.name == "b").unwrap();
        let a = p.move_layer_tree(0, LayerDrop::After(b)).unwrap();
        assert_eq!(p.layers[a].name, "a");
        assert_eq!(p.collection_of(a), p.layers.iter().position(|l| l.kind == LayerKind::Collection), "después de «b» entra en su colección");
        // Antes de la colección: fuera de ella.
        let a = p.move_layer_tree(a, LayerDrop::Before(0)).unwrap();
        assert!(p.collection_of(a).is_none() && a == 0);
        // Una colección se lleva su contenido; no se suelta sobre sí misma ni dentro de lo suyo.
        let col = p.layers.iter().position(|l| l.kind == LayerKind::Collection).unwrap();
        let inner = col + 1;
        assert!(!p.can_drop(col, LayerDrop::Into(col)) && !p.can_drop(col, LayerDrop::After(inner)));
        let end = p.layers.len() - 1;
        let before = names(&p);
        let n = p.move_layer_tree(col, LayerDrop::After(end)).unwrap();
        assert_eq!(p.layers[n].kind, LayerKind::Collection);
        assert_eq!(p.subtree_len(n), 3, "la colección sigue con sus dos capas");
        assert!(p.members_of(n).iter().all(|&m| m > n));
        assert_eq!(before.len(), p.layers.len());
        // Una capa normal no admite «dentro».
        assert!(!p.can_drop(0, LayerDrop::Into(1)) || p.layers[1].kind == LayerKind::Collection);
    }

    #[test]
    fn un_ciclo_de_colecciones_en_un_archivo_roto_se_repara() {
        let mut p = layers_named(&["A", "B"]);
        for (l, uid) in p.layers.iter_mut().zip([1u64, 2]) {
            l.kind = LayerKind::Collection;
            l.uid = uid;
        }
        p.layers[0].group = Some(2);
        p.layers[1].group = Some(1);
        let map = p.normalize_groups();
        assert_eq!(map.len(), 2);
        assert!(p.layers.iter().filter(|l| l.group.is_none()).count() >= 1, "el ciclo se rompe");
        for i in 0..p.layers.len() {
            assert!(p.ancestors(i).len() <= 1);
        }
    }

    #[test]
    fn el_espacio_de_la_capa_cicla_entre_2d_y_los_tres_planos_y_vuelve() {
        let mut l = Layer::new("a");
        assert!(!l.is3d);
        let mut seen = Vec::new();
        for _ in 0..5 {
            l.next_space();
            seen.push((l.is3d, l.plane));
        }
        assert_eq!(seen, vec![(true, 0), (true, 1), (true, 2), (false, 2), (true, 0)]);
        l.is3d = true;
        l.plane = 2;
        l.next_space();
        assert!(!l.is3d, "tras FG vuelve a 2D");
    }

    #[test]
    fn la_profundidad_solo_cuenta_en_capas_3d_y_se_anima() {
        let mut l = Layer::new("a");
        l.depth = 100.0;
        l.tracks.set(Prop::Depth, 0, [0.0, 0.0], Interp::Linear);
        l.tracks.set(Prop::Depth, 10, [200.0, 0.0], Interp::Linear);
        // Una capa 2D se queda fija al tamaño de la cámara aunque tenga pista de profundidad.
        assert_eq!(l.z_at(5), 0.0);
        assert_eq!(l.depth_at(5), 200.0, "base 100 + 100 animados");
        l.is3d = true;
        assert_eq!(l.z_at(0), 100.0);
        assert_eq!(l.z_at(10), 300.0);
        assert!((l.z_at(5) - 200.0).abs() < 1e-3);
        // La cámara siempre es 3D.
        let mut c = Layer::new("cam");
        c.kind = LayerKind::Camera;
        c.depth = -2400.0;
        c.tracks.set(Prop::Depth, 0, [0.0, 0.0], Interp::Linear);
        c.tracks.set(Prop::Depth, 24, [1200.0, 0.0], Interp::Linear);
        assert_eq!(c.z_at(24), -1200.0, "travelling: la cámara se acerca");
        // La profundidad de la madre y de la colección se suma a la de la hija.
        let mut p = Project::blank(1280, 720, 24, 10);
        p.layers = vec![Layer::new("hija"), Layer::new("madre")];
        p.layers[1].tracks.set(Prop::Depth, 0, [50.0, 0.0], Interp::Linear);
        p.layers[0].tracks.set(Prop::Depth, 0, [5.0, 0.0], Interp::Linear);
        assert!(p.set_parent(0, Some(1)));
        assert_eq!(p.effective_at(0, 0).dz, 55.0);
    }

    #[test]
    fn agrupar_varias_capas_las_mete_juntas_en_el_sitio_de_la_de_arriba() {
        let mut p = layers_named(&["a", "b", "c", "d", "e"]);
        let ci = p.group_layers(&[3, 1, 2]).unwrap(); // b, c, d (da igual el orden en que se pasen)
        let names: Vec<&str> = p.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, vec!["a", "Colección 1", "b", "c", "d", "e"]);
        assert_eq!(ci, 1);
        assert_eq!(p.members_of(ci), vec![2, 3, 4], "con el orden que tenían");
        assert!(p.collection_of(0).is_none() && p.collection_of(5).is_none());
        // Una sola capa se agrupa como siempre; una lista vacía o con índices que no existen no hace nada.
        assert!(p.group_layers(&[]).is_none() && p.group_layers(&[99]).is_none());
        assert!(p.group_layers(&[0]).is_some());
    }

    #[test]
    fn agrupar_capas_de_distintas_colecciones_y_una_coleccion_con_su_contenido() {
        let mut p = layers_named(&["a", "b", "c", "d"]);
        let c1 = p.group_layer(0).unwrap(); // [Col1, a, b, c, d]
        let c2 = p.group_layer(4).unwrap(); // [Col1, a, b, c, Col2, d]
        let _ = (c1, c2);
        // «a» (en Col1), la propia Col2 y «d» (dentro de Col2): se elige la colección y no hace falta mover «d» por separado.
        let a = p.layers.iter().position(|l| l.name == "a").unwrap();
        let col2 = p.layers.iter().position(|l| l.name == "Colección 2").unwrap();
        let d = p.layers.iter().position(|l| l.name == "d").unwrap();
        let g = p.group_layers(&[a, col2, d]).unwrap();
        assert_eq!(p.layers[g].kind, LayerKind::Collection);
        assert_eq!(p.subtree_len(g), 1 + 1 + 2, "la nueva colección, «a» y la colección 2 con «d»");
        let d = p.layers.iter().position(|l| l.name == "d").unwrap();
        assert_eq!(p.depth_of(d), 3, "«d» está en la colección 2, dentro de la nueva, dentro de la 1");
        // El sitio de la nueva colección es el de «a», dentro de Col1.
        assert_eq!(p.collection_of(g), p.layers.iter().position(|l| l.name == "Colección 1"));
    }

    fn names(p: &Project) -> Vec<String> {
        p.layers.iter().map(|l| l.name.clone()).collect()
    }

    #[test]
    fn precomponer_mete_las_capas_en_una_composicion_y_deja_una_capa_de_precomposicion() {
        let mut p = layers_named(&["a", "b", "c", "d"]);
        let pi = p.precompose(&[2, 1]).unwrap();
        assert_eq!(names(&p), vec!["a", "Precomp 1", "d"]);
        assert_eq!((pi, p.layers[pi].kind), (1, LayerKind::Precomp));
        let id = p.layers[pi].precomp.unwrap();
        let comp = p.comp(id).unwrap();
        assert_eq!(comp.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["b", "c"], "con el orden que tenían");
        assert_eq!(comp.length, p.length);
        // Una cámara no se precompone.
        p.layers[0].kind = LayerKind::Camera;
        assert!(p.precompose(&[0]).is_none());
        assert_eq!(p.layers.len(), 3, "no se tocó nada");
    }

    #[test]
    fn entrar_y_salir_de_la_precomposicion_conserva_lo_editado_dentro() {
        let mut p = layers_named(&["a", "b", "c"]);
        let pi = p.precompose(&[1, 2]).unwrap();
        assert!(!p.in_comp());
        assert!(p.enter_comp(pi, 0, 7));
        assert!(p.in_comp());
        assert_eq!(names(&p), vec!["b", "c"]);
        assert_eq!(p.comp_path(), vec!["Escena".to_string(), "Precomp 1".to_string()]);
        // Se edita dentro: otro nombre y otra duración.
        p.layers[0].name = "b2".into();
        p.length = 50;
        // La capa de fuera no se puede abrir otra vez estando dentro.
        assert!(!p.enter_comp(0, 0, 0));
        assert_eq!(p.exit_comp(), Some((0, 7)), "vuelve la capa y el cuadro que había fuera");
        assert!(!p.in_comp());
        assert_eq!(names(&p), vec!["a", "Precomp 1"]);
        let comp = p.comp(p.layers[pi].precomp.unwrap()).unwrap();
        assert_eq!(comp.layers[0].name, "b2");
        assert_eq!(comp.length, 50);
        assert_eq!(p.length, 10, "la duración de fuera no cambia");
        // Salir sin estar dentro no hace nada.
        assert!(p.exit_comp().is_none());
    }

    #[test]
    fn las_precomposiciones_se_anidan_y_la_raiz_es_siempre_la_principal() {
        let mut p = layers_named(&["a", "b", "c"]);
        let pi = p.precompose(&[1, 2]).unwrap(); // [a, Precomp 1]
        assert!(p.enter_comp(pi, 1, 0)); // dentro: [b, c]
        let inner = p.precompose(&[0]).unwrap(); // dentro: [Precomp 2, c]
        assert!(p.enter_comp(inner, 0, 0)); // dentro de la segunda: [b]
        assert_eq!(p.comp_path().len(), 3);
        assert_eq!(names(&p), vec!["b"]);
        let root = p.root_clone();
        assert!(!root.in_comp());
        assert_eq!(names(&root), vec!["a", "Precomp 1"]);
        assert_eq!(root.comps.len(), 2);
        // El original sigue dentro (la copia es otra cosa).
        assert!(p.in_comp() && p.stack.len() == 2);
        // Salir dos veces deja las cosas como estaban.
        p.exit_comp();
        p.exit_comp();
        assert_eq!(names(&p), vec!["a", "Precomp 1"]);
        assert_eq!(p.comp(p.layers[1].precomp.unwrap()).unwrap().layers.len(), 2);
    }

    #[test]
    fn deshacer_la_precomposicion_devuelve_las_capas_en_su_tiempo_y_sin_chocar() {
        let mut p = layers_named(&["a", "b", "c"]);
        p.layers[1].uid = 5;
        p.layers[2].uid = 6;
        p.layers[2].parent = Some(5);
        let pi = p.precompose(&[1, 2]).unwrap();
        assert!(p.layers.iter().all(|l| l.parent.is_none()), "el vínculo dentro de la composición se conserva dentro");
        p.layers[pi].in_f = 3;
        p.layers[0].uid = 5; // choca con el uid de una capa de dentro
        let first = p.unprecompose(pi).unwrap();
        assert_eq!(names(&p), vec!["a", "b", "c"]);
        assert_eq!(first, 1);
        assert!(p.comps.is_empty(), "la composición ya no la usa nadie");
        let mut uids: Vec<u64> = p.layers.iter().map(|l| l.uid).filter(|u| *u != 0).collect();
        let n = uids.len();
        uids.sort_unstable();
        uids.dedup();
        assert_eq!(uids.len(), n, "sin identificadores repetidos");
        assert_eq!(p.layers[1].in_f, 3, "recuperan su sitio en el tiempo: la precomposición empezaba en el cuadro 4");
        // Una precomposición duplicada comparte la composición: deshacer una no borra la otra.
        let mut q = layers_named(&["a", "b"]);
        let pj = q.precompose(&[0]).unwrap();
        let copy = q.layers[pj].clone();
        q.layers.insert(pj, copy);
        q.unprecompose(pj).unwrap();
        assert_eq!(q.comps.len(), 1);
    }

    #[test]
    fn los_vinculos_que_cruzan_el_limite_de_la_precomposicion_se_sueltan() {
        let mut p = layers_named(&["fuera", "dentro"]);
        p.layers[0].uid = 1;
        p.layers[1].uid = 2;
        p.layers[1].parent = Some(1); // «dentro» cuelga de «fuera»
        let pi = p.precompose(&[1]).unwrap();
        let comp = p.comp(p.layers[pi].precomp.unwrap()).unwrap();
        assert!(comp.layers[0].parent.is_none());
    }

    #[test]
    fn los_subtitulos_salen_del_dialogo_y_los_editados_a_mano_se_conservan() {
        let mut p = layers_named(&["a"]);
        p.storyboard = (1..=3).map(|i| Panel { title: format!("P{i}"), dur: 1.0, dialogue: if i == 2 { String::new() } else { format!("Hola {i}") }, ..Default::default() }).collect();
        p.set_animatic(crate::animatic::build(&p.storyboard.clone(), 24)).unwrap();
        let id = p.layers[0].precomp.unwrap();
        let subs = |p: &Project| p.comp(id).unwrap().layers.iter().filter(|l| l.kind == LayerKind::Text).map(|l| (l.text.clone().unwrap().text, l.in_f, l.out_f)).collect::<Vec<_>>();
        assert_eq!(subs(&p), vec![("Hola 1".to_string(), 0, Some(23)), ("Hola 3".to_string(), 48, Some(71))]);
        // Se edita a mano el primero y se cambia el diálogo de los dos: el editado se queda, el otro se regenera.
        let c = p.comps.iter_mut().find(|c| c.id == id).unwrap();
        let t = c.layers.iter_mut().find(|l| l.kind == LayerKind::Text).unwrap().text.as_mut().unwrap();
        t.text = "A mano".into();
        t.edited = true;
        p.storyboard[0].dialogue = "Nuevo 1".into();
        p.storyboard[2].dialogue = "Nuevo 3".into();
        p.storyboard[0].dur = 2.0;
        p.set_animatic(crate::animatic::build(&p.storyboard.clone(), 24)).unwrap();
        assert_eq!(subs(&p), vec![("A mano".to_string(), 0, Some(47)), ("Nuevo 3".to_string(), 72, Some(95))]);
    }

    #[test]
    fn el_animatic_se_crea_una_vez_y_se_actualiza_en_vez_de_duplicarse() {
        let panels = |n: usize| (1..=n).map(|i| Panel { title: format!("P{i}"), dur: 1.0, ..Default::default() }).collect::<Vec<_>>();
        let mut p = layers_named(&["a"]);
        let i = p.set_animatic(crate::animatic::build(&panels(2), 24)).unwrap();
        assert_eq!((i, p.layers[0].kind, p.layers[0].name.as_str()), (0, LayerKind::Precomp, "Animatic"));
        assert_eq!(p.comps.len(), 1);
        assert_eq!(p.comp(p.layers[0].precomp.unwrap()).unwrap().layers.len(), 3); // 2 clips + Time Code
        // Con más planos se actualiza la misma composición.
        let j = p.set_animatic(crate::animatic::build(&panels(3), 24)).unwrap();
        assert_eq!((j, p.comps.len(), p.layers.len()), (0, 1, 2));
        let c = p.comp(p.layers[0].precomp.unwrap()).unwrap();
        assert_eq!((c.layers.len(), c.length), (4, 72));
        // Estando dentro de la composición no se puede regenerar.
        assert!(p.enter_comp(0, 0, 0));
        assert!(p.set_animatic(crate::animatic::build(&panels(1), 24)).is_none());
    }
    #[test]
    fn xsheet_operations() {
        let mut l = Layer::new("a");
        for k in [0u32, 2, 4] {
            l.keys.insert(k, Arc::new(Drawing { strokes: vec![Stroke::shape(ShapeKind::Line, [k as f32, 0.0], [1.0, 1.0], [0; 4], 1.0, None)], ..Default::default() }));
        }
        l.double_timing();
        assert_eq!(l.keys.keys().copied().collect::<Vec<_>>(), vec![0, 4, 8]);
        l.reverse_range(0, 8);
        assert_eq!(l.keys[&0].strokes[0].points[0][0], 4.0);
        let len = l.swing_range(0, 8, 12);
        assert_eq!(len, 16);
        assert_eq!(l.keys.len(), 4);
    }

    #[test]
    fn stroke_scale_and_rotate() {
        let mut s = Stroke::shape(ShapeKind::Line, [0.0, 0.0], [10.0, 0.0], [0; 4], 2.0, None);
        s.scale_about([0.0, 0.0], 2.0, 2.0);
        assert_eq!(s.points[1], [20.0, 0.0]);
        assert!((s.width - 4.0).abs() < 1e-4);
        s.rotate_about([0.0, 0.0], 90.0);
        assert!(s.points[1][0].abs() < 1e-3 && (s.points[1][1] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn old_projects_get_named_palettes_and_shared_drawings_share_numbers() {
        let mut p = Project::demo();
        p.palettes.clear();
        p.sanitize();
        assert!(p.palettes.iter().any(|x| x.name == "Mis colores"));
        let mut l = Layer::new("a");
        let d1 = Arc::new(Drawing::default());
        let d2 = Arc::new(Drawing::default());
        l.keys.insert(0, d1.clone());
        l.keys.insert(2, d2);
        l.keys.insert(4, d1);
        assert_eq!(l.unique_drawings().len(), 2);
        assert_eq!(l.drawing_number(4), Some(0));
    }

    #[test]
    fn eraser_splits() {
        let mut d = Drawing::default();
        d.strokes.push(Stroke { kind: ShapeKind::Line, points: vec![[0.0, 0.0], [100.0, 0.0]], color: [0, 0, 0, 255], width: 2.0, closed: false, fill: None, pressure: Vec::new(), style: None, original: None, nodes: None });
        assert!(d.erase([50.0, 0.0], 5.0));
        assert_eq!(d.strokes.len(), 2);
    }
}

#[cfg(test)]
mod space3_tests {
    use super::*;

    #[test]
    fn una_transformacion_vieja_se_lee_sin_propiedades_3d_y_no_las_escribe() {
        let k: XKey = serde_json::from_str(r#"{"x":1.0,"y":2.0,"r":3.0,"s":1.0,"o":1.0}"#).unwrap();
        assert!(k.sp.is_default() && k.is_identity() == false);
        assert!(!serde_json::to_string(&k).unwrap().contains("sp"));
        let mut t = k;
        t.sp.ry = 20.0;
        assert!(!t.is_identity() && serde_json::to_string(&t).unwrap().contains("\"sp\""));
    }

    #[test]
    fn un_hijo_inclinado_conserva_su_anclaje_y_cae_donde_lo_lleva_su_madre() {
        let child = XKey { x: 30.0, y: -10.0, r: 20.0, ax: 40.0, ay: 15.0, sp: Space3 { ry: 30.0, ..Space3::default() }, ..XKey::default() };
        let parent = XKey { x: -50.0, y: 40.0, r: -35.0, s: 0.8, ..XKey::default() };
        let c = child.compose(&parent, 400.0, 200.0);
        assert_eq!((c.ax, c.ay, c.sp.ry), (40.0, 15.0, 30.0));
        // El punto del anclaje cae donde la madre lleva el del hijo.
        let want = parent.apply(400.0, 200.0, child.apply(400.0, 200.0, [240.0, 115.0]));
        let got = c.apply(400.0, 200.0, [240.0, 115.0]);
        assert!((want[0] - got[0]).abs() < 1e-3 && (want[1] - got[1]).abs() < 1e-3);
        // Y el resto del plano (sin inclinar) sigue siendo la misma transformación afín.
        let flat = XKey { sp: Space3::default(), ..child };
        let (a, b) = (flat.compose(&parent, 400.0, 200.0), XKey { sp: Space3::default(), ..c });
        let p = [7.0, 99.0];
        let (pa, pb) = (a.apply(400.0, 200.0, p), b.apply(400.0, 200.0, p));
        assert!((pa[0] - pb[0]).abs() < 1e-2 && (pa[1] - pb[1]).abs() < 1e-2);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    fn with_panels(n: usize) -> Project {
        let mut p = Project::blank(1280, 720, 24, 24);
        for i in 1..=n {
            p.storyboard.push(Panel::new(i));
        }
        p
    }

    fn stroke() -> Stroke {
        Stroke::shape(ShapeKind::Line, [10.0, 10.0], [200.0, 80.0], [0, 0, 0, 255], 4.0, None)
    }

    #[test]
    fn opening_a_panel_edits_its_own_layers_and_refreshes_its_look_on_exit() {
        let mut p = with_panels(2);
        let main_layers = p.layers.len();
        assert!(p.open_panel(0, 0, 0));
        assert!(p.in_comp());
        // El plano trae una capa «Dibujo»; se le pueden añadir más capas y trazos.
        assert_eq!(p.layers.len(), 1);
        assert_eq!(p.layers[0].name, "Dibujo");
        let mut d = Drawing::default();
        d.strokes.push(stroke());
        p.layers[0].keys.insert(0, Arc::new(d));
        let mut extra = Layer::new("Fondo del plano");
        extra.keys.insert(0, Arc::new(Drawing::default()));
        p.layers.push(extra);
        assert_eq!(p.comp_path(), vec!["Escena".to_string(), "Plano 1".to_string()]);
        p.exit_comp().unwrap();
        assert_eq!(p.layers.len(), main_layers, "la escena vuelve como estaba");
        assert_eq!(p.storyboard[0].drawing.strokes.len(), 1, "la miniatura se rehace al salir");
        assert!(p.storyboard[1].drawing.strokes.is_empty());
        // Se vuelve a abrir y tiene las dos capas.
        assert!(p.open_panel(0, 0, 0));
        assert_eq!(p.layers.len(), 2);
    }

    #[test]
    fn a_panel_with_an_old_flat_drawing_becomes_a_drawing_layer() {
        let mut p = with_panels(1);
        let mut d = Drawing::default();
        d.strokes.push(stroke());
        p.storyboard[0].drawing = Arc::new(d);
        assert!(p.storyboard[0].comp.is_none(), "un archivo antiguo no trae composición");
        assert!(p.open_panel(0, 0, 0));
        assert_eq!(p.layers[0].drawing_at(0).map(|d| d.strokes.len()), Some(1), "lo que ya estaba dibujado se conserva");
    }

    #[test]
    fn panel_comps_survive_saving_and_do_not_count_as_precomps() {
        let mut p = with_panels(2);
        p.open_panel(1, 0, 0);
        p.layers[0].keys.insert(0, Arc::new(Drawing { share: 0, strokes: vec![stroke()], raster: None }));
        // Se guarda siempre la composición principal, aunque se esté dentro de un plano.
        let saved = p.root_clone();
        let json = serde_json::to_string(&saved).unwrap();
        let mut back: Project = serde_json::from_str(&json).unwrap();
        back.sanitize();
        assert!(!back.in_comp());
        assert_eq!(back.comps.len(), 1);
        assert!(back.comps[0].panel);
        assert_eq!(back.storyboard[1].comp, Some(back.comps[0].id));
        assert!(back.open_panel(1, 0, 0));
        assert_eq!(back.layers[0].drawing_at(0).map(|d| d.strokes.len()), Some(1));
        back.exit_comp();
        // Una precomposición nueva se numera sin contar los planos.
        let i = back.precompose(&[0]).unwrap();
        assert_eq!(back.layers[i].name, "Precomp 1");
    }

    #[test]
    fn duplicating_and_removing_panels_keep_their_compositions_apart() {
        let mut p = with_panels(2);
        p.open_panel(0, 0, 0);
        p.layers[0].keys.insert(0, Arc::new(Drawing { share: 0, strokes: vec![stroke()], raster: None }));
        p.exit_comp();
        let j = p.duplicate_panel(0).unwrap();
        assert_eq!(j, 1);
        assert_eq!(p.storyboard.len(), 3);
        let (a, b) = (p.storyboard[0].comp.unwrap(), p.storyboard[1].comp.unwrap());
        assert_ne!(a, b, "la copia tiene su propia composición");
        // Dibujar en la copia no toca el original.
        p.open_panel(1, 0, 0);
        p.layers[0].keys.insert(0, Arc::new(Drawing::default()));
        p.exit_comp();
        assert_eq!(p.storyboard[0].drawing.strokes.len(), 1);
        assert!(p.storyboard[1].drawing.strokes.is_empty());
        // Un plano abierto no se puede borrar; cerrado, se lleva su composición.
        p.open_panel(0, 0, 0);
        assert!(!p.remove_panel(0));
        p.exit_comp();
        assert!(p.remove_panel(0));
        assert_eq!(p.comps.len(), 1, "queda la composición de la copia");
        assert!(p.comps.iter().all(|c| c.id != a));
    }

    #[test]
    fn a_panel_that_points_to_a_missing_composition_is_repaired() {
        let mut p = with_panels(1);
        p.storyboard[0].comp = Some(99);
        p.sanitize();
        assert!(p.storyboard[0].comp.is_none());
    }
}

#[cfg(test)]
mod animatic_sync_tests {
    use super::*;

    #[test]
    fn refreshing_the_animatic_follows_the_panels_even_when_it_is_open() {
        let mut p = Project::blank(1280, 720, 24, 24);
        for i in 1..=2 {
            let mut pn = Panel::new(i);
            pn.dur = 1.0;
            p.storyboard.push(pn);
        }
        assert!(!p.refresh_animatic(), "sin animatic no hay nada que rehacer");
        let built = p.build_animatic();
        p.set_animatic(built).unwrap();
        assert!(p.has_animatic());
        assert_eq!(p.layers[0].precomp.and_then(|id| p.comp(id)).map(|c| c.length), Some(48));
        // Cerrado: se actualiza la composición.
        p.storyboard[1].dur = 2.0;
        assert!(p.refresh_animatic());
        assert_eq!(p.layers[0].precomp.and_then(|id| p.comp(id)).map(|c| c.length), Some(72));
        // Abierto: se actualizan las capas que se están editando y la duración.
        assert!(p.enter_comp(0, 0, 0));
        assert!(p.has_animatic());
        p.storyboard[0].dur = 3.0;
        p.storyboard[1].trans = "Fundido a negro".into();
        assert!(p.refresh_animatic());
        assert_eq!(p.length, 120);
        assert!(p.layers.iter().any(|l| l.name == "Negro"), "la transición nueva se ve en las capas abiertas");
        p.exit_comp().unwrap();
        assert_eq!(p.layers[0].precomp.and_then(|id| p.comp(id)).map(|c| c.length), Some(120));
        // Dentro de un plano no es «el animatic».
        assert!(p.open_panel(0, 0, 0));
        assert!(!p.has_animatic());
    }
    #[test]
    fn cortar_una_capa_la_divide_en_dos_sin_cambiar_lo_que_se_ve() {
        let mut p = Project::blank(320, 180, 24, 100);
        p.layers[0].in_f = 10;
        // Fuera de la barra o en su primer cuadro no se corta.
        assert!(p.split_layer(0, 10).is_none() && p.split_layer(0, 5).is_none() && p.split_layer(0, 100).is_none());
        let n = p.layers.len();
        assert_eq!(p.split_layer(0, 40), Some(0));
        assert_eq!(p.layers.len(), n + 1);
        // La segunda parte (encima) empieza en el corte y llega al final; la primera acaba justo antes.
        assert_eq!((p.layers[0].in_f, p.layers[0].out_f), (40, None));
        assert_eq!((p.layers[1].in_f, p.layers[1].out_f), (10, Some(39)));
        // Cada cuadro lo ve una sola de las dos.
        for f in [10, 39, 40, 99] {
            assert_eq!([&p.layers[0], &p.layers[1]].iter().filter(|l| l.active_at(f)).count(), 1, "cuadro {f}");
        }
    }

    #[test]
    fn cortar_un_audio_hace_que_la_segunda_parte_siga_desde_el_mismo_punto_del_archivo() {
        let mut p = Project::blank(320, 180, 25, 100);
        let mut l = Layer::new("Música");
        l.kind = LayerKind::Audio;
        l.audio = Some(AudioRef { offset: 1.0, ..Default::default() });
        l.in_f = 5;
        p.layers.insert(0, l);
        assert_eq!(p.split_layer(0, 55), Some(0));
        // 50 cuadros a 25 fps = 2 s más adentro del archivo.
        assert!((p.layers[0].audio.as_ref().unwrap().offset - 3.0).abs() < 1e-4);
        assert!((p.layers[1].audio.as_ref().unwrap().offset - 1.0).abs() < 1e-4);
    }

    fn audio_layer(in_f: u32, out: Option<u32>, offset: f32) -> Layer {
        let mut l = Layer::new("Voz");
        l.kind = LayerKind::Audio;
        l.audio = Some(AudioRef { offset, ..Default::default() });
        l.in_f = in_f;
        l.out_f = out;
        l
    }

    #[test]
    fn recortar_el_principio_de_un_audio_avanza_el_offset_y_nunca_va_antes_del_archivo() {
        let mut l = audio_layer(10, Some(59), 0.0);
        l.trim_in(35, 100, 25.0);
        assert_eq!(l.in_f, 35);
        assert!((l.audio.as_ref().unwrap().offset - 1.0).abs() < 1e-4);
        // Alargarlo hacia atrás devuelve el offset y, sin offset, no se puede pasar del principio del archivo.
        l.trim_in(10, 100, 25.0);
        assert_eq!(l.in_f, 10);
        assert!(l.audio.as_ref().unwrap().offset.abs() < 1e-4);
        l.trim_in(2, 100, 25.0);
        assert_eq!(l.in_f, 10, "sin audio antes del inicio del archivo no se puede alargar");
        // No pasa del final de la barra.
        l.trim_in(500, 100, 25.0);
        assert_eq!(l.in_f, 59);
    }

    #[test]
    fn mover_un_audio_no_pasa_del_cuadro_cero_y_cortar_conserva_la_suma_de_duraciones() {
        let mut p = Project::blank(320, 180, 25, 200);
        p.layers.insert(0, audio_layer(20, Some(119), 0.5));
        assert_eq!(p.layers[0].shift_time(-500), -20);
        assert_eq!((p.layers[0].in_f, p.layers[0].out_f), (0, Some(99)));
        assert_eq!(p.layers[0].shift_time(30), 30);
        assert_eq!((p.layers[0].in_f, p.layers[0].out_f), (30, Some(129)));
        assert!((p.layers[0].audio.as_ref().unwrap().offset - 0.5).abs() < 1e-4, "mover no recorta el audio");
        let total = 129 - 30 + 1;
        assert_eq!(p.split_layer(0, 80), Some(0));
        let (b, a) = (&p.layers[1], &p.layers[0]);
        assert_eq!((b.in_f, b.out_f), (30, Some(79)));
        assert_eq!((a.in_f, a.out_f), (80, Some(129)));
        assert_eq!((b.out_f.unwrap() - b.in_f + 1) + (a.out_f.unwrap() - a.in_f + 1), total);
        assert!((a.audio.as_ref().unwrap().offset - 2.5).abs() < 1e-4);
    }

    const HUELLA: &str = "0123456789abcdef0123456789abcdef";

    fn video(per_frame: bool, rate: f32, frames: u32) -> VideoRef {
        VideoRef { path: "C:/no/existe/toma.mp4".into(), name: "toma".into(), key: HUELLA.into(), per_frame, rate, base_fps: 24, frames, audio: true, ..Default::default() }
    }

    fn video_project(v: VideoRef) -> Project {
        let mut p = Project::blank(640, 360, 24, 10);
        p.insert_video(0, 5, v);
        p
    }

    /// Lo que tiene que coincidir en una pareja: entrada, salida y recorte.
    fn bar_of(p: &Project, li: usize) -> (u32, Option<u32>, f32) {
        let l = &p.layers[li];
        let trim = match (&l.video, &l.audio) {
            (Some(v), _) => v.start as f32 / if v.per_frame { v.base_fps as f32 } else { v.rate },
            (_, Some(a)) => a.offset,
            _ => 0.0,
        };
        (l.in_f, l.out_f, trim)
    }

    fn assert_pair(p: &Project, v: usize, a: usize) {
        assert_eq!(p.linked(v), Some(a));
        assert_eq!(p.linked(a), Some(v));
        assert_eq!(bar_of(p, v), bar_of(p, a));
    }

    #[test]
    fn a_linked_video_and_its_sound_move_and_trim_together() {
        for per_frame in [false, true] {
            // Importadas: enlazadas y con la misma barra (cuadro 5 en adelante).
            let base = video_project(video(per_frame, if per_frame { 30.0 } else { 24.0 }, 48));
            assert_pair(&base, 0, 1);
            // Da igual cuál de las dos se edite.
            for li in [0, 1] {
                let mut p = base.clone();
                assert!(p.trim_layer_in(li, 17));
                assert_pair(&p, 0, 1);
                assert_eq!(p.layers[0].video.as_ref().unwrap().start, 12);
                assert!((p.layers[1].audio.as_ref().unwrap().offset - 0.5).abs() < 1e-4);
                assert!(p.trim_layer_out(li, Some(30)));
                assert_pair(&p, 0, 1);
                assert_eq!(p.layers[0].out_f, Some(30));
                // La salida no pasa del último cuadro del video, tampoco si se pide desde el sonido.
                assert!(p.trim_layer_out(li, Some(5000)));
                assert_pair(&p, 0, 1);
                assert_eq!(p.layers[1].out_f, Some(52));
                assert_eq!(p.shift_layer(li, 10), Some(10));
                assert_pair(&p, 0, 1);
                assert_eq!(p.layers[0].in_f, 27);
            }
        }
        // Al mover hacia atrás, las claves de cualquiera de las dos frenan a ambas.
        let mut p = video_project(video(false, 24.0, 48));
        p.layers[0].tracks.set_all(2, &XKey::default());
        assert_eq!(p.shift_layer(1, -100), Some(-2));
        assert_eq!((p.layers[0].in_f, p.layers[1].in_f), (3, 3));
    }

    #[test]
    fn a_locked_partner_stops_the_edit() {
        let mut p = video_project(video(false, 24.0, 48));
        p.layers[1].locked = true;
        let before = bar_of(&p, 0);
        assert!(!p.trim_layer_in(0, 20) && !p.trim_layer_out(0, Some(20)) && p.shift_layer(0, 3).is_none());
        assert!(p.split_layer(0, 20).is_none());
        assert_eq!((bar_of(&p, 0), p.layers.len()), (before, 3));
    }

    #[test]
    fn cutting_a_linked_pair_gives_two_independent_pairs() {
        for targets in [&[0][..], &[1], &[0, 1]] {
            let mut p = video_project(video(false, 24.0, 48));
            let done = p.split_layers(targets, 29);
            // Arriba de abajo: video (2.ª), video, audio (2.ª), audio.
            assert_eq!(done, vec![(0, 0), (1, 2)]);
            assert_pair(&p, 0, 2);
            assert_pair(&p, 1, 3);
            assert_ne!(p.layers[0].link, p.layers[1].link);
            assert_eq!((p.layers[0].in_f, p.layers[1].out_f), (29, Some(28)));
            assert_eq!(p.layers[2].audio.as_ref().unwrap().offset, 1.0);
            // Editar una pareja no toca la otra.
            let other = bar_of(&p, 1);
            assert!(p.trim_layer_in(2, 35));
            assert_eq!(bar_of(&p, 1), other);
        }
    }

    #[test]
    fn unlinked_layers_are_edited_on_their_own() {
        let mut p = video_project(video(false, 24.0, 48));
        assert!(p.unlink(1));
        assert!(p.linked(0).is_none() && p.layers[0].link.is_none() && !p.unlink(0));
        assert!(p.trim_layer_in(1, 17));
        assert_eq!((p.layers[0].in_f, p.layers[1].in_f), (5, 17));
    }

    #[test]
    fn the_link_is_saved_and_projects_without_video_get_no_new_fields() {
        let p = video_project(video(false, 24.0, 48));
        let json = serde_json::to_string(&p).unwrap();
        let back: Project = serde_json::from_str(&json).unwrap();
        assert_pair(&back, 0, 1);
        assert!(!serde_json::to_string(&Project::demo()).unwrap().contains("\"link\""));
    }

    #[test]
    fn relinking_a_silent_video_to_one_with_sound_adds_its_layer() {
        let mut p = video_project(VideoRef { audio: false, ..video(false, 24.0, 48) });
        let layers = p.layers.len();
        let loud = VideoRef { key: "b".repeat(32), ..video(false, 24.0, 48) };
        assert_eq!(p.relink_video(HUELLA, &loud), vec![1]);
        assert_eq!(p.layers.len(), layers + 1);
        assert_pair(&p, 0, 1);
        assert_eq!(p.layers[1].audio.as_ref().unwrap().video_ref().unwrap().key, loud.key);
        // Sin capa de video, el sonido sigue sabiendo de dónde sale.
        p.layers.remove(0);
        assert!(matches!(&p.video_sources()[..], [(_, k, Some(_))] if *k == loud.key));
    }

    #[test]
    fn relinking_to_another_video_updates_both_layers_and_fits_the_bar() {
        let mut p = video_project(video(false, 24.0, 48));
        assert!(p.trim_layer_in(0, 29));
        let other = VideoRef { path: "D:/nuevo.mp4".into(), key: "f".repeat(32), frames: 36, ..video(false, 24.0, 36) };
        p.relink_video(HUELLA, &other);
        assert_eq!(p.layers[0].video.as_ref().unwrap().key, other.key);
        assert_eq!(p.layers[1].audio.as_ref().unwrap().video_key, Some(other.key.clone()));
        assert_eq!(p.layers[1].audio.as_ref().unwrap().path, "D:/nuevo.mp4");
        assert_pair(&p, 0, 1);
        assert_eq!(p.layers[0].out_f, Some(29 + 36 - 24 - 1));
        assert_eq!(p.video_keys(), std::collections::HashSet::from([other.key.clone()]));
        // Uno sin sonido deja la capa de sonido vacía y suelta.
        let mute = VideoRef { key: "a".repeat(32), audio: false, ..other };
        p.relink_video(&"f".repeat(32), &mute);
        assert!(p.layers[1].audio.is_none() && p.layers[0].link.is_none() && p.layers[1].link.is_none());
    }

    #[test]
    fn importing_adds_a_video_layer_and_its_sound_with_the_same_length() {
        let p = video_project(video(false, 24.0, 48));
        let (v, a) = (&p.layers[0], &p.layers[1]);
        assert_eq!((v.kind, a.kind), (LayerKind::Video, LayerKind::Audio));
        assert_eq!((v.name.as_str(), a.name.as_str()), ("toma", "toma (audio)"));
        assert_eq!((v.in_f, v.out_f, a.in_f, a.out_f), (5, Some(52), 5, Some(52)));
        assert_eq!(p.length, 53, "el proyecto se alarga");
        assert_eq!(a.audio.as_ref().unwrap().video_key.as_deref(), Some(HUELLA));
        let silent = video_project(VideoRef { audio: false, ..video(false, 24.0, 48) });
        assert!(silent.layers.iter().all(|l| l.kind != LayerKind::Audio));
    }

    #[test]
    fn the_cached_frame_follows_the_mode_and_the_frame_rates() {
        // Cuadro por cuadro (30 en 24 y 24 en 30): uno a uno, sin importar los fps.
        for (rate, fps) in [(30.0, 24), (24.0, 30), (29.97, 24)] {
            let v = video(true, rate, 60);
            assert_eq!((v.frame_after(0, fps), v.frame_after(37, fps), v.span(fps)), (0, 37, 60), "{rate} en {fps}");
        }
        // Conservar duración: la caché ya va a los fps del proyecto.
        let v = video(false, 24.0, 48);
        assert_eq!((v.frame_after(17, 24), v.span(24)), (17, 48));
        // Si después cambian los fps del proyecto, la imagen sigue en tiempo.
        assert_eq!((v.frame_after(12, 12), v.span(12)), (24, 24));
        assert_eq!((v.frame_after(48, 48), v.span(48)), (24, 96));
        assert_eq!(v.frame_after(500, 24), 47, "nunca pasa del último");
    }

    #[test]
    fn trimming_a_video_shows_it_from_later_and_never_before_its_first_frame() {
        let mut p = video_project(video(false, 24.0, 48));
        let (len, l) = (p.length, &mut p.layers[0]);
        l.trim_in(29, len, 24.0);
        l.clamp_video_out(24);
        assert_eq!((l.in_f, l.out_f, l.video_frame(29, 24)), (29, Some(52), Some(24)), "recortar 24 cuadros: empieza en el 25 del video");
        l.trim_in(0, len, 24.0);
        assert_eq!((l.in_f, l.video.as_ref().unwrap().start), (5, 0), "no hay nada antes del primer cuadro");
        // Con los fps cambiados (la caché va al doble de lento) el recorte avanza en cuadros enteros de la caché, sin atascarse.
        let mut slow = video_project(video(false, 12.0, 24)).layers.remove(0);
        for f in 6..=9 {
            slow.trim_in(f, 100, 24.0);
        }
        assert_eq!((slow.in_f, slow.video.as_ref().unwrap().start), (9, 2));
    }

    #[test]
    fn the_out_point_never_goes_past_the_last_frame_of_the_video() {
        let mut l = video_project(video(false, 24.0, 48)).layers.remove(0);
        for out in [None, Some(900)] {
            l.out_f = out;
            l.clamp_video_out(24);
            assert_eq!(l.out_f, Some(52));
        }
        l.out_f = Some(20);
        l.clamp_video_out(24);
        assert_eq!(l.out_f, Some(20), "acortar sí se puede");
    }

    #[test]
    fn splitting_a_video_shows_the_same_as_before() {
        let mut p = video_project(video(true, 30.0, 60));
        let whole = p.layers[0].clone();
        assert_eq!(p.split_layer(0, 25), Some(0));
        let (second, first) = (&p.layers[0], &p.layers[1]);
        assert_eq!((first.out_f, second.in_f, second.out_f), (Some(24), 25, whole.out_f));
        for f in whole.in_f..=whole.out_f.unwrap() {
            let l = if first.active_at(f) { first } else { second };
            assert_eq!(l.video_frame(f, 24), whole.video_frame(f, 24), "cuadro {f}");
        }
    }

    #[test]
    fn dangerous_video_references_are_dropped() {
        for bad in ["..", "../../0123456789abcdef0123456789", "0123456789abcdef0123456789abcde/", ""] {
            let mut p = video_project(video(false, 24.0, 48));
            p.layers[0].video.as_mut().unwrap().key = bad.into();
            p.layers[1].audio.as_mut().unwrap().video_key = Some(bad.into());
            p.sanitize();
            assert!(p.layers[0].video.is_none() && p.layers[1].audio.is_none(), "{bad}");
        }
        let good = video(false, 24.0, 48);
        for v in [VideoRef { rate: 0.0, ..good.clone() }, VideoRef { rate: f32::NAN, ..good.clone() }, VideoRef { frames: 9001, ..good.clone() }, VideoRef { start: 48, ..good.clone() }, VideoRef { base_fps: 0, per_frame: true, ..good.clone() }, VideoRef { base_fps: 121, ..good.clone() }] {
            let mut p = video_project(good.clone());
            p.layers[0].video = Some(v);
            p.sanitize();
            assert!(p.layers[0].video.is_none());
        }
    }

    #[test]
    fn video_is_saved_and_projects_without_it_gain_no_new_fields() {
        let p = video_project(video(false, 24.0, 48));
        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.layers[0].video, p.layers[0].video);
        assert_eq!(back.layers[1].audio, p.layers[1].audio);
        let mut old = Project::demo();
        let mut sound = Layer::new("voz");
        sound.kind = LayerKind::Audio;
        sound.audio = Some(AudioRef { name: "voz".into(), ..Default::default() });
        old.layers.push(sound);
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("\"video"), "{text}");
    }

    #[test]
    fn rebuilding_the_animatic_keeps_the_video_layers() {
        let mut p = Project::demo();
        p.storyboard.push(Panel { title: "Plano".into(), dur: 1.0, ..Default::default() });
        let built = p.build_animatic();
        let i = p.set_animatic(built).unwrap();
        let id = p.layers[i].precomp.unwrap();
        let mut over = Layer::new("toma");
        over.kind = LayerKind::Video;
        over.video = Some(video(false, 24.0, 48));
        p.comps.iter_mut().find(|c| c.id == id).unwrap().layers.insert(0, over);
        assert!(p.refresh_animatic());
        assert!(p.comp(id).unwrap().layers.iter().any(|l| l.kind == LayerKind::Video));
    }
}
