//! El «look de la mesa de trabajo» al exportar: la hoja sale con la luz de la mesa (debajo del dibujo) y el grano del papel
//! de estudio (encima), como se ve en el visor con la vista al 100 %. También decide qué variante del grano toca en cada
//! fotograma cuando se pide cambiar el papel con cada dibujo nuevo.

use crate::model::{LayerKind, Project};
use crate::paper::{self, Grain, GRAIN_LAYERS, TILE};
use crate::tracks::Prop;
use std::sync::OnceLock;
use tiny_skia::Pixmap;

/// Cuántas variantes del grano se turnan.
pub const VARIANTS: usize = 8;

/// Los valores de la mesa en el momento de exportar. Las texturas se generan al usarlas, en el hilo de la exportación.
#[derive(Debug)]
pub struct TableLook {
    pub grain: Grain,
    pub seed: u32,
    /// Opacidad base del grano (sin el peso de cada capa ni el fundido por tamaño).
    pub alpha: f32,
    /// Tamaño del grano elegido en la mesa, en porcentaje.
    pub paper_scale: f32,
    /// Color de la luz en el centro de la hoja, en RGBA premultiplicado.
    pub light: [u8; 4],
    /// Cambiar el papel con cada dibujo nuevo.
    pub vary: bool,
    tex: [OnceLock<Vec<u8>>; VARIANTS],
    steps: OnceLock<Vec<u8>>,
}

impl TableLook {
    pub fn new(grain: Grain, seed: u32, alpha: f32, paper_scale: f32, light: [u8; 4], vary: bool) -> Self {
        TableLook { grain, seed, alpha, paper_scale, light, vary, tex: Default::default(), steps: OnceLock::new() }
    }

    /// Variante del fotograma `f` de `p` (la composición que se exporta). Se cuenta desde el principio, así que no depende
    /// del rango que se exporte.
    pub fn variant_at(&self, p: &Project, f: u32) -> usize {
        if !self.vary {
            return 0;
        }
        let steps = self.steps.get_or_init(|| paper_variants(p, p.length.saturating_sub(1)));
        steps.get(f as usize).or(steps.last()).map_or(0, |&v| v as usize)
    }

