//! Transformaciones modales estilo Blender (Issue #217): G mueve, S escala y R gira la capa activa (modo objeto) o lo elegido
//! (trazos vectoriales o una zona de píxeles, en modo edición).
//! El ratón maneja el valor; X, Y o Z fijan el eje (Mayús + eje lo excluye); escribir un número fija el valor exacto;
//! clic o Intro acepta, Esc o clic derecho cancela. Un solo paso de deshacer por operación.
//!
//! La lógica pura (ejes, números, cálculo del valor a partir del ratón y su aplicación a una clave) vive arriba y
//! tiene pruebas; el pegamento con la aplicación va debajo.

use super::*;
use crate::tracks::Tracks;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Move,
    Scale,
    Rotate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn idx(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        ["X", "Y", "Z"][self.idx()]
    }
}

/// El valor que calcula la operación en este momento.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Value {
    /// Desplazamiento en X, Y y Z (Z = profundidad).
    Move([f32; 3]),
    /// Factor de escala y en qué ejes se aplica (los tres = escala pareja).
    Scale { f: f32, axes: [bool; 3] },
    /// Giro en grados alrededor de un eje.
    Rotate { axis: Axis, deg: f32 },
}

/// Lo que hace falta para pasar del ratón al valor: todo en un mismo espacio (la escena en el visor 2D, la pantalla en la vista 3D).
pub(super) struct Geo {
    /// Cuánto se mueve el puntero por cada unidad de X, Y y Z de la capa.
    pub basis: [Vec2; 3],
    pub pivot: Vec2,
    pub start: Vec2,
    pub cur: Vec2,
}

/// Estado de una transformación en curso (sin nada de la aplicación: se prueba sola).
#[derive(Clone, Debug)]
pub(super) struct Modal {
    pub kind: Kind,
    pub axis: Option<Axis>,
    pub exclude: bool,
    /// Lo escrito con el teclado.
    pub num: String,
    /// ¿La capa tiene eje Z (3D o cámara)?
    pub three_d: bool,
    /// Modo edición: se transforma lo elegido dentro del dibujo (sin eje Z ni propiedades 3D).
    pub edit: bool,
    last_ang: Option<f32>,
    acc: f32,
}

