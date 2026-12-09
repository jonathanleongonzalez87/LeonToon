//! Pistas de animación de una capa (Issue #98, fase M1 de docs/editor-de-tiempo-montaje.md).
//!
//! Antes una capa tenía una sola pista con todo junto: cada clave guardaba posición, giro, escala y opacidad a la vez.
//! Ahora hay **una pista por propiedad** (punto de anclaje, posición, escala, rotación y opacidad), como en el prototipo:
//! cada propiedad tiene sus propias claves, con su valor y su interpolación, y se puede animar una sin tocar las demás.
//!
//! Este módulo no depende de la interfaz. `eval` devuelve la transformación completa (`XKey`) en un cuadro, que es lo que
//! usan el visor y la exportación.

use crate::model::{ease, Interp, XKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Propiedad animable de una capa.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Prop {
    Anchor,
    Position,
    Scale,
    Rotation,
    Opacity,
    /// Profundidad (eje Z) de una capa 3D: un desplazamiento sobre su plano (BG, MG o FG) o sobre la posición de la cámara.
    Depth,
    // ---- Propiedades de una capa de audio (no tienen nada de imagen) ----
    /// Ganancia en decibelios (0 = sin cambio).
    Gain,
    /// Paneo: de -1 (todo a la izquierda) a 1 (todo a la derecha).
    Pan,
    /// Ecualizador: agudos, medios y graves, en decibelios.
    EqHi,
    EqMid,
    EqLo,
    /// Silencio automatizable (0 suena, 1 calla; solo cambia de golpe).
    Mute,
    /// Efectos: cuánta reverberación y cuánto eco se mezclan (de 0 a 1).
    Reverb,
    Echo,
    // ---- Propiedades 3D (capas 3D y cámara). Van al final para no mover los discriminantes de las anteriores. ----
    /// Anclaje Z.
    AnchorZ,
    /// Escala Y y Z: una proporción respecto a la escala X (1 = uniforme), para que animar X no cambie la clave de Y.
    ScaleY,
    ScaleZ,
    /// Orientación: X e Y en `v`, Z aparte.
    Orient,
    OrientZ,
    RotX,
    RotY,
    /// Punto de interés de la cámara de dos nodos: X e Y en `v`, Z aparte.
    Interest,
    InterestZ,
}

impl Prop {
    /// Cuántas propiedades hay (para los vectores indexados con `index`).
    pub const COUNT: usize = 23;
    /// Las propiedades 3D, una pista cada una.
    pub const SPACE: [Prop; 9] = [Prop::AnchorZ, Prop::ScaleY, Prop::ScaleZ, Prop::Orient, Prop::OrientZ, Prop::RotX, Prop::RotY, Prop::Interest, Prop::InterestZ];
    /// Posición de la propiedad en `EVERY` (su discriminante).
    pub fn index(self) -> usize {
        self as usize
    }

    /// Las de imagen (`ALL`) y las 3D: las que forman la transformación de una capa.
    fn image() -> impl Iterator<Item = Prop> {
        Prop::ALL.into_iter().chain(Prop::SPACE)
    }

    /// Las propiedades de imagen (las de las capas visibles).
    pub const ALL: [Prop; 6] = [Prop::Anchor, Prop::Position, Prop::Scale, Prop::Rotation, Prop::Opacity, Prop::Depth];
    /// Las propiedades de una capa de audio.
    pub const AUDIO: [Prop; 8] = [Prop::Gain, Prop::Pan, Prop::EqHi, Prop::EqMid, Prop::EqLo, Prop::Mute, Prop::Reverb, Prop::Echo];
    /// Todas, para lo que afecta a las claves de cualquier capa (mover, quitar, desplazar).
    pub const EVERY: [Prop; Prop::COUNT] = [
        Prop::Anchor,
        Prop::Position,
        Prop::Scale,
        Prop::Rotation,
        Prop::Opacity,
        Prop::Depth,
        Prop::Gain,
        Prop::Pan,
        Prop::EqHi,
        Prop::EqMid,
        Prop::EqLo,
        Prop::Mute,
        Prop::Reverb,
        Prop::Echo,
        Prop::AnchorZ,
        Prop::ScaleY,
        Prop::ScaleZ,
        Prop::Orient,
        Prop::OrientZ,
        Prop::RotX,
        Prop::RotY,
        Prop::Interest,
        Prop::InterestZ,
    ];

    pub fn is_audio(self) -> bool {
        Prop::AUDIO.contains(&self)
    }

    /// Mínimo y máximo de una propiedad de audio.
    pub fn audio_range(self) -> (f32, f32) {
        match self {
            Prop::Gain => (-24.0, 12.0),
            Prop::Pan => (-1.0, 1.0),
            Prop::EqHi | Prop::EqMid | Prop::EqLo => (-15.0, 15.0),
            _ => (0.0, 1.0),
        }
    }

    /// Cómo se pasa de una clave de esta propiedad a la siguiente: el silencio cambia de golpe, lo demás es continuo.
    pub fn audio_interp(self) -> Interp {
        if self == Prop::Mute {
            Interp::Step
        } else {
            Interp::Linear
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Prop::Anchor => "Punto de anclaje",
            Prop::Position => "Posición",
            Prop::Scale => "Escala",
            Prop::Rotation => "Rotación",
            Prop::Opacity => "Opacidad",
            Prop::Depth => "Profundidad (Z)",
            Prop::Gain => "Ganancia",
            Prop::Pan => "Paneo",
            Prop::EqHi => "EQ agudos",
            Prop::EqMid => "EQ medios",
            Prop::EqLo => "EQ graves",
            Prop::Mute => "Mute",
            Prop::Reverb => "Reverb",
            Prop::Echo => "Eco",
            Prop::AnchorZ => "Anclaje Z",
            Prop::ScaleY => "Escala Y",
            Prop::ScaleZ => "Escala Z",
            Prop::Orient => "Orientación",
            Prop::OrientZ => "Orientación Z",
            Prop::RotX => "Rotación X",
            Prop::RotY => "Rotación Y",
            Prop::Interest => "Punto de interés",
            Prop::InterestZ => "Punto de interés Z",
        }
    }

    /// El nombre de la fila del montaje (`space`: capa 3D o cámara; ahí la rotación de siempre es la del eje Z).
    pub fn row_label(self, space: bool) -> &'static str {
        match self {
            Prop::Rotation if space => "Rotación Z",
            Prop::Depth => "Posición Z",
            _ => self.name(),
        }
    }

    /// Las propiedades de datos que muestra una fila del montaje cuya cabeza es `self` (x, y y z en una sola fila).
    pub fn row_members(self, space: bool) -> &'static [Prop] {
        match (self, space) {
            (Prop::Anchor, true) => &[Prop::Anchor, Prop::AnchorZ],
            (Prop::Anchor, false) => &[Prop::Anchor],
            (Prop::Position, true) => &[Prop::Position, Prop::Depth],
            (Prop::Position, false) => &[Prop::Position],
            (Prop::Scale, true) => &[Prop::Scale, Prop::ScaleY, Prop::ScaleZ],
            (Prop::Scale, false) => &[Prop::Scale],
            (Prop::Orient, _) => &[Prop::Orient, Prop::OrientZ],
            (Prop::RotX, _) => &[Prop::RotX],
            (Prop::RotY, _) => &[Prop::RotY],
            (Prop::Rotation, _) => &[Prop::Rotation],
            (Prop::Opacity, _) => &[Prop::Opacity],
            (Prop::Interest, _) => &[Prop::Interest, Prop::InterestZ],
            _ => &[],
        }
    }

    /// Las filas de propiedades que se ven al desplegar una capa de imagen (la cabeza de cada una), en orden.
    pub fn rows_for(camera: bool, space: bool, two_node: bool) -> &'static [Prop] {
        match (camera, space, two_node) {
            (true, _, true) => &[Prop::Interest, Prop::Position, Prop::Rotation],
            (true, _, false) => &[Prop::Position, Prop::Orient, Prop::RotX, Prop::RotY, Prop::Rotation],
            (false, true, _) => &[Prop::Anchor, Prop::Position, Prop::Scale, Prop::Orient, Prop::RotX, Prop::RotY, Prop::Rotation, Prop::Opacity],
            (false, false, _) => &[Prop::Anchor, Prop::Position, Prop::Scale, Prop::Rotation, Prop::Opacity],
        }
    }

    /// Valor por defecto (el de una capa sin animar). Las propiedades escalares usan solo el primer número.
    pub fn default_value(self) -> [f32; 2] {
        match self {
            Prop::Anchor | Prop::Position | Prop::Rotation | Prop::Depth => [0.0, 0.0],
            Prop::Scale | Prop::Opacity | Prop::ScaleY | Prop::ScaleZ => [1.0, 0.0],
            _ => [0.0, 0.0],
        }
    }

    /// El valor de esta propiedad dentro de una transformación completa.
    pub fn of(self, k: &XKey) -> [f32; 2] {
        match self {
            Prop::Anchor => [k.ax, k.ay],
            Prop::Position => [k.x, k.y],
            Prop::Scale => [k.s, 0.0],
            Prop::Rotation => [k.r, 0.0],
            Prop::Opacity => [k.o, 0.0],
            Prop::Depth => [k.dz, 0.0],
            Prop::AnchorZ => [k.sp.az, 0.0],
            Prop::ScaleY => [k.sp.ky, 0.0],
            Prop::ScaleZ => [k.sp.kz, 0.0],
            Prop::Orient => [k.sp.ox, k.sp.oy],
            Prop::OrientZ => [k.sp.oz, 0.0],
            Prop::RotX => [k.sp.rx, 0.0],
            Prop::RotY => [k.sp.ry, 0.0],
            Prop::Interest => [k.sp.poi[0], k.sp.poi[1]],
            Prop::InterestZ => [k.sp.poi[2], 0.0],
            _ => [0.0, 0.0],
        }
    }

    fn put(self, k: &mut XKey, v: [f32; 2]) {
        match self {
            Prop::Anchor => (k.ax, k.ay) = (v[0], v[1]),
            Prop::Position => (k.x, k.y) = (v[0], v[1]),
            Prop::Scale => k.s = v[0],
            Prop::Rotation => k.r = v[0],
            Prop::Opacity => k.o = v[0],
            Prop::Depth => k.dz = v[0],
            Prop::AnchorZ => k.sp.az = v[0],
            Prop::ScaleY => k.sp.ky = v[0],
            Prop::ScaleZ => k.sp.kz = v[0],
            Prop::Orient => (k.sp.ox, k.sp.oy) = (v[0], v[1]),
            Prop::OrientZ => k.sp.oz = v[0],
            Prop::RotX => k.sp.rx = v[0],
            Prop::RotY => k.sp.ry = v[0],
            Prop::Interest => (k.sp.poi[0], k.sp.poi[1]) = (v[0], v[1]),
            Prop::InterestZ => k.sp.poi[2] = v[0],
            _ => {}
        }
    }
}

