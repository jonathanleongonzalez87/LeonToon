//! Selección rectangular de píxeles en capas de mapa de bits: elegir con un arrastre (o Ctrl+A),
//! mover, copiar al portapapeles y borrar.

use super::*;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Gesto sobre una zona levantada: la capa sin la zona, la zona original y la transformación acumulada (mover, escalar, girar).
pub(super) struct RDrag {
    base: crate::raster::Raster,
    float: Pixmap,
    xf: tiny_skia::Transform,
}

const HANDLE_PX: f32 = 9.0;
const ROT_PX: f32 = 26.0;

fn region(r: &crate::raster::Raster, b: [i32; 4]) -> Option<Pixmap> {
    let (w, h) = ((b[2] - b[0]) as u32, (b[3] - b[1]) as u32);
    let mut pm = Pixmap::new(w, h)?;
    let d = pm.data_mut();
    for y in 0..h {
        let si = (((b[1] as u32 + y) * r.w + b[0] as u32) * 4) as usize;
        let di = (y * w * 4) as usize;
        d[di..di + (w * 4) as usize].copy_from_slice(r.data().get(si..si + (w * 4) as usize)?);
    }
    Some(pm)
}

fn clear(r: &mut crate::raster::Raster, b: [i32; 4]) {
    r.edit(|pm| {
        let w = pm.width();
        let d = pm.data_mut();
        for y in b[1]..b[3] {
            let s = ((y as u32 * w + b[0] as u32) * 4) as usize;
            d[s..s + (b[2] - b[0]) as usize * 4].fill(0);
        }
    });
}

impl LeonApp {
    /// Zona elegida de la capa de mapa de bits actual, recortada a la escena.
    pub(super) fn rsel_rect(&self) -> Option<[i32; 4]> {
        let (name, b) = self.rsel.as_ref()?;
        let b = *b;
        let (w, h) = (self.project.width as i32, self.project.height as i32);
        let b = [b[0].max(0), b[1].max(0), b[2].min(w), b[3].min(h)];
        (*name == self.layer().name && self.layer().kind == LayerKind::Bitmap && b[0] < b[2] && b[1] < b[3]).then_some(b)
    }

    pub(super) fn rsel_all(&mut self) {
        self.rsel = Some((self.layer().name.clone(), [0, 0, self.project.width as i32, self.project.height as i32]));
        self.say("Lienzo entero elegido: Ctrl+C copia, Supr borra, arrastra para desplazar");
    }

    /// Edita los píxeles del dibujo que se ve (con un dibujo reutilizado, cambian todos sus usos).
    fn with_raster<R>(&mut self, f: impl FnOnce(&mut crate::raster::Raster) -> R) -> Option<R> {
        let at = self.frame;
        let mut d = self.project.layers[self.cl].drawing_at_mut(at)?;
        let r = Arc::make_mut(d.raster.as_mut()?);
        Some(f(r))
    }

    /// Levanta la zona: la quita de la capa y la deja lista para transformarla.
    fn rsel_lift(&mut self, b: [i32; 4]) -> bool {
        let lifted = self.with_raster(|r| {
            let float = region(r, b)?;
            let mut base = r.clone();
            clear(&mut base, b);
            Some((base, float))
        }).flatten();
        match lifted {
            Some((base, float)) => {
                self.rdrag = Some(RDrag { base, float, xf: tiny_skia::Transform::from_translate(b[0] as f32, b[1] as f32) });
                true
            }
            None => false,
        }
    }

    /// G, S o R sobre la zona elegida (Issue #217): la levanta y devuelve su transformación de partida.
    pub(super) fn rsel_modal_begin(&mut self) -> Option<tiny_skia::Transform> {
        let b = self.rsel_rect()?;
        self.rsel_lift(b).then(|| self.rdrag.as_ref().map(|d| d.xf)).flatten()
    }

    /// La zona levantada con la transformación de partida más `delta` (siempre desde la partida: no se acumula).
    pub(super) fn rsel_modal_apply(&mut self, xf0: tiny_skia::Transform, delta: tiny_skia::Transform) {
        let Some(mut d) = self.rdrag.take() else { return };
        d.xf = xf0.post_concat(delta);
        self.rsel_redraw(d);
    }