/// Número escrito: acepta coma o punto decimal. Vacío, «-» o «.» no valen todavía.
pub(super) fn parse_num(s: &str) -> Option<f32> {
    let t = s.replace(',', ".");
    if !t.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    t.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Un número como lo escribe una persona de habla hispana: coma decimal y sin ceros de más (salvo `fixed`).
pub(super) fn fmt_num(v: f32, decimals: usize, fixed: bool) -> String {
    let mut s = format!("{:.*}", decimals, v);
    if !fixed && s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if s == "-0" {
        s = "0".into();
    }
    s.replace('.', ",")
}

fn wrap_pi(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    a - TAU * ((a + PI) / TAU).floor()
}

/// Cuánto se mueve el puntero por cada unidad de cada eje, a partir de `d` (desplazamiento del puntero), para los ejes activos.
fn solve_move(axes: [bool; 3], basis: [Vec2; 3], d: Vec2) -> [f32; 3] {
    let on: Vec<usize> = (0..3).filter(|i| axes[*i]).collect();
    let mut out = [0.0; 3];
    let along = |e: Vec2| if e.length_sq() < 1e-9 { 0.0 } else { d.dot(e) / e.length_sq() };
    match on.as_slice() {
        [a] => out[*a] = along(basis[*a]),
        [a, b] => {
            let (ea, eb) = (basis[*a], basis[*b]);
            let det = ea.x * eb.y - ea.y * eb.x;
            // Dos ejes casi paralelos en pantalla (p. ej. mirando de canto): no se puede repartir; manda el más largo.
            if det.abs() < 0.05 * ea.length() * eb.length() || det.abs() < 1e-9 {
                let m = if ea.length_sq() >= eb.length_sq() { *a } else { *b };
                out[m] = along(basis[m]);
            } else {
                out[*a] = (d.x * eb.y - d.y * eb.x) / det;
                out[*b] = (ea.x * d.y - ea.y * d.x) / det;
            }
        }
        _ => {}
    }
    out
}

impl Modal {
    pub(super) fn new(kind: Kind, three_d: bool) -> Self {
        Modal { kind, axis: None, exclude: false, num: String::new(), three_d, edit: false, last_ang: None, acc: 0.0 }
    }

    /// La de modo edición: sin eje Z; escalar sí admite X e Y por separado.
    pub(super) fn new_edit(kind: Kind) -> Self {
        Modal { edit: true, ..Modal::new(kind, false) }
    }

    /// Pulsa X, Y o Z (con Mayús, excluye ese eje). `Err` dice por qué no vale.
    pub(super) fn press_axis(&mut self, axis: Axis, shift: bool) -> Result<(), &'static str> {
        if axis == Axis::Z && !self.three_d {
            return Err(match (self.edit, self.kind) {
                (true, Kind::Rotate) => "En modo edición se gira solo en el plano: no hace falta eje",
                (true, _) => "En modo edición no hay eje Z: usa X o Y",
                _ => "Z solo existe en capas 3D: esta capa es 2D",
            });
        }
        match self.kind {
            Kind::Rotate => {
                if axis != Axis::Z && !self.three_d {
                    return Err(if self.edit { "En modo edición se gira solo en el plano" } else { "Esta capa es 2D: gira solo en el plano (Z)" });
                }
                if shift {
                    return Err("Al girar elige un solo eje: X, Y o Z (Mayús no se usa)");
                }
            }
            Kind::Scale if axis != Axis::Z && !self.three_d && !self.edit => {
                return Err("Esta capa es 2D: la escala es pareja en X e Y");
            }
            _ => {}
        }
        self.axis = Some(axis);
        self.exclude = shift;
        Ok(())
    }

    /// Un carácter escrito (dígitos, punto o coma, y «-» que cambia el signo).
    pub(super) fn type_char(&mut self, c: char) {
        match c {
            '0'..='9' if self.num.len() < 12 => self.num.push(c),
            '.' | ',' if !self.num.contains(['.', ',']) && self.num.len() < 12 => self.num.push('.'),
            '-' => {
                if let Some(rest) = self.num.strip_prefix('-') {
                    self.num = rest.to_string();
                } else {
                    self.num.insert(0, '-');
                }
            }
            _ => {}
        }
    }

    pub(super) fn backspace(&mut self) {
        self.num.pop();
    }

    pub(super) fn number(&self) -> Option<f32> {
        parse_num(&self.num)
    }

    /// Ejes sobre los que actúa ahora la operación.
    pub(super) fn axes(&self) -> [bool; 3] {
        let one = |a: Axis| {
            let mut v = [false; 3];
            v[a.idx()] = true;
            v
        };
        match (self.kind, self.axis) {
            (Kind::Rotate, a) => one(a.unwrap_or(Axis::Z)),
            // Con un número y sin eje, mover va por X (como G, 200 en Blender).
            (Kind::Move, None) if self.number().is_some() => one(Axis::X),
            (Kind::Move, None) => [true, true, false],
            (Kind::Scale, None) => [true; 3],
            (_, Some(a)) if !self.exclude => one(a),
            (_, Some(a)) => {
                let mut v = [true, true, self.three_d];
                v[a.idx()] = false;
                v
            }
        }
    }

    /// El valor actual según el ratón (o el número escrito, que manda).
    pub(super) fn value(&mut self, g: &Geo) -> Value {
        let n = self.number();
        let axes = self.axes();
        match self.kind {
            Kind::Move => {
                let mut v = match n {
                    Some(n) => [n; 3],
                    None => solve_move(axes, g.basis, g.cur - g.start),
                };
                for i in 0..3 {
                    if !axes[i] {
                        v[i] = 0.0;
                    }
                }
                Value::Move(v)
            }
            Kind::Scale => {
                let f = n.unwrap_or_else(|| {
                    let (a, b) = ((g.start - g.pivot).length(), (g.cur - g.pivot).length());
                    if a < 1e-3 {
                        1.0
                    } else {
                        b / a
                    }
                });
                Value::Scale { f, axes }
            }
            Kind::Rotate => {
                let ang = |p: Vec2| (p - g.pivot).y.atan2((p - g.pivot).x);
                let last = *self.last_ang.get_or_insert_with(|| ang(g.start));
                let a = ang(g.cur);
                if (g.cur - g.pivot).length() > 1e-3 {
                    self.acc += wrap_pi(a - last);
                    self.last_ang = Some(a);
                }
                let axis = self.axis.unwrap_or(Axis::Z);
                Value::Rotate { axis, deg: n.unwrap_or_else(|| self.acc.to_degrees()) }
            }
        }
    }

    /// El rótulo del visor y de la barra de estado: «Mover X: 200 px», «Escalar: 1,50», «Girar Z: 30°».
    pub(super) fn label(&self, v: &Value) -> String {
        let typed = self.number().is_some() || !self.num.is_empty();
        let raw = self.num.replace('.', ",");
        let names = |axes: [bool; 3]| {
            let n: Vec<&str> = [Axis::X, Axis::Y, Axis::Z].iter().filter(|a| axes[a.idx()]).map(|a| a.name()).collect();
            n.join("/")
        };
        match v {
            Value::Move(d) => {
                let axes = self.axes();
                let title = if self.axis.is_some() || typed { format!("Mover {}", names(axes)) } else { "Mover".to_string() };
                let val = if typed {
                    raw
                } else {
                    (0..3).filter(|i| axes[*i]).map(|i| fmt_num(d[i], 1, false)).collect::<Vec<_>>().join(", ")
                };
                format!("{title}: {val} px")
            }
            Value::Scale { f, axes } => {
                let title = if self.axis.is_some() { format!("Escalar {}", names(*axes)) } else { "Escalar".to_string() };
                format!("{title}: {}", if typed { raw } else { fmt_num(*f, 2, true) })
            }
            Value::Rotate { axis, deg } => format!("Girar {}: {}°", axis.name(), if typed { raw } else { fmt_num(*deg, 1, false) }),
        }
    }
}

/// Aplica el valor a la clave de partida (modo objeto). Las propiedades 3D (escala por eje, rotación X/Y, profundidad)
/// solo se tocan en capas 3D.
pub(super) fn apply_obj(base: &XKey, v: &Value, three_d: bool) -> XKey {
    let mut t = *base;
    match *v {
        Value::Move(d) => {
            t.x = base.x + d[0];
            t.y = base.y + d[1];
            if three_d {
                t.dz = base.dz + d[2];
            }
        }
        Value::Scale { f, axes } => {
            if base.s.abs() < 1e-6 {
                return t;
            }
            let uniform = axes.iter().all(|a| *a) || !three_d;
            let mut fx = 1.0;
            if axes[0] || uniform {
                t.s = (base.s * f).clamp(0.05, 20.0);
                fx = t.s / base.s;
            }
            if !uniform {
                // Escala Y y Z guardan una proporción respecto a X: lo que no se escala compensa el cambio de X.
                let fy = if axes[1] { f } else { 1.0 };
                let fz = if axes[2] { f } else { 1.0 };
                t.sp.ky = (base.sp.ky * fy / fx).clamp(0.01, 100.0);
                t.sp.kz = (base.sp.kz * fz / fx).clamp(0.01, 100.0);
            }
        }
        Value::Rotate { axis, deg } => match axis {
            Axis::Z => t.r = base.r + deg,
            Axis::X => t.sp.rx = base.sp.rx + deg,
            Axis::Y => t.sp.ry = base.sp.ry + deg,
        },
    }
    t
}