/// Una clave de una pista: el valor y cómo se pasa a la siguiente clave.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub struct PKey {
    pub v: [f32; 2],
    #[serde(default)]
    pub i: Interp,
}

/// Las pistas de una capa. Una pista vacía significa «sin animar»: la propiedad vale su valor por defecto. Las pistas 3D vacías no se
/// guardan: el archivo de una capa 2D es el mismo de antes.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Tracks {
    anchor: BTreeMap<u32, PKey>,
    position: BTreeMap<u32, PKey>,
    scale: BTreeMap<u32, PKey>,
    rotation: BTreeMap<u32, PKey>,
    opacity: BTreeMap<u32, PKey>,
    depth: BTreeMap<u32, PKey>,
    gain: BTreeMap<u32, PKey>,
    pan: BTreeMap<u32, PKey>,
    eq_hi: BTreeMap<u32, PKey>,
    eq_mid: BTreeMap<u32, PKey>,
    eq_lo: BTreeMap<u32, PKey>,
    mute: BTreeMap<u32, PKey>,
    reverb: BTreeMap<u32, PKey>,
    echo: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    anchor_z: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    scale_y: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    scale_z: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    orient: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    orient_z: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    rot_x: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    rot_y: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    interest: BTreeMap<u32, PKey>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    interest_z: BTreeMap<u32, PKey>,
}