    /// Pulsar con la Selección en una capa de mapa de bits: asas de la zona (girar, escalar), arrastrarla o empezar otra.
    pub(super) fn rsel_begin(&mut self, p: [f32; 2], shift: bool) -> Gesture {
        if let Some(b) = self.rsel_rect() {
            if !self.layer().locked {
                let tol = HANDLE_PX / self.view_scale();
                let (bf, c) = ([b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32], [(b[0] + b[2]) as f32 * 0.5, (b[1] + b[3]) as f32 * 0.5]);
                let near = |q: [f32; 2]| (q[0] - p[0]).abs() <= tol && (q[1] - p[1]).abs() <= tol;
                let rot = [c[0], bf[1] - ROT_PX / self.view_scale()];
                let corners = [[bf[0], bf[1]], [bf[2], bf[1]], [bf[2], bf[3]], [bf[0], bf[3]]];
                if near(rot) && self.rsel_lift(b) {
                    return Gesture::SelRotate { center: c, last: (p[1] - c[1]).atan2(p[0] - c[0]) };
                }
                for (i, q) in corners.iter().enumerate() {
                    if near(*q) && self.rsel_lift(b) {
                        return Gesture::SelScale { anchor: corners[(i + 2) % 4], last: p, keep: !shift };
                    }
                }
                if p[0] >= bf[0] && p[0] < bf[2] && p[1] >= bf[1] && p[1] < bf[3] && self.rsel_lift(b) {
                    return Gesture::Move { last: p };
                }
            }
        }
        Gesture::Marquee { start: p, cur: p, add: false }
    }

    /// Redibuja la capa con la zona transformada y deja la caja de la zona alrededor del resultado.
    fn rsel_redraw(&mut self, d: RDrag) {
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        // Un simple desplazamiento va a píxeles enteros para no desenfocar.
        let xf = if d.xf.is_translate() { tiny_skia::Transform::from_translate(d.xf.tx.round(), d.xf.ty.round()) } else { d.xf };
        let (fw, fh) = (d.float.width() as f32, d.float.height() as f32);
        let mut pts = [tiny_skia::Point::from_xy(0.0, 0.0), tiny_skia::Point::from_xy(fw, 0.0), tiny_skia::Point::from_xy(fw, fh), tiny_skia::Point::from_xy(0.0, fh)];
        xf.map_points(&mut pts);
        let min = |f: fn(&tiny_skia::Point) -> f32| pts.iter().map(f).fold(f32::MAX, f32::min);
        let max = |f: fn(&tiny_skia::Point) -> f32| pts.iter().map(f).fold(f32::MIN, f32::max);
        let b = [min(|p| p.x).floor() as i32, min(|p| p.y).floor() as i32, max(|p| p.x).ceil() as i32, max(|p| p.y).ceil() as i32];
        let drawn = self.with_raster(|r| {
            r.edit(|pm| {
                pm.data_mut().copy_from_slice(&d.base.data());
                pm.draw_pixmap(0, 0, d.float.as_ref(), &paint, xf, None);
            });
        });
        if drawn.is_some() {
            self.changed = true;
        }
        self.rsel = Some((self.layer().name.clone(), b));
        self.rdrag = Some(d);
    }

    /// Sigue el arrastre de la zona levantada.
    pub(super) fn rsel_move(&mut self, last: [f32; 2], p: [f32; 2]) {
        let Some(mut d) = self.rdrag.take() else { return };
        d.xf = d.xf.post_translate(p[0] - last[0], p[1] - last[1]);
        self.rsel_redraw(d);
    }

    /// Escalar o girar la zona levantada; devuelve el gesto actualizado.
    pub(super) fn rsel_xform(&mut self, g: Gesture, p: [f32; 2]) -> Gesture {
        let Some(mut d) = self.rdrag.take() else { return g };
        let out = match g {
            Gesture::SelScale { anchor, last, keep } => {
                let (dx0, dy0) = (last[0] - anchor[0], last[1] - anchor[1]);
                let (dx1, dy1) = (p[0] - anchor[0], p[1] - anchor[1]);
                let (sx, sy) = if keep {
                    let l0 = (dx0 * dx0 + dy0 * dy0).sqrt();
                    let s = if l0 > 1e-3 { (dx1 * dx1 + dy1 * dy1).sqrt() / l0 } else { 1.0 };
                    (s, s)
                } else {
                    let q = |a: f32, b: f32| if a.abs() > 1e-3 { b / a } else { 1.0 };
                    (q(dx0, dx1), q(dy0, dy1))
                };
                if sx.abs() > 0.01 && sy.abs() > 0.01 && ((sx - 1.0).abs() > 1e-5 || (sy - 1.0).abs() > 1e-5) {
                    let delta = tiny_skia::Transform::from_translate(-anchor[0], -anchor[1]).post_scale(sx, sy).post_translate(anchor[0], anchor[1]);
                    d.xf = d.xf.post_concat(delta);
                }
                Gesture::SelScale { anchor, last: p, keep }
            }
            Gesture::SelRotate { center, last } => {
                let a = (p[1] - center[1]).atan2(p[0] - center[0]);
                let deg = (a - last).to_degrees();
                if deg.abs() > 1e-4 {
                    d.xf = d.xf.post_concat(tiny_skia::Transform::from_rotate_at(deg, center[0], center[1]));
                }
                Gesture::SelRotate { center, last: a }
            }
            other => other,
        };
        self.rsel_redraw(d);
        out
    }