/// ¿Este valor deja todo como estaba?
pub(super) fn is_identity(v: &Value) -> bool {
    match *v {
        Value::Move(d) => d == [0.0; 3],
        Value::Scale { f, .. } => f == 1.0,
        Value::Rotate { deg, .. } => deg == 0.0,
    }
}

/// Factor de escala de un trazo por eje (X, Y): sin cero (una escala 0 aplastaría el trazo) pero con signo (negativo = espejo).
fn stroke_factors(f: f32, axes: [bool; 3]) -> (f32, f32) {
    let f = if f.abs() < 0.01 { 0.01_f32.copysign(f) } else { f };
    (if axes[0] { f } else { 1.0 }, if axes[1] { f } else { 1.0 })
}

/// Aplica el valor a un trazo (modo edición; `pivot` en coordenadas del dibujo). X/Y/Z de giro y la profundidad no existen aquí.
pub(super) fn apply_stroke(s: &mut Stroke, v: &Value, pivot: [f32; 2]) {
    match *v {
        Value::Move(d) => s.translate(d[0], d[1]),
        Value::Scale { f, axes } => {
            let (sx, sy) = stroke_factors(f, axes);
            s.scale_about(pivot, sx, sy);
        }
        Value::Rotate { deg, .. } => s.rotate_about(pivot, deg),
    }
}

/// El mismo valor como transformación de una zona de píxeles (se suma a la de partida de la zona levantada).
pub(super) fn raster_delta(v: &Value, pivot: [f32; 2]) -> tiny_skia::Transform {
    use tiny_skia::Transform;
    match *v {
        Value::Move(d) => Transform::from_translate(d[0], d[1]),
        Value::Scale { f, axes } => {
            let (sx, sy) = stroke_factors(f, axes);
            Transform::from_translate(-pivot[0], -pivot[1]).post_scale(sx, sy).post_translate(pivot[0], pivot[1])
        }
        Value::Rotate { deg, .. } => Transform::from_rotate_at(deg, pivot[0], pivot[1]),
    }
}

/// Cierra una operación: el único paso de deshacer (el proyecto de antes de empezar), y ninguno si no cambió nada.
pub(super) fn finish(pre: Project, changed: bool) -> Option<Project> {
    changed.then_some(pre)
}

/// Base de ejes del visor 2D (en unidades de la escena): X a la derecha, Y hacia abajo y Z en diagonal (más lejos = arriba a la derecha).
pub(super) const BASIS_2D: [Vec2; 3] = [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.5, -0.5)];

/// Direcciones en pantalla de los tres ejes (las guías), a partir de la base.
pub(super) fn dirs(basis: [Vec2; 3]) -> [Vec2; 3] {
    basis.map(|b| if b.length() > 1e-6 { b.normalized() } else { Vec2::ZERO })
}

/// Lo que la operación modifica y de dónde parte (para recalcular siempre desde el principio, sin acumular redondeos).
pub(super) enum Base {
    Obj { key: XKey, tracks: Tracks },
    /// Trazos elegidos (índice y trazo de partida) y el centro de su caja, en coordenadas del dibujo.
    Strokes { items: Vec<(usize, Stroke)>, pivot: [f32; 2] },
    /// Zona de píxeles levantada: centro de la zona, la zona elegida antes y la transformación de partida de la zona levantada.
    Raster { pivot: [f32; 2], saved: Option<(String, [i32; 4])>, xf0: tiny_skia::Transform },
}

pub(super) struct Session {
    pub m: Modal,
    pre: Project,
    base: Base,
    cl: usize,
    frame: u32,
    in3d: bool,
    /// Dónde estaba el puntero al empezar (en el espacio del visor).
    start: Option<Vec2>,
    /// Base de ejes y pivote del primer cuadro: se congelan para que el valor no dependa de lo que ya cambió la operación.
    frozen: Option<([Vec2; 3], Vec2)>,
    last_cur: Vec2,
    last_seen: u64,
    changed: bool,
    value: Option<Value>,
}

/// Lo que el visor le da a la operación cada cuadro.
pub(super) struct ModalIn {
    pub cur: Option<Vec2>,
    pub pivot: Vec2,
    pub basis: [Vec2; 3],
}

/// Toma la pulsación de una tecla de eje: `Some(true)` con Mayús, `Some(false)` sin ella. Se prueba primero con Mayús porque
/// egui compara «lógicamente» y un patrón sin Mayús también casa con la tecla pulsada con Mayús (así Mayús + eje nunca llegaba).
fn take_axis_key(ctx: &egui::Context, key: Key) -> Option<bool> {
    if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, key)) {
        Some(true)
    } else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
        Some(false)
    } else {
        None
    }
}

impl LeonApp {
    /// ¿La operación en curso es sobre lo elegido (modo edición)?
    pub(super) fn modal_edit(&self) -> bool {
        self.modal.as_ref().is_some_and(|s| s.m.edit)
    }

    /// ¿Hay una transformación modal en curso?
    pub(super) fn modal_on(&self) -> bool {
        self.modal.is_some()
    }