impl Tracks {
    fn map(&self, p: Prop) -> &BTreeMap<u32, PKey> {
        match p {
            Prop::Anchor => &self.anchor,
            Prop::Position => &self.position,
            Prop::Scale => &self.scale,
            Prop::Rotation => &self.rotation,
            Prop::Opacity => &self.opacity,
            Prop::Depth => &self.depth,
            Prop::Gain => &self.gain,
            Prop::Pan => &self.pan,
            Prop::EqHi => &self.eq_hi,
            Prop::EqMid => &self.eq_mid,
            Prop::EqLo => &self.eq_lo,
            Prop::Mute => &self.mute,
            Prop::Reverb => &self.reverb,
            Prop::Echo => &self.echo,
            Prop::AnchorZ => &self.anchor_z,
            Prop::ScaleY => &self.scale_y,
            Prop::ScaleZ => &self.scale_z,
            Prop::Orient => &self.orient,
            Prop::OrientZ => &self.orient_z,
            Prop::RotX => &self.rot_x,
            Prop::RotY => &self.rot_y,
            Prop::Interest => &self.interest,
            Prop::InterestZ => &self.interest_z,
        }
    }

    fn map_mut(&mut self, p: Prop) -> &mut BTreeMap<u32, PKey> {
        match p {
            Prop::Anchor => &mut self.anchor,
            Prop::Position => &mut self.position,
            Prop::Scale => &mut self.scale,
            Prop::Rotation => &mut self.rotation,
            Prop::Opacity => &mut self.opacity,
            Prop::Depth => &mut self.depth,
            Prop::Gain => &mut self.gain,
            Prop::Pan => &mut self.pan,
            Prop::EqHi => &mut self.eq_hi,
            Prop::EqMid => &mut self.eq_mid,
            Prop::EqLo => &mut self.eq_lo,
            Prop::Mute => &mut self.mute,
            Prop::Reverb => &mut self.reverb,
            Prop::Echo => &mut self.echo,
            Prop::AnchorZ => &mut self.anchor_z,
            Prop::ScaleY => &mut self.scale_y,
            Prop::ScaleZ => &mut self.scale_z,
            Prop::Orient => &mut self.orient,
            Prop::OrientZ => &mut self.orient_z,
            Prop::RotX => &mut self.rot_x,
            Prop::RotY => &mut self.rot_y,
            Prop::Interest => &mut self.interest,
            Prop::InterestZ => &mut self.interest_z,
        }
    }

    pub fn is_empty(&self) -> bool {
        Prop::EVERY.iter().all(|p| self.map(*p).is_empty())
    }

    /// ¿Esta propiedad está animada (tiene alguna clave)?
    pub fn has(&self, p: Prop) -> bool {
        !self.map(p).is_empty()
    }

    /// Cuadros que tienen alguna clave, de cualquier propiedad.
    pub fn frames(&self) -> BTreeSet<u32> {
        Prop::EVERY.iter().flat_map(|p| self.map(*p).keys().copied()).collect()
    }

    /// Cuántos cuadros distintos tienen clave.
    pub fn count(&self) -> usize {
        self.frames().len()
    }

    pub fn has_key_at(&self, f: u32) -> bool {
        Prop::EVERY.iter().any(|p| self.map(*p).contains_key(&f))
    }

    pub fn has_prop_key_at(&self, p: Prop, f: u32) -> bool {
        self.map(p).contains_key(&f)
    }

    /// Cuadros con clave de una propiedad, en orden (la usará el modo Montaje, M4).
    #[allow(dead_code)]
    pub fn prop_frames(&self, p: Prop) -> Vec<u32> {
        self.map(p).keys().copied().collect()
    }

    /// Valor de una propiedad en el cuadro `f` y la interpolación de la clave anterior. Entre dos claves se interpola con la
    /// interpolación de la primera; antes de la primera y después de la última vale el de esa clave.
    pub fn value_at(&self, p: Prop, f: u32) -> ([f32; 2], Interp) {
        let m = self.map(p);
        let a = m.range(..=f).next_back();
        let b = m.range(f..).next();
        match (a, b) {
            (None, None) => (p.default_value(), Interp::Linear),
            (None, Some((_, k))) | (Some((_, k)), None) => (k.v, k.i),
            (Some((ka, a)), Some((kb, b))) => {
                if ka == kb {
                    return (a.v, a.i);
                }
                let mut t = (f - ka) as f32 / (kb - ka) as f32;
                match a.i {
                    Interp::Step => t = 0.0,
                    Interp::Ease => t = ease(t),
                    Interp::Linear => {}
                }
                ([a.v[0] + (b.v[0] - a.v[0]) * t, a.v[1] + (b.v[1] - a.v[1]) * t], a.i)
            }
        }
    }

