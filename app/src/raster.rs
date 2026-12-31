//! Capas de mapa de bits: píxeles RGBA (premultiplicados) de un dibujo, guardados como PNG dentro del `.ltoon`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;
use tiny_skia::{IntSize, Pixmap, PixmapRef};

static NEXT_VER: AtomicU64 = AtomicU64::new(1);

fn next_ver() -> u64 {
    NEXT_VER.fetch_add(1, Ordering::Relaxed)
}

/// Lado máximo de un mapa de bits (el de la escena).
const MAX_SIDE: u32 = 8192;

/// Memoria que pueden ocupar entre todos los PNG ya codificados. Un dibujo de 1920x1080 muy pintado ocupa unos 0,6 MB
/// comprimido (8 MB en píxeles), así que caben unos 300. Lo que no entra se codifica de nuevo cada vez.
const PNG_CACHE_MAX: usize = 192 << 20;
static PNG_CACHE_BYTES: AtomicUsize = AtomicUsize::new(0);

/// El PNG de la versión actual de un mapa de bits, para no volver a codificar lo que no cambió.
#[derive(Default)]
struct PngCache(OnceLock<Box<[u8]>>);

impl PngCache {
    /// Guarda el PNG si entra en el tope común.
    fn store(&self, png: Vec<u8>, max: usize) {
        let len = png.len();
        if PNG_CACHE_BYTES.fetch_add(len, Ordering::Relaxed) + len > max || self.0.set(png.into_boxed_slice()).is_err() {
            PNG_CACHE_BYTES.fetch_sub(len, Ordering::Relaxed);
        }
    }
}

/// Una copia de un mapa de bits es para editarla: empieza sin PNG.
impl Clone for PngCache {
    fn clone(&self) -> Self {
        PngCache::default()
    }
}

impl Drop for PngCache {
    fn drop(&mut self) {
        if let Some(png) = self.0.get() {
            PNG_CACHE_BYTES.fetch_sub(png.len(), Ordering::Relaxed);
        }
    }
}

#[derive(Clone)]
pub struct Raster {
    pub w: u32,
    pub h: u32,
    /// RGBA premultiplicado, `w * h * 4` bytes. Privado: todo cambio tiene que renovar `ver` y vaciar `png`.
    data: Vec<u8>,
    /// Cambia con cada edición: sirve para saber cuándo hay que volver a subir la textura.
    pub ver: u64,
    inked: bool,
    png: PngCache,
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raster({}x{}, v{})", self.w, self.h, self.ver)
    }
}