    /// Empieza G, S o R sobre la capa activa. Solo con el puntero sobre el visor.
    pub(super) fn modal_start(&mut self, kind: Kind) {
        if self.modal.is_some() || self.frame_no.saturating_sub(self.viewer_seen.0) > 1 || !self.viewer_seen.1 {
            return;
        }
        let (locked, visible, lk, is3d) = {
            let l = self.layer();
            (l.locked, l.visible, l.kind, l.is3d || l.kind == LayerKind::Camera)
        };
        if locked {
            self.say("La capa está bloqueada: desbloquéala con el candado del Xsheet");
            return;
        }
        if !visible {
            self.say("La capa está oculta: muéstrala con el ojo del Xsheet");
            return;
        }
        if lk == LayerKind::Audio {
            self.say("Esta capa no tiene imagen que transformar");
            return;
        }
        let mut m = Modal::new(kind, is3d);
        let base = if self.obj_mode {
            let key = self.layer().transform_at(self.frame);
            Base::Obj { key, tracks: self.layer().tracks.clone() }
        } else {
            if self.view3d {
                self.say("Cierra la vista 3D para transformar trazos o píxeles: se editan en el visor 2D");
                return;
            }
            m = Modal::new_edit(kind);
            if lk == LayerKind::Bitmap {
                let saved = self.rsel.clone();
                let Some(b) = self.rsel_rect() else {
                    self.say("Elige una zona de píxeles primero: arrástrala con la herramienta Seleccionar o pulsa Ctrl+A");
                    return;
                };
                let Some(xf0) = self.rsel_modal_begin() else {
                    self.say("No hay píxeles que transformar aquí");
                    return;
                };
                Base::Raster { pivot: [(b[0] + b[2]) as f32 * 0.5, (b[1] + b[3]) as f32 * 0.5], saved, xf0 }
            } else {
                self.validate_pick();
                let items: Vec<(usize, Stroke)> = self
                    .layer()
                    .drawing_at(self.frame)
                    .map(|d| self.picked.iter().filter_map(|i| d.strokes.get(*i).map(|s| (*i, s.clone()))).collect())
                    .unwrap_or_default();
                let Some(b) = self.picked_bounds().filter(|_| !items.is_empty()) else {
                    self.say("Elige trazos primero con la herramienta Seleccionar (clic o recuadro)");
                    return;
                };
                Base::Strokes { items, pivot: [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5] }
            }
        };
        self.playing = false;
        self.modal = Some(Session {
            m,
            pre: self.project.clone(),
            base,
            cl: self.cl,
            frame: self.frame,
            in3d: self.view3d,
            start: None,
            frozen: None,
            last_cur: Vec2::ZERO,
            last_seen: self.frame_no,
            changed: false,
            value: None,
        });
        self.say(match kind {
            Kind::Move => "Mover: mueve el ratón, X/Y/Z fijan el eje, escribe un número; clic o Intro acepta, Esc cancela",
            Kind::Scale => "Escalar: mueve el ratón, X/Y/Z fijan el eje, escribe un factor; clic o Intro acepta, Esc cancela",
            Kind::Rotate => "Girar: mueve el ratón, X/Y/Z fijan el eje, escribe los grados; clic o Intro acepta, Esc cancela",
        });
    }