    /// La transformación completa de la capa en el cuadro `f`. Su `i` es la interpolación de la posición.
    pub fn eval(&self, f: u32) -> XKey {
        let mut k = XKey::default();
        for p in Prop::image() {
            // Una pista 3D sin claves vale su valor por defecto, que ya es el de `XKey::default()`.
            if self.map(p).is_empty() && Prop::SPACE.contains(&p) {
                continue;
            }
            let (v, i) = self.value_at(p, f);
            p.put(&mut k, v);
            if p == Prop::Position {
                k.i = i;
            }
        }
        k
    }

    /// Pone (o cambia) una clave de una propiedad.
    pub fn set(&mut self, p: Prop, f: u32, v: [f32; 2], i: Interp) {
        self.map_mut(p).insert(f, PKey { v, i });
    }

    /// Clave en las cinco propiedades con los valores de `k` (como «añadir clave a todo»).
    pub fn set_all(&mut self, f: u32, k: &XKey) {
        for p in Prop::ALL {
            // La profundidad solo se anima si la capa ya la anima o se ha movido en Z: una capa 2D no gana una pista inútil.
            if p == Prop::Depth && k.dz == 0.0 && !self.has(Prop::Depth) {
                continue;
            }
            self.set(p, f, p.of(k), k.i);
        }
        // Las propiedades 3D, igual: solo si ya se animan o ya no valen su valor por defecto.
        for p in Prop::SPACE {
            if self.has(p) || p.of(k) != p.default_value() {
                self.set(p, f, p.of(k), k.i);
            }
        }
    }

    /// Clave solo en las propiedades que han cambiado de `old` a `new`: así mover una capa solo anima la posición. Si lo
    /// único que cambia es la interpolación, se aplica a las claves de este cuadro (o se crean si no hay ninguna).
    pub fn set_changed(&mut self, f: u32, new: &XKey, old: &XKey) {
        let mut any = false;
        for p in Prop::image() {
            if p.of(new) != p.of(old) {
                let i = self.map(p).get(&f).map_or(new.i, |k| k.i);
                self.set(p, f, p.of(new), i);
                any = true;
            }
        }
        if new.i != old.i {
            if self.has_key_at(f) {
                for p in Prop::image() {
                    if let Some(k) = self.map_mut(p).get_mut(&f) {
                        k.i = new.i;
                    }
                }
            } else if !any {
                self.set_all(f, new);
            }
        }
    }

    /// Suma `d` a todas las claves de una propiedad. Sin claves, pone una en el cuadro `f` (vale para toda la capa).
    fn offset(&mut self, p: Prop, d: [f32; 2], f: u32) {
        if !self.has(p) {
            let v = p.default_value();
            self.set(p, f, [v[0] + d[0], v[1] + d[1]], Interp::Linear);
            return;
        }
        for k in self.map_mut(p).values_mut() {
            k.v = [k.v[0] + d[0], k.v[1] + d[1]];
        }
    }

    /// Cambia el punto de anclaje a `new` (el valor en el cuadro `f`) y compensa la posición para que en ese cuadro la
    /// capa se vea igual. Las dos pistas se desplazan enteras, así que se conserva la forma de su animación: con giro y
    /// escala fijos la capa se ve igual en todos los cuadros; si están animados, los demás cuadros pasan a girar y
    /// escalar alrededor del nuevo punto.
    pub fn move_anchor(&mut self, f: u32, new: [f32; 2]) {
        let k = self.eval(f);
        let d = [new[0] - k.ax, new[1] - k.ay];
        if d == [0.0, 0.0] {
            return;
        }
        // Lo que habría movido la capa el cambio de pivote: R·s·d − d.
        let (sn, cs) = k.r.to_radians().sin_cos();
        let (x, y) = (d[0] * k.s, d[1] * k.s);
        let comp = [x * cs - y * sn - d[0], x * sn + y * cs - d[1]];
        self.offset(Prop::Anchor, d, f);
        if comp != [0.0, 0.0] {
            self.offset(Prop::Position, comp, f);
        }
    }

    /// Quita las claves de todas las propiedades en el cuadro `f`. Devuelve true si había alguna.
    pub fn remove_at(&mut self, f: u32) -> bool {
        let mut any = false;
        for p in Prop::EVERY {
            any |= self.map_mut(p).remove(&f).is_some();
        }
        any
    }

    /// Quita la clave de una propiedad en el cuadro `f` (la usará el modo Montaje, M4).
    #[allow(dead_code)]
    pub fn remove_prop_at(&mut self, p: Prop, f: u32) -> bool {
        self.map_mut(p).remove(&f).is_some()
    }

    /// Mueve la clave de una propiedad de un cuadro a otro (si en el destino había otra, se sustituye). Devuelve true si se movió.
    pub fn move_key(&mut self, p: Prop, from: u32, to: u32) -> bool {
        if from == to {
            return false;
        }
        let m = self.map_mut(p);
        match m.remove(&from) {
            Some(k) => {
                m.insert(to, k);
                true
            }
            None => false,
        }
    }

    // ---- Filas del montaje con varias propiedades (x, y y z en una fila): las claves se guardan por separado y se muestran juntas ----

    /// ¿Alguna propiedad de la fila tiene claves (cronómetro encendido)?
    pub fn row_has(&self, head: Prop, space: bool) -> bool {
        head.row_members(space).iter().any(|m| self.has(*m))
    }

    /// Cuadros con clave en cualquiera de las propiedades de la fila (sus rombos).
    pub fn row_frames(&self, head: Prop, space: bool) -> BTreeSet<u32> {
        head.row_members(space).iter().flat_map(|m| self.map(*m).keys().copied()).collect()
    }