impl Raster {
    /// Mapa de bits transparente del tamaño de la escena.
    pub fn new(w: u32, h: u32) -> Self {
        let (w, h) = (w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
        Raster { w, h, data: vec![0; (w * h * 4) as usize], ver: next_ver(), inked: false, png: PngCache::default() }
    }

    pub(crate) fn from_pixmap(pm: Pixmap) -> Self {
        let (w, h) = (pm.width(), pm.height());
        let data = pm.take();
        let inked = data.chunks_exact(4).any(|p| p[3] != 0);
        Raster { w, h, data, ver: next_ver(), inked, png: PngCache::default() }
    }

    /// Los píxeles: RGBA premultiplicado.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Los píxeles para escribir en ellos.
    pub fn data_mut(&mut self) -> &mut [u8] {
        self.touch();
        &mut self.data
    }

    /// Bytes que ocupa en memoria.
    pub fn memory(&self) -> usize {
        self.data.len() + self.png.0.get().map_or(0, |png| png.len())
    }

    /// Los píxeles cambiaron: versión nueva y el PNG anterior ya no sirve.
    fn touch(&mut self) {
        self.ver = next_ver();
        self.png = PngCache::default();
    }

    /// `true` si no tiene ningún píxel visible.
    pub fn is_blank(&self) -> bool {
        !self.inked
    }

    /// Edita los píxeles con tiny-skia y actualiza la versión.
    pub fn edit(&mut self, f: impl FnOnce(&mut Pixmap)) {
        let data = std::mem::take(&mut self.data);
        let pm = IntSize::from_wh(self.w, self.h).and_then(|s| Pixmap::from_vec(data, s)).or_else(|| Pixmap::new(self.w, self.h));
        if let Some(mut pm) = pm {
            f(&mut pm);
            self.data = pm.take();
        } else {
            self.data = vec![0; (self.w * self.h * 4) as usize];
        }
        self.inked = self.data.chunks_exact(4).any(|p| p[3] != 0);
        self.touch();
    }

    /// Compone `src` (RGBA premultiplicado, mismo tamaño) sobre este mapa con la opacidad dada,
    /// solo dentro de `b = [x0, y0, x1, y1]` (x1 e y1 no incluidos).
    #[allow(dead_code)]
    pub fn composite_over(&mut self, src: &Raster, b: [u32; 4], opacity: f32) {
        self.composite_over_wet(src, b, opacity, 0.0);
    }

    /// Igual que `composite_over`, con el efecto de bordes húmedos (`wet` de 0 a 1) sobre la pintura de `src`.
    pub fn composite_over_wet(&mut self, src: &Raster, b: [u32; 4], opacity: f32, wet: f32) {
        if src.w != self.w || src.h != self.h || self.data.len() != src.data.len() {
            return;
        }
        let op = opacity.clamp(0.0, 1.0);
        let (x1, y1) = (b[2].min(self.w), b[3].min(self.h));
        for y in b[1]..y1 {
            for x in b[0]..x1 {
                let i = ((y * self.w + x) * 4) as usize;
                let s = &src.data[i..i + 4];
                if s[3] == 0 {
                    continue;
                }
                // Bordes húmedos: cambia el alfa de la pintura y reescala el color en proporción.
                let a0 = s[3] as f32 / 255.0;
                let a1 = if wet > 0.0 { crate::brush::wet_alpha(a0, wet) } else { a0 };
                let k = a1 / a0;
                let sa = a1 * op;
                let keep = 1.0 - sa;
                for c in 0..3 {
                    let v = s[c] as f32 * k * op + self.data[i + c] as f32 * keep;
                    self.data[i + c] = v.round().min(255.0) as u8;
                }
                let v = a1 * 255.0 * op + self.data[i + 3] as f32 * keep;
                self.data[i + 3] = v.round().min(255.0) as u8;
            }
        }
        self.inked = self.inked || self.data.chunks_exact(4).any(|p| p[3] != 0);
        self.touch();
    }

    /// Color (sin premultiplicar) del píxel en el punto de la escena, si no es transparente.
    pub fn pick(&self, p: [f32; 2]) -> Option<[u8; 4]> {
        if p[0] < 0.0 || p[1] < 0.0 {
            return None;
        }
        let (x, y) = (p[0] as u32, p[1] as u32);
        if x >= self.w || y >= self.h {
            return None;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let px = self.data.get(i..i + 4)?;
        if px[3] == 0 {
            return None;
        }
        let a = px[3] as f32 / 255.0;
        let un = |c: u8| ((c as f32 / a).round().min(255.0)) as u8;
        Some([un(px[0]), un(px[1]), un(px[2]), px[3]])
    }
}

// ---------- Guardado: PNG en base64 ----------

thread_local! {
    static BY_VERSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CHECKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Activa un modo de este hilo mientras corre `f` (se restablece aunque `f` falle).
fn with_flag<T>(flag: &'static std::thread::LocalKey<std::cell::Cell<bool>>, f: impl FnOnce() -> T) -> T {
    struct Restore(&'static std::thread::LocalKey<std::cell::Cell<bool>>, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }
    let _restore = Restore(flag, flag.replace(true));
    f()
}

/// Mientras corre `f`, en este hilo los mapas de bits se serializan como su número de versión en vez de como PNG: sirve
/// para saber si un proyecto cambió sin pagar la codificación. Lo que sale así no es un archivo de proyecto.
pub(crate) fn by_version<T>(f: impl FnOnce() -> T) -> T {
    with_flag(&BY_VERSION, f)
}

/// Mientras corre `f`, en este hilo leer un mapa de bits comprueba que su PNG esté entero sin descomprimirlo, y devuelve
/// uno vacío de 1x1: sirve para validar un proyecto recién escrito sin volver a tener todos sus píxeles en memoria.
pub(crate) fn checking<T>(f: impl FnOnce() -> T) -> T {
    with_flag(&CHECKING, f)
}

#[derive(Serialize, Deserialize)]
struct RasterFile {
    w: u32,
    h: u32,
    png: String,
}

impl Serialize for Raster {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if BY_VERSION.get() {
            return s.serialize_u64(self.ver);
        }
        let fresh;
        let png: &[u8] = match self.png.0.get() {
            Some(png) => png,
            None => {
                let pm = PixmapRef::from_bytes(&self.data, self.w, self.h).ok_or_else(|| serde::ser::Error::custom("datos de mapa de bits incorrectos"))?;
                fresh = pm.to_owned().encode_png().map_err(|e| serde::ser::Error::custom(e.to_string()))?;
                self.png.store(fresh.clone(), PNG_CACHE_MAX);
                &fresh
            }
        };
        RasterFile { w: self.w, h: self.h, png: base64_encode(png) }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Raster {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let f = RasterFile::deserialize(d)?;
        let bytes = base64_decode(&f.png).ok_or_else(|| serde::de::Error::custom("mapa de bits dañado (base64)"))?;
        if CHECKING.get() {
            if !png_is_whole(&bytes, f.w, f.h) {
                return Err(serde::de::Error::custom("mapa de bits dañado (PNG)"));
            }
            return Ok(Raster::new(1, 1));
        }
        let pm = Pixmap::decode_png(&bytes).map_err(|e| serde::de::Error::custom(format!("mapa de bits dañado (PNG): {e}")))?;
        if pm.width() > MAX_SIDE || pm.height() > MAX_SIDE {
            return Err(serde::de::Error::custom("mapa de bits demasiado grande"));
        }
        let raster = Raster::from_pixmap(pm);
        // Los bytes del archivo valen como PNG ya codificado, si pasan la misma comprobación que se hace al guardar.
        if png_is_whole(&bytes, raster.w, raster.h) {
            raster.png.store(bytes, PNG_CACHE_MAX);
        }
        Ok(raster)
    }
}

/// ¿Es un PNG entero de `w` x `h`? Recorre los bloques y comprueba la suma de control de cada uno, sin descomprimir.
fn png_is_whole(png: &[u8], w: u32, h: u32) -> bool {
    let Some(mut rest) = png.strip_prefix(b"\x89PNG\r\n\x1a\n") else { return false };
    if w > MAX_SIDE || h > MAX_SIDE {
        return false;
    }
    let (mut first, mut pixels) = (true, false);
    while rest.len() >= 12 {
        let len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        let Some(end) = len.checked_add(8).filter(|end| *end <= rest.len() - 4) else { return false };
        let (kind, body) = (&rest[4..8], &rest[8..end]);
        if crc32fast::hash(&rest[4..end]).to_be_bytes() != rest[end..end + 4] {
            return false;
        }
        if first && (kind != b"IHDR" || body.len() != 13 || body[..4] != w.to_be_bytes() || body[4..8] != h.to_be_bytes()) {
            return false;
        }
        first = false;
        pixels |= kind == b"IDAT";
        rest = &rest[end + 4..];
        if kind == b"IEND" {
            return pixels && rest.is_empty();
        }
    }
    false
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub(crate) fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut val = [255u8; 256];
    for (i, c) in B64.iter().enumerate() {
        val[*c as usize] = i as u8;
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.chunks(4) {
        let pad = c.iter().rev().take_while(|b| **b == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut n = 0u32;
        for (i, b) in c.iter().enumerate() {
            let v = if *b == b'=' && i >= 4 - pad { 0 } else { val[*b as usize] };
            if v == 255 {
                return None;
            }
            n = n << 6 | v as u32;
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        for n in 0..20usize {
            let data: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&data)).unwrap(), data);
        }
        assert!(base64_decode("abc").is_none());
        assert!(base64_decode("ab!d").is_none());
    }

    fn line(color: [u8; 4], width: f32) -> crate::model::Stroke {
        crate::model::Stroke::shape(crate::model::ShapeKind::Line, [4.0, 20.0], [60.0, 20.0], color, width, None)
    }

    #[test]
    fn stamping_a_stroke_paints_pixels_and_erasing_clears_them() {
        let mut r = Raster::new(64, 40);
        crate::render::stamp_stroke(&mut r, &line([10, 200, 30, 255], 6.0));
        assert!(!r.is_blank());
        assert_eq!(r.pick([30.0, 20.0]), Some([10, 200, 30, 255]));
        assert_eq!(r.pick([30.0, 2.0]), None);
        crate::render::erase_segment(&mut r, [30.0, 20.0], [30.0, 20.0], 12.0);
        assert_eq!(r.pick([30.0, 20.0]), None);
        assert!(r.pick([8.0, 20.0]).is_some());
    }

    #[test]
    fn drawing_with_raster_roundtrips_and_old_drawings_still_load() {
        let mut r = Raster::new(64, 40);
        crate::render::stamp_stroke(&mut r, &line([200, 20, 20, 255], 4.0));
        let d = crate::model::Drawing { share: 0, strokes: vec![], raster: Some(std::sync::Arc::new(r)) };
        assert!(!d.is_empty());
        let back: crate::model::Drawing = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back.pick([30.0, 20.0]), Some([200, 20, 20, 255]));
        // Un dibujo guardado antes de existir los mapas de bits no trae el campo `raster`.
        let old: crate::model::Drawing = serde_json::from_str(r#"{"strokes":[]}"#).unwrap();
        assert!(old.raster.is_none() && old.is_empty());
    }

    #[test]
    fn bitmap_layers_export_their_pixels() {
        let mut p = crate::model::Project::demo();
        p.layers.clear();
        let mut l = crate::model::Layer::new("Píxeles");
        l.kind = crate::model::LayerKind::Bitmap;
        let mut r = Raster::new(p.width, p.height);
        crate::render::stamp_stroke(&mut r, &crate::model::Stroke::shape(crate::model::ShapeKind::Line, [100.0, 100.0], [300.0, 100.0], [255, 0, 0, 255], 20.0, None));
        l.keys.insert(0, std::sync::Arc::new(crate::model::Drawing { share: 0, strokes: vec![], raster: Some(std::sync::Arc::new(r)) }));
        p.layers.push(l);
        let pm = crate::render::render_frame_opts(&p, 0, 1.0, true).unwrap();
        let px = pm.pixel(200, 100).unwrap();
        assert!(px.red() > 200 && px.alpha() == 255, "el píxel rojo debe salir en la exportación");
        assert_eq!(pm.pixel(200, 400).unwrap().alpha(), 0);
    }

    #[test]
    fn raster_png_roundtrip_keeps_pixels() {
        let mut r = Raster::new(32, 16);
        assert!(r.is_blank());
        r.edit(|pm| pm.fill(tiny_skia::Color::from_rgba8(200, 40, 20, 255)));
        assert!(!r.is_blank());
        let json = serde_json::to_string(&r).unwrap();
        let back: Raster = serde_json::from_str(&json).unwrap();
        assert_eq!((back.w, back.h), (32, 16));
        assert_eq!(back.data, r.data);
        assert_eq!(back.pick([3.0, 3.0]), Some([200, 40, 20, 255]));
        assert_eq!(back.pick([99.0, 3.0]), None);
    }

    #[test]
    fn the_encoded_png_is_reused_until_the_pixels_change() {
        let mut r = Raster::new(32, 16);
        r.edit(|pm| pm.fill(tiny_skia::Color::from_rgba8(200, 40, 20, 128)));
        let first = serde_json::to_string(&r).unwrap();
        let png = r.png.0.get().expect("queda guardado").as_ptr();
        assert_eq!(serde_json::to_string(&r).unwrap(), first);
        assert_eq!(r.png.0.get().unwrap().as_ptr(), png, "no se codifica otra vez");
        assert!(r.clone().png.0.get().is_none(), "la copia se va a editar");
        r.edit(|pm| pm.fill(tiny_skia::Color::BLACK));
        assert!(r.png.0.get().is_none());
        assert_ne!(serde_json::to_string(&r).unwrap(), first);
        r.composite_over(&Raster::new(32, 16), [0, 0, 32, 16], 1.0);
        assert!(r.png.0.get().is_none(), "componer también cambia los píxeles");
        // Al abrir, los bytes del archivo se aprovechan y al guardar sale lo mismo.
        let back: Raster = serde_json::from_str(&first).unwrap();
        assert!(back.png.0.get().is_some());
        assert_eq!(serde_json::to_string(&back).unwrap(), first);
    }

    #[test]
    fn the_png_cache_respects_its_cap() {
        let cache = PngCache::default();
        cache.store(vec![0; 100], 0);
        assert!(cache.0.get().is_none(), "lo que no entra no se guarda");
    }
}