    /// Teclado mientras dura la operación: ejes, números, Intro (acepta) y Esc (cancela). Todo lo demás espera.
    pub(super) fn modal_keys(&mut self, ctx: &egui::Context) {
        // Si el visor dejó de dibujarse (otra sala, otro hueco), no hay a qué aplicar el ratón: se cancela.
        if self.modal.as_ref().is_some_and(|s| self.frame_no.saturating_sub(s.last_seen) > 2) {
            self.modal_cancel("Cancelado");
            return;
        }
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::NONE, Key::Escape) {
            self.modal_cancel("Cancelado");
            return;
        }
        if k(Modifiers::NONE, Key::Enter) {
            self.modal_commit();
            return;
        }
        let mut msg = None;
        if let Some(s) = self.modal.as_mut() {
            for (key, ax) in [(Key::X, Axis::X), (Key::Y, Axis::Y), (Key::Z, Axis::Z)] {
                if let Some(shift) = take_axis_key(ctx, key) {
                    if let Err(e) = s.m.press_axis(ax, shift) {
                        msg = Some(e);
                    }
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
                s.m.backspace();
            }
            let typed: Vec<char> = ctx.input(|i| {
                i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.chars().collect::<Vec<_>>()) } else { None }).flatten().collect()
            });
            for c in typed {
                s.m.type_char(c);
            }
        }
        if let Some(m) = msg {
            self.say(m);
        }
    }

    /// Un cuadro de la operación: calcula el valor con el ratón y lo aplica desde la clave de partida.
    pub(super) fn modal_step(&mut self, ctx: &egui::Context, inp: ModalIn) {
        let Some(mut s) = self.modal.take() else { return };
        s.last_seen = self.frame_no;
        if s.in3d != self.view3d || s.cl != self.cl || s.frame != self.frame || s.cl >= self.project.layers.len() {
            self.modal = Some(s);
            self.modal_cancel("Cancelado");
            return;
        }
        let cur = inp.cur.unwrap_or(s.last_cur);
        s.last_cur = cur;
        let start = *s.start.get_or_insert(cur);
        let (basis, pivot) = *s.frozen.get_or_insert((inp.basis, inp.pivot));
        let geo = if s.m.edit {
            // Lo elegido vive en las coordenadas del dibujo: el puntero se pasa de la escena al dibujo de la capa.
            let local = |p: Vec2| Vec2::from(self.local([p.x, p.y]));
            let pv = match &s.base {
                Base::Strokes { pivot, .. } | Base::Raster { pivot, .. } => Vec2::new(pivot[0], pivot[1]),
                Base::Obj { .. } => pivot,
            };
            Geo { basis: [Vec2::X, Vec2::Y, Vec2::ZERO], pivot: pv, start: local(start), cur: local(cur) }
        } else {
            Geo { basis, pivot, start, cur }
        };
        let v = s.m.value(&geo);
        match &s.base {
            Base::Obj { key, tracks } => {
                let t = apply_obj(key, &v, s.m.three_d);
                let layer = &mut self.project.layers[s.cl];
                layer.tracks = tracks.clone();
                if t != *key {
                    layer.tracks.set_changed(s.frame, &t, key);
                }
                s.changed = layer.tracks != *tracks;
            }
            Base::Strokes { items, pivot } => {
                if let Some(mut d) = self.project.layers[s.cl].drawing_at_mut(s.frame) {
                    for (i, base) in items {
                        if let Some(st) = d.strokes.get_mut(*i) {
                            *st = base.clone();
                            apply_stroke(st, &v, *pivot);
                        }
                    }
                }
                s.changed = !is_identity(&v);
            }
            Base::Raster { pivot, xf0, .. } => {
                let (pivot, xf0) = (*pivot, *xf0);
                self.rsel_modal_apply(xf0, raster_delta(&v, pivot));
                s.changed = !is_identity(&v);
            }
        }
        s.value = Some(v);
        self.meta_skip = true;
        self.say(s.m.label(&v));
        let (click, cancel) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.secondary_pressed()));
        self.modal = Some(s);
        if cancel {
            self.modal_cancel("Cancelado");
        } else if click {
            self.modal_commit();
        }
    }

    /// Acepta: un solo paso de deshacer con el proyecto de antes de empezar.
    pub(super) fn modal_commit(&mut self) {
        let Some(s) = self.modal.take() else { return };
        let label = s.value.map(|v| s.m.label(&v));
        self.rdrag = None;
        if let Some(pre) = finish(s.pre, s.changed) {
            self.push_undo(pre);
        }
        self.meta_skip = true;
        self.changed = false;
        self.say(label.map_or("Aplicado".to_string(), |l| format!("Aplicado · {l}")));
    }

    /// Cancela: el proyecto vuelve exactamente a como estaba.
    pub(super) fn modal_cancel(&mut self, msg: &str) {
        let Some(s) = self.modal.take() else { return };
        if let Base::Raster { saved, .. } = s.base {
            // La zona levantada se suelta y la elegida vuelve a su sitio.
            self.rdrag = None;
            self.rsel = saved;
        }
        self.project = s.pre;
        self.meta_skip = true;
        self.changed = false;
        self.say(msg);
    }

    /// Rótulo de la operación en el visor y, si hay, las guías de eje que pasan por el pivote.
    pub(super) fn paint_modal(&self, painter: &egui::Painter, rect: Rect, guide: Option<(Pos2, [Vec2; 3])>) {
        let Some(s) = &self.modal else { return };
        let Some(v) = s.value else { return };
        if let (Some((c, dirs)), Some(_)) = (guide, s.start) {
            let axes = s.m.axes();
            let cols = [view3d::AX_RED, view3d::AX_GREEN, view3d::AX_BLUE];
            let show = if s.m.axis.is_some() { axes } else { [false; 3] };
            for i in 0..3 {
                if show[i] && dirs[i] != Vec2::ZERO {
                    let far = rect.size().max_elem() * 2.0;
                    painter.with_clip_rect(rect).line_segment([c - dirs[i] * far, c + dirs[i] * far], stk(1.0, with_alpha(cols[i], 0.8)));
                }
            }
        }
        let galley = painter.layout_no_wrap(s.m.label(&v), FontId::proportional(13.0), TX);
        let size = galley.size() + Vec2::new(20.0, 10.0);
        let r = Rect::from_min_size(Pos2::new(rect.center().x - size.x / 2.0, rect.max.y - 70.0), size);
        painter.rect_filled(r, 8.0, Color32::from_black_alpha(190));
        painter.rect_stroke(r, 8.0, stk(1.0, ACCENT), EStrokeKind::Inside);
        painter.galley(r.min + Vec2::new(10.0, 5.0), galley, TX);
        painter.text(Pos2::new(r.center().x, r.max.y + 4.0), Align2::CENTER_TOP, "Clic o Intro: aceptar   ·   Esc o clic derecho: cancelar", FontId::proportional(10.5), MU);
    }

    /// Guía y base de ejes para el visor 2D: X a la derecha, Y hacia abajo y Z en diagonal (más lejos = arriba a la derecha).
    pub(super) fn modal_in_2d(&self, cur: Option<Vec2>) -> ModalIn {
        let p = self.project.pivot_at(self.cl, self.frame);
        ModalIn { cur, pivot: Vec2::new(p[0], p[1]), basis: BASIS_2D }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Interp, Layer};
    use crate::tracks::Prop;

    const ID: [Vec2; 3] = BASIS_2D;

    fn geo(start: Vec2, cur: Vec2) -> Geo {
        Geo { basis: ID, pivot: Vec2::ZERO, start, cur }
    }

    #[test]
    fn los_numeros_se_leen_con_coma_o_punto() {
        assert_eq!(parse_num("200"), Some(200.0));
        assert_eq!(parse_num("-1,5"), Some(-1.5));
        assert_eq!(parse_num("2.25"), Some(2.25));
        assert_eq!(parse_num(""), None);
        assert_eq!(parse_num("-"), None);
        assert_eq!(parse_num("."), None);
        assert_eq!(parse_num("-."), None);
    }

    #[test]
    fn escribir_numeros_admite_un_decimal_y_cambia_el_signo() {
        let mut m = Modal::new(Kind::Move, false);
        for c in "1.2.5".chars() {
            m.type_char(c);
        }
        assert_eq!(m.num, "1.25");
        m.type_char('-');
        assert_eq!(m.num, "-1.25");
        m.type_char('-');
        assert_eq!(m.num, "1.25");
        m.type_char('x');
        assert_eq!(m.num, "1.25");
        m.backspace();
        m.backspace();
        m.backspace();
        assert_eq!(m.num, "1");
    }

    #[test]
    fn una_capa_2d_rechaza_z_y_los_ejes_que_no_tiene() {
        for k in [Kind::Move, Kind::Scale, Kind::Rotate] {
            let mut m = Modal::new(k, false);
            assert!(m.press_axis(Axis::Z, false).is_err(), "{k:?}: Z en 2D");
            assert!(m.press_axis(Axis::Z, true).is_err(), "{k:?}: Mayús+Z en 2D");
            assert_eq!(m.axis, None);
        }
        let mut m = Modal::new(Kind::Rotate, false);
        assert!(m.press_axis(Axis::X, false).is_err(), "en 2D girar es solo en el plano");
        let mut m = Modal::new(Kind::Scale, false);
        assert!(m.press_axis(Axis::Y, false).is_err(), "en 2D la escala es pareja");
        let mut m = Modal::new(Kind::Move, false);
        assert!(m.press_axis(Axis::X, false).is_ok());
    }

    #[test]
    fn en_3d_valen_los_tres_ejes_y_mayus_excluye() {
        let mut m = Modal::new(Kind::Move, true);
        m.press_axis(Axis::Z, false).unwrap();
        assert_eq!(m.axes(), [false, false, true]);
        m.press_axis(Axis::X, true).unwrap();
        assert_eq!(m.axes(), [false, true, true], "Mayús+X bloquea los otros dos: se mueve en Y y Z");
        // Pulsar el mismo eje otra vez no cambia nada.
        m.press_axis(Axis::X, true).unwrap();
        assert_eq!(m.axes(), [false, true, true]);
        // En 2D, Mayús+X deja solo Y.
        let mut m2 = Modal::new(Kind::Move, false);
        m2.press_axis(Axis::X, true).unwrap();
        assert_eq!(m2.axes(), [false, true, false]);
        // Girar: sin eje es Z; con eje, ese solo, y Mayús no vale.
        let mut r = Modal::new(Kind::Rotate, true);
        assert_eq!(r.axes(), [false, false, true]);
        assert!(r.press_axis(Axis::X, true).is_err());
        r.press_axis(Axis::Y, false).unwrap();
        assert_eq!(r.axes(), [false, true, false]);
    }

    #[test]
    fn mover_con_el_raton_libre_y_con_eje() {
        let (a, b) = (Vec2::new(10.0, 10.0), Vec2::new(40.0, 0.0));
        let mut m = Modal::new(Kind::Move, false);
        assert_eq!(m.value(&geo(a, b)), Value::Move([30.0, -10.0, 0.0]));
        m.press_axis(Axis::X, false).unwrap();
        assert_eq!(m.value(&geo(a, b)), Value::Move([30.0, 0.0, 0.0]));
        let mut m = Modal::new(Kind::Move, false);
        m.press_axis(Axis::Y, false).unwrap();
        assert_eq!(m.value(&geo(a, b)), Value::Move([0.0, -10.0, 0.0]));
    }

    #[test]
    fn el_numero_escrito_manda_sobre_el_raton() {
        let (a, b) = (Vec2::ZERO, Vec2::new(5.0, 5.0));
        let mut m = Modal::new(Kind::Move, false);
        m.press_axis(Axis::X, false).unwrap();
        for c in "200".chars() {
            m.type_char(c);
        }
        let v = m.value(&geo(a, b));
        assert_eq!(v, Value::Move([200.0, 0.0, 0.0]));
        assert_eq!(m.label(&v), "Mover X: 200 px");
        // Sin eje, G + número mueve en X.
        let mut m = Modal::new(Kind::Move, false);
        m.type_char('7');
        assert_eq!(m.value(&geo(a, b)), Value::Move([7.0, 0.0, 0.0]));
        // Mayús+eje con número: el mismo valor en los dos ejes que quedan.
        let mut m = Modal::new(Kind::Move, true);
        m.press_axis(Axis::Z, true).unwrap();
        m.type_char('3');
        assert_eq!(m.value(&geo(a, b)), Value::Move([3.0, 3.0, 0.0]));
    }

    #[test]
    fn mover_proyecta_el_eje_en_pantalla() {
        // Vista 3D: una unidad de X son 2 px a la derecha; mover el puntero 20 px son 10 unidades.
        let g = Geo { basis: [Vec2::new(2.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(0.0, -1.0)], pivot: Vec2::ZERO, start: Vec2::ZERO, cur: Vec2::new(20.0, 7.0) };
        let mut m = Modal::new(Kind::Move, true);
        m.press_axis(Axis::X, false).unwrap();
        assert_eq!(m.value(&g), Value::Move([10.0, 0.0, 0.0]));
        // Mayús+X en un plano Y/Z con ejes no paralelos: reparte el desplazamiento.
        let g = Geo { basis: [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(1.0, -1.0)], pivot: Vec2::ZERO, start: Vec2::ZERO, cur: Vec2::new(5.0, 3.0) };
        let mut m = Modal::new(Kind::Move, true);
        m.press_axis(Axis::X, true).unwrap();
        // ty*(0,1) + tz*(1,-1) = (5,3)  ->  tz = 5, ty = 8
        match m.value(&g) {
            Value::Move(d) => assert!((d[1] - 8.0).abs() < 1e-4 && (d[2] - 5.0).abs() < 1e-4 && d[0] == 0.0, "{d:?}"),
            v => panic!("{v:?}"),
        }
        // Dos ejes paralelos en pantalla (de canto): no explota, manda el más largo.
        let g = Geo { basis: [Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.001), Vec2::new(0.0, 0.0)], pivot: Vec2::ZERO, start: Vec2::ZERO, cur: Vec2::new(4.0, 9.0) };
        let mut m = Modal::new(Kind::Move, false);
        match m.value(&g) {
            Value::Move(d) => assert!(d.iter().all(|x| x.is_finite()) && d[0] == 4.0, "{d:?}"),
            v => panic!("{v:?}"),
        }
    }

    #[test]
    fn escalar_es_la_razon_de_distancias_al_pivote() {
        let mut m = Modal::new(Kind::Scale, false);
        let v = m.value(&geo(Vec2::new(10.0, 0.0), Vec2::new(0.0, 15.0)));
        assert_eq!(v, Value::Scale { f: 1.5, axes: [true; 3] });
        assert_eq!(m.label(&v), "Escalar: 1,50");
        for c in "2.5".chars() {
            m.type_char(c);
        }
        assert_eq!(m.value(&geo(Vec2::new(10.0, 0.0), Vec2::new(0.0, 15.0))), Value::Scale { f: 2.5, axes: [true; 3] });
        // Empezar justo sobre el pivote no divide por cero.
        let mut m = Modal::new(Kind::Scale, false);
        assert_eq!(m.value(&geo(Vec2::ZERO, Vec2::new(30.0, 0.0))), Value::Scale { f: 1.0, axes: [true; 3] });
    }

    #[test]
    fn girar_acumula_vueltas_sin_saltar_en_los_180_grados() {
        let mut m = Modal::new(Kind::Rotate, false);
        let at = |deg: f32| Vec2::new(deg.to_radians().cos(), deg.to_radians().sin()) * 50.0;
        let start = at(0.0);
        let mut last = 0.0;
        for d in [60.0, 120.0, 170.0, 190.0, 250.0] {
            match m.value(&geo(start, at(d))) {
                Value::Rotate { deg, .. } => last = deg,
                v => panic!("{v:?}"),
            }
        }
        assert!((last - 250.0).abs() < 0.01, "pasó de 180° sin saltar: {last}");
        let v = Value::Rotate { axis: Axis::Z, deg: 30.0 };
        assert_eq!(Modal::new(Kind::Rotate, false).label(&v), "Girar Z: 30°");
    }

    fn key3d() -> XKey {
        XKey { x: 10.0, y: 20.0, r: 5.0, s: 2.0, ..XKey::default() }
    }

    #[test]
    fn aplicar_mover_escalar_y_girar_a_la_clave() {
        let b = key3d();
        let t = apply_obj(&b, &Value::Move([5.0, -5.0, 40.0]), true);
        assert_eq!((t.x, t.y, t.dz), (15.0, 15.0, 40.0));
        let t = apply_obj(&b, &Value::Move([5.0, -5.0, 40.0]), false);
        assert_eq!(t.dz, 0.0, "una capa 2D no cambia su profundidad");
        // Escala pareja: solo s.
        let t = apply_obj(&b, &Value::Scale { f: 1.5, axes: [true; 3] }, true);
        assert_eq!((t.s, t.sp.ky, t.sp.kz), (3.0, 1.0, 1.0));
        // Solo X: s crece y Y/Z compensan para quedar como estaban (s·ky constante).
        let t = apply_obj(&b, &Value::Scale { f: 2.0, axes: [true, false, false] }, true);
        assert_eq!((t.s, t.sp.ky, t.sp.kz), (4.0, 0.5, 0.5));
        // Solo Y: solo cambia la proporción Y.
        let t = apply_obj(&b, &Value::Scale { f: 3.0, axes: [false, true, false] }, true);
        assert_eq!((t.s, t.sp.ky, t.sp.kz), (2.0, 3.0, 1.0));
        // Mayús+Y (X y Z): s·ky no cambia.
        let t = apply_obj(&b, &Value::Scale { f: 1.5, axes: [true, false, true] }, true);
        assert!((t.s * t.sp.ky - 2.0).abs() < 1e-5 && (t.s * t.sp.kz - 3.0).abs() < 1e-5, "{:?}", t.sp);
        // El tope de escala se respeta.
        assert_eq!(apply_obj(&b, &Value::Scale { f: 100.0, axes: [true; 3] }, false).s, 20.0);
        // Girar: Z es la rotación de siempre; X e Y las rotaciones 3D.
        assert_eq!(apply_obj(&b, &Value::Rotate { axis: Axis::Z, deg: 30.0 }, false).r, 35.0);
        assert_eq!(apply_obj(&b, &Value::Rotate { axis: Axis::X, deg: 30.0 }, true).sp.rx, 30.0);
        assert_eq!(apply_obj(&b, &Value::Rotate { axis: Axis::Y, deg: -10.0 }, true).sp.ry, -10.0);
    }

    /// Recalcular desde las pistas de partida cada cuadro: muchas vueltas del ratón dejan lo mismo que una, y cancelar
    /// (volver al proyecto de antes) restaura todo; aceptar deja un solo paso de deshacer.
    #[test]
    fn recalcular_desde_la_partida_no_acumula_y_cancelar_restaura() {
        let mut p = Project::blank(400, 200, 24, 10);
        p.layers.clear();
        let mut l = Layer::new("a");
        l.is3d = true;
        l.tracks.set(Prop::Position, 0, [10.0, 0.0], Interp::Linear);
        p.layers.push(l);
        let pre = p.clone();
        let (key, tracks) = (p.layers[0].transform_at(3), p.layers[0].tracks.clone());
        let step = |p: &mut Project, d: f32| {
            let t = apply_obj(&key, &Value::Move([d, 0.0, 0.0]), true);
            p.layers[0].tracks = tracks.clone();
            if t != key {
                p.layers[0].tracks.set_changed(3, &t, &key);
            }
        };
        for d in [5.0, 50.0, -20.0, 100.0] {
            step(&mut p, d);
        }
        let mut once = pre.clone();
        step(&mut once, 100.0);
        assert!(p.layers[0].tracks == once.layers[0].tracks, "varias vueltas = una sola");
        assert_eq!(p.layers[0].transform_at(3).x, 110.0);
        assert!(p.layers[0].tracks != pre.layers[0].tracks);
        // Un solo paso de deshacer al aceptar.
        let restored = finish(pre.clone(), p.layers[0].tracks != pre.layers[0].tracks).expect("un paso de deshacer");
        // Sin cambios, ninguno.
        assert!(finish(pre.clone(), false).is_none());
        // Cancelar o deshacer: el proyecto de antes, idéntico.
        assert!(restored.layers[0].tracks == pre.layers[0].tracks);
        assert_eq!(restored.layers[0].transform_at(3).x, 10.0);
    }
    fn trazo(points: Vec<[f32; 2]>) -> Stroke {
        Stroke { kind: ShapeKind::Free, points, color: [0, 0, 0, 255], width: 4.0, closed: false, fill: None, pressure: Vec::new(), style: None, original: None, nodes: None }
    }

    #[test]
    fn en_edicion_no_hay_z_y_escalar_admite_x_e_y_pero_girar_solo_en_el_plano() {
        for k in [Kind::Move, Kind::Scale, Kind::Rotate] {
            let mut m = Modal::new_edit(k);
            let e = m.press_axis(Axis::Z, false).unwrap_err();
            assert!(e.contains("modo edición"), "{k:?}: {e}");
        }
        assert!(Modal::new_edit(Kind::Scale).press_axis(Axis::X, false).is_ok());
        assert!(Modal::new_edit(Kind::Move).press_axis(Axis::Y, true).is_ok());
        assert!(Modal::new_edit(Kind::Rotate).press_axis(Axis::X, false).is_err());
        assert!(Modal::new_edit(Kind::Rotate).press_axis(Axis::Z, false).is_err(), "Z no existe en edición ni al girar");
        assert_eq!(Modal::new_edit(Kind::Rotate).axes(), [false, false, true]);
    }

    #[test]
    fn aplicar_a_un_trazo_mueve_escala_y_gira_desde_la_partida() {
        let base = trazo(vec![[10.0, 10.0], [30.0, 10.0]]);
        let pivot = [20.0, 10.0];
        let mut s = base.clone();
        apply_stroke(&mut s, &Value::Move([5.0, -2.0, 0.0]), pivot);
        assert_eq!(s.points, vec![[15.0, 8.0], [35.0, 8.0]]);
        // Escala solo en X: la altura no cambia.
        let mut s = base.clone();
        apply_stroke(&mut s, &Value::Scale { f: 2.0, axes: [true, false, false] }, pivot);
        assert_eq!(s.points, vec![[0.0, 10.0], [40.0, 10.0]]);
        // Girar 90°: el segmento horizontal queda vertical alrededor del pivote.
        let mut s = base.clone();
        apply_stroke(&mut s, &Value::Rotate { axis: Axis::Z, deg: 90.0 }, pivot);
        assert!((s.points[0][0] - 20.0).abs() < 1e-4 && (s.points[0][1] - 0.0).abs() < 1e-4, "{:?}", s.points);
        // Recalcular desde la partida: cancelar es volver a clonar la partida, y una escala 0 no aplasta el trazo.
        let mut s = base.clone();
        apply_stroke(&mut s, &Value::Scale { f: 0.0, axes: [true; 3] }, pivot);
        assert!(s.points[0] != s.points[1]);
        assert_eq!(base.points, vec![[10.0, 10.0], [30.0, 10.0]], "la partida no cambia");
    }

    #[test]
    fn la_zona_de_pixeles_se_transforma_alrededor_de_su_centro() {
        let c = [50.0, 40.0];
        let map = |t: tiny_skia::Transform, p: [f32; 2]| {
            let mut pt = [tiny_skia::Point::from_xy(p[0], p[1])];
            t.map_points(&mut pt);
            [pt[0].x, pt[0].y]
        };
        let t = raster_delta(&Value::Scale { f: 2.0, axes: [true; 3] }, c);
        assert_eq!(map(t, c), c, "el centro queda fijo");
        assert_eq!(map(t, [60.0, 40.0]), [70.0, 40.0]);
        let t = raster_delta(&Value::Scale { f: 2.0, axes: [false, true, false] }, c);
        assert_eq!(map(t, [60.0, 50.0]), [60.0, 60.0]);
        let t = raster_delta(&Value::Rotate { axis: Axis::Z, deg: 180.0 }, c);
        let q = map(t, [60.0, 40.0]);
        assert!((q[0] - 40.0).abs() < 1e-3 && (q[1] - 40.0).abs() < 1e-3, "{q:?}");
        assert_eq!(map(raster_delta(&Value::Move([3.0, 4.0, 0.0]), c), [0.0, 0.0]), [3.0, 4.0]);
        assert!(is_identity(&Value::Move([0.0; 3])) && !is_identity(&Value::Scale { f: 1.5, axes: [true; 3] }));
    }

    /// Mayús + eje llega como «excluir» y el eje solo como «bloquear» (Issue #217).
    #[test]
    fn mayus_mas_eje_se_distingue_del_eje_solo() {
        let press = |mods: Modifiers| {
            let ctx = egui::Context::default();
            let mut out = None;
            let mut input = egui::RawInput::default();
            input.modifiers = mods;
            input.events.push(egui::Event::Key { key: Key::Z, physical_key: Some(Key::Z), pressed: true, repeat: false, modifiers: mods });
            let _ = ctx.run(input, |ctx| out = take_axis_key(ctx, Key::Z));
            out
        };
        assert_eq!(press(Modifiers::NONE), Some(false));
        assert_eq!(press(Modifiers::SHIFT), Some(true));
    }
}