    /// Clave en el cuadro `f` en todas las propiedades de la fila, con el valor que tienen ahora.
    pub fn row_set_key(&mut self, head: Prop, space: bool, f: u32) {
        for m in head.row_members(space) {
            let (v, i) = self.value_at(*m, f);
            self.set(*m, f, v, i);
        }
    }

    /// Completa el rombo del cuadro `f`: las propiedades de la fila que no tienen clave ahí la reciben con su valor actual.
    pub fn row_fill_at(&mut self, head: Prop, space: bool, f: u32) {
        for m in head.row_members(space) {
            if !self.has_prop_key_at(*m, f) {
                let (v, i) = self.value_at(*m, f);
                self.set(*m, f, v, i);
            }
        }
    }

    /// Quita las claves del cuadro `f` de la fila. Devuelve true si había alguna.
    pub fn row_remove_key(&mut self, head: Prop, space: bool, f: u32) -> bool {
        let mut any = false;
        for m in head.row_members(space) {
            any |= self.map_mut(*m).remove(&f).is_some();
        }
        any
    }

    /// Mueve las claves de la fila de un cuadro a otro. Devuelve true si se movió alguna.
    pub fn row_move_key(&mut self, head: Prop, space: bool, from: u32, to: u32) -> bool {
        let mut any = false;
        for m in head.row_members(space) {
            any |= self.move_key(*m, from, to);
        }
        any
    }

    /// Deja la fila sin animar (apaga su cronómetro).
    pub fn row_clear(&mut self, head: Prop, space: bool) {
        for m in head.row_members(space) {
            self.clear_prop(*m);
        }
    }

    /// Deja una propiedad sin animar (apaga su cronómetro).
    pub fn clear_prop(&mut self, p: Prop) {
        self.map_mut(p).clear();
    }

    /// Cuadro con clave justo antes de `f` (de cualquier propiedad).
    pub fn prev_frame(&self, f: u32) -> Option<u32> {
        self.frames().range(..f).next_back().copied()
    }

    /// Cuadro con clave justo después de `f` (de cualquier propiedad).
    pub fn next_frame(&self, f: u32) -> Option<u32> {
        self.frames().range(f + 1..).next().copied()
    }

    /// Desplaza una posición las claves desde `f` (al insertar o quitar un fotograma).
    pub fn shift_from(&mut self, f: u32, up: bool) {
        for p in Prop::EVERY {
            let m = self.map_mut(p);
            let moved: Vec<(u32, PKey)> = m.split_off(&f).into_iter().collect();
            for (k, x) in moved {
                m.insert(if up { k + 1 } else { k.saturating_sub(1) }, x);
            }
        }
    }

    /// Primer cuadro con clave de cualquier propiedad.
    pub fn first_frame(&self) -> Option<u32> {
        self.frames().iter().next().copied()
    }

    /// Mueve todas las claves `d` cuadros (positivo: más tarde). El llamador se asegura de que ninguna quede antes del cuadro 0.
    pub fn shift_all(&mut self, d: i32) {
        for p in Prop::EVERY {
            let m = self.map_mut(p);
            *m = std::mem::take(m).into_iter().map(|(k, x)| ((k as i64 + d as i64).max(0) as u32, x)).collect();
        }
    }

    /// Al quitar el fotograma `f`: una clave que quedaría pegada a la siguiente se descarta.
    pub fn remove_frame_keys(&mut self, f: u32) {
        for p in Prop::EVERY {
            let m = self.map_mut(p);
            if m.contains_key(&f) && m.contains_key(&(f + 1)) {
                m.remove(&f);
            }
        }
    }

    /// Duplica la duración (×2): cada clave pasa al cuadro doble.
    pub fn double(&mut self) {
        for p in Prop::EVERY {
            let m = self.map_mut(p);
            *m = std::mem::take(m).into_iter().map(|(k, x)| (k * 2, x)).collect();
        }
    }