    pub(super) fn rsel_finish(&mut self, start: [f32; 2], cur: [f32; 2]) {
        let (w, h) = (self.project.width as i32, self.project.height as i32);
        let b = [
            start[0].min(cur[0]).floor().max(0.0) as i32,
            start[1].min(cur[1]).floor().max(0.0) as i32,
            (start[0].max(cur[0]).ceil() as i32).min(w),
            (start[1].max(cur[1]).ceil() as i32).min(h),
        ];
        if (b[2] - b[0]).max(b[3] - b[1]) as f32 * self.view_scale() < 3.0 || b[0] >= b[2] || b[1] >= b[3] {
            self.rsel = None;
            return;
        }
        self.rsel = Some((self.layer().name.clone(), b));
        self.say(format!("Zona elegida {}×{}: Ctrl+C copia, Supr borra, arrastra para desplazar", b[2] - b[0], b[3] - b[1]));
    }

    pub(super) fn rsel_delete(&mut self) -> bool {
        let Some(b) = self.rsel_rect() else { return false };
        if self.locked() {
            return true;
        }
        self.checkpoint();
        self.with_raster(|r| {
            clear(r, b);
        });
        self.say("Zona borrada");
        true
    }

    pub(super) fn rsel_copy(&mut self) -> bool {
        // Lo último copiado manda: el bloque de fotogramas anterior deja de pegarse.
        self.frame_clip.clear();
        let Some(b) = self.rsel_rect() else { return false };
        let Some(pm) = self.layer().drawing_at(self.frame).and_then(|d| d.raster.as_ref()).and_then(|r| region(r, b)) else {
            self.say("No hay píxeles que copiar");
            return true;
        };
        let mut bytes = Vec::with_capacity(pm.data().len());
        for p in pm.data().chunks_exact(4) {
            let a = p[3] as u32;
            if a == 0 {
                bytes.extend([0, 0, 0, 0]);
            } else {
                bytes.extend([0, 1, 2].map(|c| ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8));
                bytes.push(p[3]);
            }
        }
        let img = arboard::ImageData { width: pm.width() as usize, height: pm.height() as usize, bytes: bytes.into() };
        match arboard::Clipboard::new().and_then(|mut c| c.set_image(img)) {
            Ok(()) => self.say(format!("Zona copiada al portapapeles ({}×{})", pm.width(), pm.height())),
            Err(_) => self.say("No se pudo copiar al portapapeles"),
        }
        true
    }

    /// Recuadro de la zona elegida en el visor.
    pub(super) fn paint_rsel(&self, p: &egui::Painter, map: &dyn Fn([f32; 2]) -> Pos2) {
        let Some(b) = self.rsel.as_ref().filter(|(n, _)| *n == self.layer().name && self.layer().kind == LayerKind::Bitmap).map(|(_, b)| *b) else { return };
        let c = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(|q| map([q[0] as f32, q[1] as f32]));
        p.add(Shape::convex_polygon(c.to_vec(), Color32::from_rgba_unmultiplied(61, 180, 255, 25), EStroke::NONE));
        for i in 0..4 {
            p.extend(Shape::dashed_line(&[c[i], c[(i + 1) % 4]], stk(1.0, ACCENT), 5.0, 4.0));
        }
        for q in c {
            p.rect_filled(Rect::from_center_size(q, Vec2::splat(8.0)), 1.0, Color32::WHITE);
            p.rect_stroke(Rect::from_center_size(q, Vec2::splat(8.0)), 1.0, stk(1.0, ACCENT), EStrokeKind::Inside);
        }
        let top = map([(b[0] + b[2]) as f32 * 0.5, b[1] as f32]);
        let rot = map([(b[0] + b[2]) as f32 * 0.5, b[1] as f32 - ROT_PX / self.view_scale()]);
        p.line_segment([top, rot], stk(1.0, ACCENT));
        p.circle_filled(rot, 5.0, Color32::WHITE);
        p.circle_stroke(rot, 5.0, stk(1.2, ACCENT));
    }
}