    /// La luz de la mesa reflejada en el papel: va sobre el color de la hoja y debajo del dibujo.
    pub fn light_under(&self, pm: &mut Pixmap, scale: f32) {
        let [lr, lg, lb, la] = self.light.map(|c| c as f32);
        if la <= 0.0 {
            return;
        }
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        // Las mismas medidas que en el visor al 100 %: pleno hasta 10 px y se desvanece a 0,7 del ancho.
        let (r0, r1) = (10.0 * scale, w as f32 * 0.7);
        each_row(pm, |y, row| {
            let dy = y as f32 + 0.5 - cy;
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let dx = x as f32 + 0.5 - cx;
                let t = ((r1 - (dx * dx + dy * dy).sqrt()) / (r1 - r0).max(1e-3)).clamp(0.0, 1.0);
                let keep = 1.0 - la * t / 255.0;
                for (c, l) in px.iter_mut().zip([lr, lg, lb, la]) {
                    *c = (l * t + *c as f32 * keep + 0.5).min(255.0) as u8;
                }
            }
        });
    }

    /// El grano del papel sobre toda la hoja: las mismas tres capas, giros y desplazamientos que en el visor.
    pub fn grain_over(&self, pm: &mut Pixmap, scale: f32, variant: usize) {
        // Tamaño de un píxel de la textura al 100 %. Al exportar en pequeño se funde como en el visor alejado.
        let texel = paper::TEXEL * (self.paper_scale / 100.0);
        let fade = paper::grain_fade(scale.min(1.0), self.paper_scale);
        if fade <= 0.0 {
            return;
        }
        let v = variant % VARIANTS;
        let tex = self.tex[v].get_or_init(|| paper::grain_image(self.grain, self.seed.wrapping_add(v as u32)));
        let tile_px = (TILE as f32 * texel).min(8192.0) * scale;
        let base = self.alpha * fade * 1.25 / paper::layers_norm();
        const MASK: usize = TILE - 1;
        for l in &GRAIN_LAYERS {
            let a = ((base * l.weight).clamp(0.0, 1.0) * 255.0).round() as u32;
            if a == 0 {
                continue;
            }
            // De píxel de salida a píxel de la textura (16 bits de fracción). La textura es un gris: basta con R y A.
            let k = TILE as f32 / (tile_px * l.size);
            let (s, c) = l.angle.to_radians().sin_cos();
            let (dx_u, dx_v) = ((c * k * 65536.0) as i64, (s * k * 65536.0) as i64);
            let row_fn = |y: usize, row: &mut [u8]| {
                let (px, py) = (0.5, y as f32 + 0.5);
                let mut u = (((c * px - s * py) * k + l.offset[0] * TILE as f32 - 0.5) as f64 * 65536.0) as i64;
                let mut vv = (((s * px + c * py) * k + l.offset[1] * TILE as f32 - 0.5) as f64 * 65536.0) as i64;
                for out in row.chunks_exact_mut(4) {
                    let (x0, y0) = ((u >> 16) as usize & MASK, (vv >> 16) as usize & MASK);
                    let (x1, y1) = ((x0 + 1) & MASK, (y0 + 1) & MASK);
                    let (fx, fy) = ((u >> 8) as u32 & 255, (vv >> 8) as u32 & 255);
                    let ws = [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy];
                    let is = [y0 * TILE + x0, y0 * TILE + x1, y1 * TILE + x0, y1 * TILE + x1];
                    let (mut g, mut al) = (0u32, 0u32);
                    for (i, wt) in is.into_iter().zip(ws) {
                        g += tex[i * 4] as u32 * wt;
                        al += tex[i * 4 + 3] as u32 * wt;
                    }
                    let (g, al) = ((((g >> 16) * a) + 127) / 255, (((al >> 16) * a) + 127) / 255);
                    let keep = 255 - al;
                    for (ch, src) in out.iter_mut().zip([g, g, g, al]) {
                        *ch = (src + (*ch as u32 * keep + 127) / 255).min(255) as u8;
                    }
                    u += dx_u;
                    vv += dx_v;
                }
            };
            each_row(pm, row_fn);
        }
    }
}

/// Aplica `f` a cada fila de la imagen; las imágenes grandes se reparten entre los hilos de la máquina (con un tope).
fn each_row(pm: &mut Pixmap, f: impl Fn(usize, &mut [u8]) + Sync) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let threads = if w * h > 150_000 { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) } else { 1 };
    let per = h.div_ceil(threads);
    std::thread::scope(|sc| {
        for (i, part) in pm.data_mut().chunks_mut(per * w * 4).enumerate() {
            let f = &f;
            sc.spawn(move || part.chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| f(i * per + y, row)));
        }
    });
}