    /// Deja las pistas válidas (por si vienen de un archivo editado o dañado): números finitos, cuadros razonables, opacidad
    /// entre 0 y 1 y escala acotada.
    pub fn sanitize(&mut self) {
        for p in Prop::EVERY {
            let m = self.map_mut(p);
            m.retain(|k, x| *k < 1_000_000 && x.v.iter().all(|v| v.is_finite()));
            for x in m.values_mut() {
                match p {
                    Prop::Opacity => x.v[0] = x.v[0].clamp(0.0, 1.0),
                    Prop::Scale | Prop::ScaleY | Prop::ScaleZ => x.v[0] = x.v[0].clamp(-50.0, 50.0),
                    p if p.is_audio() => {
                        let (lo, hi) = p.audio_range();
                        x.v[0] = x.v[0].clamp(lo, hi);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Convierte las claves de una sola pista (proyectos anteriores) en pistas por propiedad. Cada clave antigua guardaba
    /// posición, giro, escala y opacidad; el punto de anclaje no existía y queda sin animar.
    pub fn from_legacy(old: &BTreeMap<u32, XKey>) -> Tracks {
        let mut t = Tracks::default();
        for (f, k) in old {
            for p in [Prop::Position, Prop::Scale, Prop::Rotation, Prop::Opacity] {
                t.set(p, *f, p.of(k), k.i);
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: f32, y: f32) -> XKey {
        XKey { x, y, ..XKey::default() }
    }

    #[test]
    fn sin_pistas_la_capa_vale_sus_valores_por_defecto() {
        let t = Tracks::default();
        assert!(t.is_empty());
        let k = t.eval(7);
        assert!(k.is_identity());
    }

    #[test]
    fn cada_propiedad_se_anima_sola() {
        let mut t = Tracks::default();
        // Solo la opacidad: dos claves; la posición no se toca.
        t.set(Prop::Opacity, 0, [1.0, 0.0], Interp::Linear);
        t.set(Prop::Opacity, 10, [0.0, 0.0], Interp::Linear);
        assert!(t.has(Prop::Opacity) && !t.has(Prop::Position) && !t.has(Prop::Scale));
        let k = t.eval(5);
        assert!((k.o - 0.5).abs() < 1e-5);
        assert_eq!((k.x, k.y, k.r, k.s), (0.0, 0.0, 0.0, 1.0));
        assert_eq!(t.count(), 2);
    }

    #[test]
    fn mover_una_capa_solo_pone_clave_en_la_posicion() {
        let mut t = Tracks::default();
        let old = XKey::default();
        t.set_changed(3, &pos(40.0, -10.0), &old);
        assert!(t.has(Prop::Position));
        assert!(!t.has(Prop::Rotation) && !t.has(Prop::Scale) && !t.has(Prop::Opacity) && !t.has(Prop::Anchor));
        // Girarla después añade la pista de rotación sin tocar la de posición.
        let moved = t.eval(3);
        t.set_changed(3, &XKey { r: 30.0, ..moved }, &moved);
        assert!(t.has(Prop::Rotation));
        assert_eq!(t.prop_frames(Prop::Position), vec![3]);
    }

    #[test]
    fn la_interpolacion_se_toma_de_la_clave_anterior() {
        let mut t = Tracks::default();
        t.set(Prop::Position, 0, [0.0, 0.0], Interp::Step);
        t.set(Prop::Position, 10, [100.0, 0.0], Interp::Linear);
        assert_eq!(t.eval(5).x, 0.0, "escalón: no se mueve hasta la siguiente clave");
        assert_eq!(t.eval(10).x, 100.0);
        t.set(Prop::Position, 0, [0.0, 0.0], Interp::Linear);
        assert!((t.eval(5).x - 50.0).abs() < 1e-4);
        // Antes de la primera y después de la última clave se mantiene su valor.
        assert_eq!(t.eval(99).x, 100.0);
    }

    #[test]
    fn cambiar_solo_la_interpolacion_no_inventa_claves_si_hay_una_en_el_cuadro() {
        let mut t = Tracks::default();
        t.set(Prop::Position, 2, [5.0, 5.0], Interp::Linear);
        let old = t.eval(2);
        t.set_changed(2, &XKey { i: Interp::Ease, ..old }, &old);
        assert_eq!(t.map(Prop::Position)[&2].i, Interp::Ease);
        assert!(!t.has(Prop::Rotation));
        // Sin clave en el cuadro, cambiar la interpolación crea claves en todo (como antes).
        let mut u = Tracks::default();
        let base = XKey::default();
        u.set_changed(4, &XKey { i: Interp::Step, ..base }, &base);
        assert_eq!(u.count(), 1);
        assert!(u.has(Prop::Opacity) && u.has(Prop::Position));
    }

    #[test]
    fn los_proyectos_antiguos_se_convierten_sin_perder_nada() {
        let mut old = BTreeMap::new();
        old.insert(0, XKey::default());
        old.insert(8, XKey { x: 30.0, r: 12.0, s: 1.1, o: 0.5, i: Interp::Ease, ..XKey::default() });
        let t = Tracks::from_legacy(&old);
        assert_eq!(t.count(), 2, "los mismos cuadros con clave");
        for f in 0..=10 {
            // La capa se ve igual que con la pista antigua: la conversión no cambia ningún valor.
            let a = Tracks::from_legacy(&old).eval(f);
            let b = legacy_eval(&old, f);
            assert!((a.x - b.x).abs() < 1e-4 && (a.r - b.r).abs() < 1e-4 && (a.s - b.s).abs() < 1e-4 && (a.o - b.o).abs() < 1e-4, "cuadro {f}");
        }
        assert!(!t.has(Prop::Anchor));
    }

    /// La evaluación de la pista única de antes, para comparar.
    fn legacy_eval(m: &BTreeMap<u32, XKey>, f: u32) -> XKey {
        let a = m.range(..=f).next_back();
        let b = m.range(f..).next();
        match (a, b) {
            (None, None) => XKey::default(),
            (None, Some((_, k))) | (Some((_, k)), None) => *k,
            (Some((ka, a)), Some((kb, b))) => {
                if ka == kb {
                    return *a;
                }
                let mut t = (f - ka) as f32 / (kb - ka) as f32;
                match a.i {
                    Interp::Step => t = 0.0,
                    Interp::Ease => t = ease(t),
                    Interp::Linear => {}
                }
                let l = |p: f32, q: f32| p + (q - p) * t;
                XKey { x: l(a.x, b.x), y: l(a.y, b.y), r: l(a.r, b.r), s: l(a.s, b.s), o: l(a.o, b.o), ..*a }
            }
        }
    }

    #[test]
    fn insertar_y_quitar_fotogramas_mueve_las_claves_de_todas_las_pistas() {
        let mut t = Tracks::default();
        t.set(Prop::Position, 2, [1.0, 0.0], Interp::Linear);
        t.set(Prop::Opacity, 4, [0.5, 0.0], Interp::Linear);
        t.shift_from(3, true);
        assert_eq!(t.prop_frames(Prop::Position), vec![2]);
        assert_eq!(t.prop_frames(Prop::Opacity), vec![5]);
        t.double();
        assert_eq!(t.prop_frames(Prop::Position), vec![4]);
        assert_eq!(t.prop_frames(Prop::Opacity), vec![10]);
        assert_eq!((t.prev_frame(10), t.next_frame(4)), (Some(4), Some(10)));
        assert!(t.remove_at(4) && !t.remove_at(4));
        t.clear_prop(Prop::Opacity);
        assert!(t.is_empty());
    }

    #[test]
    fn mover_una_clave_la_cambia_de_cuadro_y_sustituye_la_del_destino() {
        let mut t = Tracks::default();
        t.set(Prop::Position, 2, [1.0, 0.0], Interp::Linear);
        t.set(Prop::Position, 6, [9.0, 0.0], Interp::Linear);
        assert!(t.move_key(Prop::Position, 2, 6));
        assert_eq!(t.prop_frames(Prop::Position), vec![6]);
        assert_eq!(t.eval(6).x, 1.0, "la clave movida sustituye a la que estaba");
        assert!(!t.move_key(Prop::Position, 2, 4), "no hay clave en el cuadro de origen");
        assert!(!t.move_key(Prop::Position, 6, 6));
    }

    #[test]
    fn la_profundidad_es_una_propiedad_mas_y_una_capa_2d_no_gana_pista_al_poner_clave_en_todo() {
        let mut t = Tracks::default();
        t.set_all(3, &XKey::default());
        assert!(!t.has(Prop::Depth), "sin profundidad no se crea la pista");
        assert!(t.has(Prop::Position) && t.has(Prop::Opacity));
        t.set(Prop::Depth, 0, [0.0, 0.0], Interp::Linear);
        t.set(Prop::Depth, 10, [100.0, 0.0], Interp::Linear);
        assert_eq!(t.eval(5).dz, 50.0);
        // Con la pista ya creada, «clave en todo» también la pone.
        t.set_all(5, &XKey { dz: 50.0, ..XKey::default() });
        assert!(t.has_prop_key_at(Prop::Depth, 5));
        assert_eq!(Prop::Depth.of(&XKey { dz: 7.0, ..XKey::default() }), [7.0, 0.0]);
    }

    #[test]
    fn un_archivo_roto_deja_las_pistas_validas() {
        let mut t = Tracks::default();
        t.set(Prop::Opacity, 0, [7.0, 0.0], Interp::Linear);
        t.set(Prop::Scale, 0, [999.0, 0.0], Interp::Linear);
        t.set(Prop::Position, 0, [f32::NAN, 0.0], Interp::Linear);
        t.set(Prop::Position, 2_000_000, [1.0, 1.0], Interp::Linear);
        t.sanitize();
        assert_eq!(t.eval(0).o, 1.0);
        assert_eq!(t.eval(0).s, 50.0);
        assert!(!t.has(Prop::Position), "la clave con NaN y la de un cuadro absurdo se descartan");
    }

    #[test]
    fn se_guardan_y_se_leen_igual() {
        let mut t = Tracks::default();
        t.set(Prop::Anchor, 1, [4.0, -2.0], Interp::Ease);
        t.set(Prop::Rotation, 6, [90.0, 0.0], Interp::Step);
        let s = serde_json::to_string(&t).unwrap();
        let back: Tracks = serde_json::from_str(&s).unwrap();
        assert_eq!(back, t);
        // Un texto sin pistas da pistas vacías.
        let none: Tracks = serde_json::from_str("{}").unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn los_indices_de_las_propiedades_no_se_mueven() {
        for (i, p) in Prop::EVERY.iter().enumerate() {
            assert_eq!(p.index(), i, "{p:?}");
        }
        // El audio indexa con la distancia a `Gain`: las 14 de antes siguen donde estaban.
        assert_eq!((Prop::Depth.index(), Prop::Gain.index(), Prop::Echo.index()), (5, 6, 13));
        assert_eq!(Prop::EVERY.len(), Prop::COUNT);
        assert!(Prop::SPACE.iter().all(|p| p.index() >= 14));
    }

    #[test]
    fn un_archivo_viejo_se_lee_igual_y_una_capa_2d_no_escribe_campos_nuevos() {
        // Capa 3D guardada antes de las propiedades 3D: claves de Depth, de Position y de Rotation, sin ningún campo nuevo.
        let old = r#"{"anchor":{},"position":{"0":{"v":[0.0,0.0]},"10":{"v":[100.0,50.0],"i":"Ease"},"20":{"v":[40.0,-30.0]}},"scale":{},"rotation":{"0":{"v":[0.0,0.0]},"30":{"v":[90.0,0.0]}},"opacity":{},"depth":{"0":{"v":[0.0,0.0]},"20":{"v":[200.0,0.0]}}}"#;
        let t: Tracks = serde_json::from_str(old).unwrap();
        assert!(Prop::SPACE.iter().all(|p| !t.has(*p)));
        for f in 0..=30u32 {
            let k = t.eval(f);
            let (pv, _) = t.value_at(Prop::Position, f);
            let (rv, _) = t.value_at(Prop::Rotation, f);
            let (dv, _) = t.value_at(Prop::Depth, f);
            assert_eq!((k.x, k.y, k.r, k.dz, k.s, k.o), (pv[0], pv[1], rv[0], dv[0], 1.0, 1.0), "cuadro {f}");
            assert!(k.sp.is_default(), "cuadro {f}: sin propiedades 3D");
        }
        // Valores concretos a mano.
        assert_eq!(t.eval(10).x, 100.0);
        assert_eq!(t.eval(10).dz, 100.0);
        assert_eq!(t.eval(15).r, 45.0);
        // Guardar una capa sin propiedades 3D no escribe ninguno de los campos nuevos: es el mismo texto de antes.
        let two_d = serde_json::to_string(&Tracks::default()).unwrap();
        let before = r#"{"anchor":{},"position":{},"scale":{},"rotation":{},"opacity":{},"depth":{},"gain":{},"pan":{},"eq_hi":{},"eq_mid":{},"eq_lo":{},"mute":{},"reverb":{},"echo":{}}"#;
        assert_eq!(two_d, before);
        assert!(!serde_json::to_string(&t).unwrap().contains("rot_x"));
    }

    #[test]
    fn las_propiedades_3d_se_guardan_y_se_leen_igual() {
        let mut t = Tracks::default();
        t.set(Prop::RotY, 3, [45.0, 0.0], Interp::Linear);
        t.set(Prop::Orient, 3, [10.0, 20.0], Interp::Ease);
        t.set(Prop::ScaleY, 3, [2.0, 0.0], Interp::Linear);
        t.set(Prop::Interest, 3, [5.0, -5.0], Interp::Linear);
        let s = serde_json::to_string(&t).unwrap();
        let back: Tracks = serde_json::from_str(&s).unwrap();
        assert_eq!(back, t);
        let k = back.eval(3);
        assert_eq!((k.sp.ry, k.sp.ox, k.sp.oy, k.sp.ky, k.sp.poi), (45.0, 10.0, 20.0, 2.0, [5.0, -5.0, 0.0]));
        assert_eq!((k.sp.kz, k.sp.rx), (1.0, 0.0));
    }

    #[test]
    fn las_filas_agrupan_las_claves_de_sus_propiedades() {
        let mut t = Tracks::default();
        // Posición 3D = Position + Depth: una clave en cada una, rombos en la unión.
        t.row_set_key(Prop::Position, true, 4);
        assert!(t.has_prop_key_at(Prop::Position, 4) && t.has_prop_key_at(Prop::Depth, 4));
        t.set(Prop::Depth, 9, [50.0, 0.0], Interp::Linear);
        assert_eq!(t.row_frames(Prop::Position, true).into_iter().collect::<Vec<_>>(), vec![4, 9]);
        // En 2D la fila es solo Position.
        assert_eq!(t.row_frames(Prop::Position, false).into_iter().collect::<Vec<_>>(), vec![4]);
        assert!(t.row_has(Prop::Position, true) && !t.row_has(Prop::Scale, true));
        // Completar el rombo del cuadro 9: Position recibe su clave con el valor de ahora; Depth no cambia.
        t.row_fill_at(Prop::Position, true, 9);
        assert!(t.has_prop_key_at(Prop::Position, 9));
        assert_eq!(t.eval(9).dz, 50.0);
        // Mover y borrar actúan sobre las dos.
        assert!(t.row_move_key(Prop::Position, true, 9, 12));
        assert_eq!(t.prop_frames(Prop::Position), vec![4, 12]);
        assert_eq!(t.prop_frames(Prop::Depth), vec![4, 12]);
        assert!(t.row_remove_key(Prop::Position, true, 4) && !t.row_remove_key(Prop::Position, true, 4));
        t.row_clear(Prop::Position, true);
        assert!(t.is_empty());
        // Escala 3D: tres propiedades; Orientación: dos.
        t.row_set_key(Prop::Scale, true, 0);
        t.row_set_key(Prop::Orient, true, 0);
        assert!(t.has(Prop::Scale) && t.has(Prop::ScaleY) && t.has(Prop::ScaleZ) && t.has(Prop::Orient) && t.has(Prop::OrientZ));
        assert!(!t.has(Prop::RotX));
    }

    #[test]
    fn editar_la_z_o_la_escala_y_guarda_solo_lo_que_cambia() {
        // Z de Posición: con clave de Position en el cuadro 5, cambiar solo dz crea clave de Depth y Position no cambia.
        let mut t = Tracks::default();
        t.set(Prop::Position, 5, [10.0, 20.0], Interp::Linear);
        let old = t.eval(5);
        t.set_changed(5, &XKey { dz: 120.0, ..old }, &old);
        assert!(t.has_prop_key_at(Prop::Depth, 5));
        assert_eq!(t.prop_frames(Prop::Position), vec![5]);
        assert_eq!(t.eval(5).dz, 120.0);
        assert_eq!((t.eval(5).x, t.eval(5).y), (10.0, 20.0));
        // Escala Y de una capa con s = 2 editada a 4: se guarda la proporción 2 y la escala X sigue en 2.
        let mut u = Tracks::default();
        u.set(Prop::Scale, 0, [2.0, 0.0], Interp::Linear);
        let old = u.eval(0);
        let mut new = old;
        new.sp.ky = 4.0 / old.s;
        u.set_changed(0, &new, &old);
        assert_eq!(u.value_at(Prop::ScaleY, 0).0[0], 2.0);
        assert_eq!(u.eval(0).s, 2.0);
        assert!(!u.has(Prop::ScaleZ));
    }

    #[test]
    fn una_capa_nueva_no_gana_pistas_3d_al_poner_clave_en_todo() {
        let mut t = Tracks::default();
        t.set_all(0, &XKey::default());
        assert!(Prop::SPACE.iter().all(|p| !t.has(*p)));
        // Si la capa ya inclina o anima una propiedad 3D, «clave en todo» la incluye.
        let mut k = XKey::default();
        k.sp.ry = 30.0;
        t.set_all(2, &k);
        assert!(t.has_prop_key_at(Prop::RotY, 2) && !t.has(Prop::RotX));
    }

    #[test]
    fn las_escalas_y_z_de_un_archivo_roto_quedan_acotadas() {
        let mut t = Tracks::default();
        t.set(Prop::ScaleY, 0, [9999.0, 0.0], Interp::Linear);
        t.set(Prop::RotX, 0, [f32::INFINITY, 0.0], Interp::Linear);
        t.sanitize();
        assert_eq!(t.eval(0).sp.ky, 50.0);
        assert!(!t.has(Prop::RotX));
    }
}