fn mix(h: u64, v: u64) -> u64 {
    (h.rotate_left(23) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn hash_str(s: &str) -> u64 {
    s.bytes().fold(1, |h, b| mix(h, b as u64))
}

/// Anota en `sig[f]` qué dibujos de `p` se ven en cada fotograma. Solo cuentan los dibujos (y las fotos de Stop Motion):
/// mover la cámara o una capa, el texto, el video o el código de tiempo no son un dibujo nuevo.
fn sign_drawings(p: &Project, sig: &mut [u64], depth: u8) {
    let any_solo = p.layers.iter().any(|l| l.solo);
    for (li, layer) in p.layers.iter().enumerate() {
        if matches!(layer.kind, LayerKind::Collection | LayerKind::Solid | LayerKind::Text | LayerKind::TimeCode | LayerKind::Video | LayerKind::Audio) {
            continue;
        }
        // La misma regla que `Project::shows`, con lo que no cambia de un fotograma a otro calculado una sola vez.
        let anc = p.ancestors(li);
        let chain = || std::iter::once(layer).chain(anc.iter().map(|&a| &p.layers[a]));
        if !chain().all(|l| l.visible && l.opacity > 0.0) || (any_solo && !chain().any(|l| l.solo)) {
            continue;
        }
        let fades = layer.parent.is_some() || chain().any(|l| l.tracks.has(Prop::Opacity));
        let shown = |f: u32| chain().all(|l| l.active_at(f)) && (!fades || p.effective_at(li, f).o > 0.0);
        let id = li as u64 + 1;
        match layer.kind {
            LayerKind::Precomp => {
                let Some(comp) = layer.precomp.and_then(|c| p.comp(c)) else { continue };
                if depth >= 8 {
                    continue;
                }
                let rest = (sig.len() as u32).saturating_sub(layer.in_f);
                // Un plano alargado sigue mostrando su dibujo.
                let len = if comp.panel { rest } else { rest.min(comp.length) } as usize;
                let mut sub = p.shell();
                sub.layers = comp.layers.clone();
                sub.length = comp.length.max(len as u32);
                sub.comps = p.comps.clone();
                let mut inner = vec![0u64; len];
                sign_drawings(&sub, &mut inner, depth + 1);
                for (i, &h) in inner.iter().enumerate() {
                    let f = layer.in_f + i as u32;
                    if h != 0 && shown(f) {
                        sig[f as usize] = mix(mix(sig[f as usize], id), h);
                    }
                }
            }
            LayerKind::StopMotion => {
                let Some(r) = &layer.stopmotion else { continue };
                let Some(folder) = p.sm.folder(r, p.base_dir.as_deref()) else { continue };
                for (f, h) in sig.iter_mut().enumerate() {
                    let Some(idx) = folder.seq.item_for_project_frame(r.start, p.fps, f as u32) else { continue };
                    let item = &folder.seq.items[idx];
                    if item.visible && shown(f as u32) {
                        *h = mix(mix(*h, id), hash_str(&item.source));
                    }
                }
            }
            _ => {
                let mut keys = layer.keys.iter().peekable();
                let mut cur: Option<u32> = None;
                for (f, h) in sig.iter_mut().enumerate() {
                    while let Some((&k, d)) = keys.next_if(|(&k, _)| k as usize <= f) {
                        cur = (!d.is_empty()).then_some(k);
                    }
                    if let Some(k) = cur {
                        if shown(f as u32) {
                            *h = mix(mix(*h, id), k as u64);
                        }
                    }
                }
            }
        }
    }
}

/// Variante del grano de cada fotograma, de 0 a `upto`: avanza una cada vez que cambia algún dibujo visible respecto del
/// fotograma anterior y se mantiene mientras los dibujos se sostienen.
pub fn paper_variants(p: &Project, upto: u32) -> Vec<u8> {
    let mut sig = vec![0u64; upto as usize + 1];
    sign_drawings(p, &mut sig, 0);
    let mut v = 0;
    let mut out = Vec::with_capacity(sig.len());
    for f in 0..sig.len() {
        if f > 0 && sig[f] != sig[f - 1] {
            v = (v + 1) % VARIANTS as u8;
        }
        out.push(v);
    }
    out
}

/// Huella de todo lo que decide las variantes (y de nada más): cuesta mucho menos que recorrer los fotogramas.
fn drawings_stamp(p: &Project) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (p.length, p.fps, &p.base_dir).hash(&mut h);
    let lists = std::iter::once((0, p.length, &p.layers)).chain(p.comps.iter().map(|c| (c.id, c.length, &c.layers)));
    for (comp, length, layers) in lists {
        (comp, length, layers.len()).hash(&mut h);
        for l in layers {
            (std::mem::discriminant(&l.kind), l.visible, l.solo, l.opacity.to_bits(), l.in_f, l.out_f, l.uid, l.group, l.parent, l.precomp).hash(&mut h);
            if l.tracks.has(Prop::Opacity) {
                serde_json::to_vec(&l.tracks).unwrap_or_default().hash(&mut h);
            }
            for (k, d) in &l.keys {
                (k, d.is_empty()).hash(&mut h);
            }
            if let Some(r) = &l.stopmotion {
                r.start.hash(&mut h);
                if let Some(folder) = p.sm.folder(r, p.base_dir.as_deref()) {
                    folder.seq.fps.hash(&mut h);
                    for i in &folder.seq.items {
                        (&i.source, i.visible, i.exposure).hash(&mut h);
                    }
                }
            }
        }
    }
    h.finish()
}

/// Las variantes de la composición abierta, guardadas para el visor: solo se vuelven a contar cuando cambian sus dibujos.
#[derive(Default)]
pub struct StepCache {
    stamp: Option<u64>,
    steps: Vec<u8>,
}

impl StepCache {
    /// Variante del fotograma `f` de `p`.
    pub fn at(&mut self, p: &Project, f: u32) -> usize {
        let stamp = drawings_stamp(p);
        if self.stamp != Some(stamp) {
            self.stamp = Some(stamp);
            self.steps = paper_variants(p, p.length.saturating_sub(1));
        }
        self.steps.get(f as usize).or(self.steps.last()).map_or(0, |&v| v as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Drawing, Layer, Stroke};
    use std::sync::Arc;

    fn drawing() -> Arc<Drawing> {
        let s: Stroke = Project::demo()
            .layers
            .iter()
            .flat_map(|l| l.keys.values())
            .flat_map(|d| d.strokes.iter())
            .next()
            .expect("la muestra tiene trazos")
            .clone();
        Arc::new(Drawing { share: 0, strokes: vec![s], raster: None })
    }

    /// Una capa con dibujos en esos fotogramas.
    fn layer(keys: &[u32]) -> Layer {
        let mut l = Layer::new("dibujos");
        for &k in keys {
            l.keys.insert(k, drawing());
        }
        l
    }

    fn scene(layers: Vec<Layer>) -> Project {
        let mut p = Project::blank(64, 48, 24, 12);
        p.layers = layers;
        p
    }

    #[test]
    fn the_paper_changes_with_each_new_drawing_and_holds_while_it_is_held() {
        let p = scene(vec![layer(&[0, 3, 4]), layer(&[0, 6])]);
        assert_eq!(paper_variants(&p, 11), [0, 0, 0, 1, 2, 2, 3, 3, 3, 3, 3, 3]);
        // El mismo fotograma da siempre el mismo papel, se cuente hasta donde se cuente.
        assert_eq!(paper_variants(&p, 4), [0, 0, 0, 1, 2]);
    }

    #[test]
    fn the_variants_go_round_a_fixed_set() {
        let keys: Vec<u32> = (0..12).collect();
        assert_eq!(paper_variants(&scene(vec![layer(&keys)]), 11), [0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3]);
    }

    #[test]
    fn only_what_is_seen_counts() {
        let mut hidden = layer(&[0, 2, 4]);
        hidden.visible = false;
        let mut clear = layer(&[0, 5]);
        clear.opacity = 0.0;
        assert_eq!(paper_variants(&scene(vec![hidden, clear, layer(&[0])]), 7), [0; 8]);
        // Que la capa salga o entre sí es un cambio de dibujo; un dibujo vacío deja la hoja sin ese dibujo.
        let mut l = layer(&[0]);
        (l.in_f, l.out_f) = (2, Some(4));
        assert_eq!(paper_variants(&scene(vec![l]), 7), [0, 0, 1, 1, 1, 2, 2, 2]);
        let mut l = layer(&[0]);
        l.keys.insert(3, Arc::new(Drawing::default()));
        assert_eq!(paper_variants(&scene(vec![l]), 4), [0, 0, 0, 1, 1]);
    }

    #[test]
    fn drawings_inside_a_precomp_also_count() {
        let mut p = scene(vec![layer(&[2, 5])]);
        p.precompose(&[0]).expect("se puede precomponer");
        assert_eq!(p.layers[0].kind, LayerKind::Precomp);
        assert_eq!(paper_variants(&p, 6), [0, 0, 1, 1, 1, 2, 2]);
    }

    #[test]
    fn the_viewer_recounts_only_when_the_drawings_or_the_open_composition_change() {
        let mut p = scene(vec![layer(&[0, 3])]);
        let mut c = StepCache::default();
        assert_eq!((c.at(&p, 2), c.at(&p, 3)), (0, 1));
        // Sin cambios no se vuelve a contar: lo guardado se usa tal cual.
        c.steps = vec![7; 12];
        p.layers[0].name = "otro nombre".into();
        assert_eq!(c.at(&p, 3), 7);
        p.layers[0].keys.insert(2, drawing());
        assert_eq!((c.at(&p, 2), c.at(&p, 3)), (1, 2), "un dibujo nuevo");
        p.layers[0].visible = false;
        assert_eq!(c.at(&p, 3), 0, "una capa oculta");
        p.layers[0].visible = true;
        p.precompose(&[0]).expect("se puede precomponer");
        assert_eq!(c.at(&p, 3), 2);
        c.steps = vec![7; 12];
        assert!(p.enter_comp(0, 0, 0));
        assert!(p.in_comp());
        assert_eq!(c.at(&p, 3), 2, "al abrir una composición se cuenta la suya");
    }

    #[test]
    fn grain_over_matches_the_viewer_formula_and_is_deterministic() {
        let t = TableLook::new(Grain::PrensadoFrio, 1, 0.3, 100.0, [0; 4], false);
        let mut a = Pixmap::new(96, 64).unwrap();
        a.fill(tiny_skia::Color::from_rgba8(200, 200, 200, 255));
        let mut b = a.clone();
        t.grain_over(&mut a, 1.0, 0);
        t.grain_over(&mut b, 1.0, 0);
        assert_eq!(a.data(), b.data());
        assert!(a.data().chunks(4).any(|p| p[0] != 200) && a.data().chunks(4).all(|p| p[3] == 255), "hay fibra y sigue opaco");
        let mut other = Pixmap::new(96, 64).unwrap();
        other.fill(tiny_skia::Color::from_rgba8(200, 200, 200, 255));
        t.grain_over(&mut other, 1.0, 1);
        assert_ne!(a.data(), other.data(), "otra variante, otro dibujo de fibra");
    }

    /// Tiempos para el informe: `cargo test --release -- --ignored --nocapture table_look_cost`.
    #[test]
    #[ignore = "medición"]
    fn table_look_cost() {
        for (w, h) in [(1280u32, 720u32), (1920, 1080)] {
            let t = TableLook::new(Grain::PrensadoFrio, 1, 0.3, 100.0, [120, 100, 80, 60], false);
            let t0 = std::time::Instant::now();
            let mut pm = Pixmap::new(w, h).unwrap();
            t.grain_over(&mut pm, 1.0, 0);
            eprintln!("{w}x{h}: primera (con textura) {:?}", t0.elapsed());
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                t.light_under(&mut pm, 1.0);
            }
            eprintln!("{w}x{h}: luz {:?}", t0.elapsed() / 10);
            let t0 = std::time::Instant::now();
            for _ in 0..10 {
                t.grain_over(&mut pm, 1.0, 0);
            }
            eprintln!("{w}x{h}: grano {:?}", t0.elapsed() / 10);
        }
        for look in [false, true] {
            let mut p = Project::demo();
            if look {
                p.table = Some(std::sync::Arc::new(TableLook::new(Grain::PrensadoFrio, 1, 0.3, 100.0, [120, 100, 80, 60], true)));
            }
            let path = std::env::temp_dir().join(format!("leontoon_coste_{}.png", std::process::id()));
            let t0 = std::time::Instant::now();
            for f in 0..24 {
                crate::render::export_png_opts(&p, f, 1.0, false, &path).unwrap();
            }
            let size = std::fs::metadata(&path).unwrap().len();
            eprintln!("fotograma {}x{} a PNG, look {look}: {:?}, {} KB", p.width, p.height, t0.elapsed() / 24, size / 1024);
            let _ = std::fs::remove_file(&path);
        }
        for (frames, layers) in [(240u32, 8usize), (2000, 20), (20000, 20)] {
            let keys: Vec<u32> = (0..frames).step_by(2).collect();
            let mut p = scene((0..layers).map(|_| layer(&keys)).collect());
            p.length = frames;
            let t0 = std::time::Instant::now();
            std::hint::black_box(paper_variants(&p, frames - 1));
            eprintln!("variantes {frames} fotogramas x {layers} capas: {:?}", t0.elapsed());
            let mut c = StepCache::default();
            c.at(&p, 0);
            let t0 = std::time::Instant::now();
            std::hint::black_box(c.at(&p, frames - 1));
            eprintln!("variantes {frames} fotogramas x {layers} capas, ya guardadas: {:?}", t0.elapsed());
        }
    }
}
