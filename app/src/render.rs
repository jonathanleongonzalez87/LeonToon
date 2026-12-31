//! Dibujo "fuera de pantalla" para exportar: PNG, secuencias, hoja de sprites y GIF animado.

use crate::model::{Drawing, Layer, LayerKind, Project, Rgba, Stroke, XKey};
use crate::raster::Raster;
use crate::space3d::Warp;
use std::path::Path;
use tiny_skia::{BlendMode, Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, PixmapRef, Transform};

/// Pinta un trazo en los píxeles de una capa de mapa de bits (mismo aspecto que el trazo vectorial).
pub fn stamp_stroke(r: &mut Raster, s: &Stroke) {
    let d = Drawing { share: 0, strokes: vec![s.clone()], raster: None };
    r.edit(|pm| draw_drawing(pm, &d, Transform::identity()));
}

/// Borra con un pincel redondo de diámetro `width` a lo largo del segmento a→b.
pub fn erase_segment(r: &mut Raster, a: [f32; 2], b: [f32; 2], width: f32) {
    r.edit(|pm| {
        let mut p = Paint::default();
        p.set_color(Color::BLACK);
        p.blend_mode = BlendMode::Clear;
        p.anti_alias = true;
        if a == b {
            if let Some(path) = PathBuilder::from_circle(a[0], a[1], (width * 0.5).max(0.5)) {
                pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(a[0], a[1]);
        pb.line_to(b[0], b[1]);
        if let Some(path) = pb.finish() {
            let st = tiny_skia::Stroke { width: width.max(1.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            pm.stroke_path(&path, &p, &st, Transform::identity(), None);
        }
    });
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
    p.anti_alias = true;
    p
}

/// Transformación de una capa (giro y escala alrededor del centro de la cámara) y luego la escala de salida.
pub fn layer_transform(t: &XKey, w: f32, h: f32, scale: f32) -> Transform {
    let (cx, cy) = (w / 2.0 + t.ax, h / 2.0 + t.ay);
    Transform::from_translate(-cx, -cy)
        .post_scale(t.s, t.s)
        .post_rotate(t.r)
        .post_translate(cx + t.x, cy + t.y)
        .post_scale(scale, scale)
}

pub fn draw_drawing(pm: &mut Pixmap, d: &Drawing, tr: Transform) {
    // Capas de mapa de bits: los píxeles van debajo de los trazos.
    if let Some(r) = &d.raster {
        if let Some(pr) = PixmapRef::from_bytes(&r.data(), r.w, r.h) {
            let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
            pm.draw_pixmap(0, 0, pr, &pp, tr, None);
        }
    }
    for s in &d.strokes {
        if !s.is_plain() && !s.points.is_empty() {
            // Trazo vectorial de grosor variable: los polígonos se rellenan juntos (unión, sin doble mezcla).
            if let (Some(f), true) = (s.fill, s.points.len() >= 3) {
                let mut pb = PathBuilder::new();
                pb.move_to(s.points[0][0], s.points[0][1]);
                for p in &s.points[1..] {
                    pb.line_to(p[0], p[1]);
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(f), FillRule::Winding, tr, None);
                }
            }
            let mut pb = PathBuilder::new();
            for poly in s.pieces() {
                if poly.len() < 3 {
                    continue;
                }
                pb.move_to(poly[0][0], poly[0][1]);
                for v in &poly[1..] {
                    pb.line_to(v[0], v[1]);
                }
                pb.close();
            }
            if let Some(path) = pb.finish() {
                pm.fill_path(&path, &paint(s.color), FillRule::Winding, tr, None);
            }
            continue;
        }
        if s.points.len() == 1 {
            let p = s.points[0];
            if let Some(path) = PathBuilder::from_circle(p[0], p[1], (s.width * 0.5).max(0.25)) {
                pm.fill_path(&path, &paint(s.color), FillRule::Winding, tr, None);
            }
            continue;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(s.points[0][0], s.points[0][1]);
        for p in &s.points[1..] {
            pb.line_to(p[0], p[1]);
        }
        if s.closed {
            pb.close();
        }
        let Some(path) = pb.finish() else { continue };
        if let Some(f) = s.fill {
            pm.fill_path(&path, &paint(f), FillRule::Winding, tr, None);
        }
        let stroke = tiny_skia::Stroke {
            width: s.width.max(0.1),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&path, &paint(s.color), &stroke, tr, None);
    }
}

/// El modo de fusión de una capa en tiny-skia.
fn blend_mode(b: crate::model::Blend) -> BlendMode {
    use crate::model::Blend;
    match b {
        Blend::Normal => BlendMode::SourceOver,
        Blend::Multiply => BlendMode::Multiply,
        Blend::Screen => BlendMode::Screen,
        Blend::Overlay => BlendMode::Overlay,
        Blend::Darken => BlendMode::Darken,
        Blend::Lighten => BlendMode::Lighten,
        Blend::Difference => BlendMode::Difference,
        Blend::Add => BlendMode::Plus,
    }
}

/// La composición **principal** del proyecto, aunque se esté editando una precomposición (es lo que se exporta).
pub fn render_frame_opts(p: &Project, frame: u32, scale: f32, transparent: bool) -> Option<Pixmap> {
    if p.in_comp() {
        return render_scene_opts(&p.root_clone(), frame, scale, transparent);
    }
    render_scene_opts(p, frame, scale, transparent)
}

/// La composición que se está editando ahora (la del visor): la principal o la precomposición abierta.
pub fn render_scene_opts(p: &Project, frame: u32, scale: f32, transparent: bool) -> Option<Pixmap> {
    render_scene_depth(p, frame, scale, transparent, 0)
}

fn render_scene_depth(p: &Project, frame: u32, scale: f32, transparent: bool, depth: u8) -> Option<Pixmap> {
    let (fw, fh) = (p.width as f32, p.height as f32);
    let w = ((fw * scale).round() as u32).max(1);
    let h = ((fh * scale).round() as u32).max(1);
    let mut pm = Pixmap::new(w, h)?;
    if !transparent {
        let b = p.background;
        pm.fill(Color::from_rgba8(b[0], b[1], b[2], b[3]));
    }
    // El look de la mesa (solo lo lleva la copia que se exporta): la luz bajo el dibujo y el grano encima.
    let table = p.table.as_deref().filter(|_| !transparent);
    if let Some(t) = table {
        t.light_under(&mut pm, scale);
    }
    let any_solo = p.layers.iter().any(|l| l.solo);
    for (li, layer) in p.layers.iter().enumerate().rev() {
        if p.collection_of(li).is_some() {
            continue; // lo dibuja su colección
        }
        if layer.kind == LayerKind::Collection {
            draw_group(&mut pm, p, li, frame, scale, any_solo, depth)?;
        } else {
            draw_layer(&mut pm, p, li, frame, scale, any_solo, depth);
        }
    }
    if let Some(t) = table {
        t.grain_over(&mut pm, scale, t.variant_at(p, frame));
    }
    Some(pm)
}

/// Dibuja una colección: sus capas (y las colecciones que contiene, a cualquier profundidad) se componen aparte y el conjunto se
/// mezcla con su opacidad y su modo de fusión.
fn draw_group(pm: &mut Pixmap, p: &Project, ci: usize, frame: u32, scale: f32, any_solo: bool, depth: u8) -> Option<()> {
    let layer = &p.layers[ci];
    if !layer.visible || !layer.active_at(frame) {
        return Some(());
    }
    let op = (layer.opacity * p.effective_at(ci, frame).o).clamp(0.0, 1.0);
    if op <= 0.0 {
        return Some(());
    }
    let mut gp = Pixmap::new(pm.width(), pm.height())?;
    for m in p.members_of(ci).into_iter().rev() {
        if p.layers[m].kind == LayerKind::Collection {
            draw_group(&mut gp, p, m, frame, scale, any_solo, depth)?;
        } else {
            draw_layer(&mut gp, p, m, frame, scale, any_solo, depth);
        }
    }
    let pp = PixmapPaint { opacity: op, blend_mode: blend_mode(layer.blend), ..Default::default() };
    pm.draw_pixmap(0, 0, gp.as_ref(), &pp, Transform::identity(), None);
    Some(())
}

/// Dibuja una precomposición: su contenido se compone aparte, en su propio tiempo (el cuadro de fuera menos la entrada de su
/// barra), y se mezcla con la transformación, la opacidad y el modo de fusión de la capa. Con un tope de niveles por si un archivo
/// roto trae una precomposición que se contiene a sí misma.
fn draw_precomp(pm: &mut Pixmap, p: &Project, li: usize, frame: u32, scale: f32, any_solo: bool, depth: u8) -> Option<()> {
    let layer = &p.layers[li];
    let t = p.effective_at(li, frame);
    let op = (layer.opacity * t.o).clamp(0.0, 1.0);
    if !p.shows(li, frame, any_solo) || op <= 0.0 || depth >= 8 {
        return Some(());
    }
    let Some(comp) = layer.precomp.and_then(|id| p.comp(id)) else { return Some(()) };
    let mut local = frame.saturating_sub(layer.in_f);
    if local >= comp.length {
        // Un plano del storyboard alargado en la línea de tiempo sostiene su último cuadro; otra precomposición se acaba.
        if !comp.panel {
            return Some(());
        }
        local = comp.length.saturating_sub(1);
    }
    let mut sub = p.shell();
    sub.layers = comp.layers.clone();
    sub.length = comp.length;
    sub.comps = p.comps.clone();
    let inner = render_scene_depth(&sub, local, scale, true, depth + 1)?;
    let (fw, fh) = (p.width as f32, p.height as f32);
    // El contenido ya está en píxeles: la transformación de la capa va de píxeles a escena y otra vez a píxeles.
    let tr = if t.is_identity() { Transform::identity() } else { layer_transform(&t, fw, fh, scale).pre_scale(1.0 / scale, 1.0 / scale) };
    let pp = PixmapPaint { opacity: op, blend_mode: blend_mode(layer.blend), quality: FilterQuality::Bilinear, ..Default::default() };
    pm.draw_pixmap(0, 0, inner.as_ref(), &pp, tr, None);
    Some(())
}

/// Dibuja una capa (con su transformación, la de sus madres y la de su colección) sobre `pm`.
fn draw_layer(pm: &mut Pixmap, p: &Project, li: usize, frame: u32, scale: f32, any_solo: bool, depth: u8) -> Option<()> {
    let layer = &p.layers[li];
    if layer.kind == LayerKind::Precomp {
        return draw_precomp(pm, p, li, frame, scale, any_solo, depth);
    }
    let t = p.effective_at(li, frame);
    let op = (layer.opacity * t.o).clamp(0.0, 1.0);
    if !p.shows(li, frame, any_solo) || op <= 0.0 {
        return Some(());
    }
    // Una capa 3D inclinada (o con escala por eje o anclaje Z): se dibuja plana, tal cual, y se alabea en perspectiva sobre `pm`.
    let warp = p.layer_warp(li, frame);
    if warp == Warp::Hidden {
        return Some(()); // de canto: no se ve
    }
    if let Warp::Matrix(hm) = warp {
        let mut flat = Pixmap::new(pm.width(), pm.height())?;
        draw_layer_flat(&mut flat, p, li, frame, scale, &XKey::default(), 1.0, BlendMode::SourceOver)?;
        // La capa plana está en píxeles de salida (escala `scale`): la homografía va de píxeles a píxeles.
        let sc = [scale, scale, 1.0];
        let hp = [0, 1, 2].map(|i| [0, 1, 2].map(|j| hm[i][j] * sc[i] / sc[j]));
        warp_over(pm, &flat, &hp, op, blend_mode(layer.blend));
        return Some(());
    }
    draw_layer_flat(pm, p, li, frame, scale, &t, op, blend_mode(layer.blend))
}

/// Alabea `src` con la homografía `h` (de píxel de `src` a píxel de `pm`, con la profundidad en la tercera fila) y lo mezcla sobre `pm`
/// con la opacidad y el modo de fusión. Para cada píxel de destino se invierte la homografía y se muestrea `src` en bilineal
/// (premultiplicado; fuera de `src` es transparente, así el borde sale suavizado). Lo que cae a menos de `MIN_DEPTH` de la cámara no se dibuja.
fn warp_over(pm: &mut Pixmap, src: &Pixmap, h: &[[f32; 3]; 3], op: f32, blend: BlendMode) {
    use crate::space3d::{inverse, project, MIN_DEPTH};
    let Some(inv) = inverse(h) else { return };
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    // Rectángulo de destino: el de las cuatro esquinas de `src` si todas están delante de la cámara; si no, toda la pantalla.
    let cs = [[0.0, 0.0], [sw as f32, 0.0], [sw as f32, sh as f32], [0.0, sh as f32]].map(|c| project(h, c));
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, pw, ph);
    if cs.iter().all(|c| c.is_some()) {
        let pts: Vec<[f32; 3]> = cs.iter().flatten().copied().collect();
        let (lo_x, hi_x) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
        let (lo_y, hi_y) = pts.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
        x0 = (lo_x.floor() as i64 - 1).clamp(0, pw as i64) as i32;
        y0 = (lo_y.floor() as i64 - 1).clamp(0, ph as i64) as i32;
        x1 = (hi_x.ceil() as i64 + 1).clamp(0, pw as i64) as i32;
        y1 = (hi_y.ceil() as i64 + 1).clamp(0, ph as i64) as i32;
    }
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let Some(mut out) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
    let (ow, sd) = (out.width() as usize, src.data());
    let max_lam = 1.0 / MIN_DEPTH as f64;
    let rs = sw as usize * 4;
    let fetch = |qx: i32, qy: i32| -> [u32; 4] {
        if qx < 0 || qy < 0 || qx >= sw || qy >= sh {
            return [0; 4];
        }
        let i = (qy as usize * sw as usize + qx as usize) * 4;
        [sd[i] as u32, sd[i + 1] as u32, sd[i + 2] as u32, sd[i + 3] as u32]
    };
    // Una fila de destino: u, v y lam cambian linealmente a lo largo de ella, así que se avanza sumando.
    let row_fn = |y: i32, row: &mut [u8]| {
        let (px, py) = (x0 as f64 + 0.5, y as f64 + 0.5);
        let mut un = inv[0][0] * px + inv[0][1] * py + inv[0][2];
        let mut vn = inv[1][0] * px + inv[1][1] * py + inv[1][2];
        let mut lam = inv[2][0] * px + inv[2][1] * py + inv[2][2];
        for o in row.chunks_exact_mut(4) {
            // 1/lam es la profundidad del punto del plano que cae en este píxel (detrás de la cámara o demasiado cerca, nada).
            // Está dentro de `src` si -1 px < u/lam < ancho y lo mismo en v: se comprueba sin dividir.
            if lam > 0.0 && lam < max_lam && un > -lam && vn > -lam && un < sw as f64 * lam && vn < sh as f64 * lam {
                let r = 1.0 / lam;
                // su + 1 y sv + 1 son positivos (se comprobó arriba): truncar es el piso, sin llamar a `floor`.
                let (su, sv) = (un * r + 0.5, vn * r + 0.5);
                let (iu, iv) = (su as i32, sv as i32);
                let (tx, ty) = (((su - iu as f64) * 256.0) as u32, ((sv - iv as f64) * 256.0) as u32);
                let (ix, iy) = (iu - 1, iv - 1);
                let ws = [(256 - tx) * (256 - ty), tx * (256 - ty), (256 - tx) * ty, tx * ty];
                if ix >= 0 && iy >= 0 && ix + 1 < sw && iy + 1 < sh {
                    // Los cuatro texeles están dentro: acceso directo.
                    let i = (iy as usize * sw as usize + ix as usize) * 4;
                    let (a, b) = (&sd[i..i + 8], &sd[i + rs..i + rs + 8]);
                    for c in 0..4 {
                        let acc = a[c] as u32 * ws[0] + a[c + 4] as u32 * ws[1] + b[c] as u32 * ws[2] + b[c + 4] as u32 * ws[3];
                        o[c] = ((acc + 32768) >> 16) as u8;
                    }
                } else {
                    let ts = [fetch(ix, iy), fetch(ix + 1, iy), fetch(ix, iy + 1), fetch(ix + 1, iy + 1)];
                    for c in 0..4 {
                        let acc = ts[0][c] * ws[0] + ts[1][c] * ws[1] + ts[2][c] * ws[2] + ts[3][c] * ws[3];
                        o[c] = ((acc + 32768) >> 16) as u8;
                    }
                }
            }
            un += inv[0][0];
            vn += inv[1][0];
            lam += inv[2][0];
        }
    };
    // Las filas son independientes: las cuadros grandes se reparten entre los hilos de la máquina (con un tope).
    let mut rows: Vec<(i32, &mut [u8])> = out.data_mut().chunks_mut(ow * 4).enumerate().map(|(i, r)| (y0 + i as i32, r)).collect();
    let threads = if ow * rows.len() > 150_000 { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) } else { 1 };
    if threads <= 1 {
        for (y, r) in rows.iter_mut() {
            row_fn(*y, r);
        }
    } else {
        let per = rows.len().div_ceil(threads);
        let row_fn = &row_fn;
        std::thread::scope(|sc| {
            for part in rows.chunks_mut(per) {
                sc.spawn(move || {
                    for (y, r) in part.iter_mut() {
                        row_fn(*y, r);
                    }
                });
            }
        });
    }
    let pp = PixmapPaint { opacity: op, blend_mode: blend, ..Default::default() };
    pm.draw_pixmap(x0, y0, out.as_ref(), &pp, Transform::identity(), None);
}

/// Dibuja el contenido de una capa (sin precomposición) sobre `pm` con la transformación `t`, la opacidad `op` y el modo de fusión `blend`.
#[allow(clippy::too_many_arguments)]
fn draw_layer_flat(pm: &mut Pixmap, p: &Project, li: usize, frame: u32, scale: f32, t: &XKey, op: f32, blend: BlendMode) -> Option<()> {
    let layer = &p.layers[li];
    let (fw, fh) = (p.width as f32, p.height as f32);
    let (w, h) = (pm.width(), pm.height());
    if layer.kind == LayerKind::StopMotion {
        draw_stopmotion(pm, p, layer, frame, t, scale, op, blend);
        return Some(());
    }
    if layer.kind == LayerKind::Video {
        draw_video(pm, p, layer, frame, t, scale, op, blend);
        return Some(());
    }
    // Capa de color sólido: un rectángulo del tamaño del lienzo que se mueve, gira y escala con la transformación de la capa
    // (sin transformar, llena todo el lienzo), con su opacidad y su modo de fusión.
    if layer.kind == LayerKind::Solid {
        let mut lp = Pixmap::new(w, h)?;
        let c = layer.solid;
        if t.is_identity() {
            lp.fill(Color::from_rgba8(c[0], c[1], c[2], c[3]));
        } else {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
            paint.anti_alias = true;
            let rect = tiny_skia::Rect::from_xywh(0.0, 0.0, fw, fh)?;
            lp.fill_rect(rect, &paint, layer_transform(t, fw, fh, scale), None);
        }
        let pp = PixmapPaint { opacity: op, blend_mode: blend, ..Default::default() };
        pm.draw_pixmap(0, 0, lp.as_ref(), &pp, Transform::identity(), None);
        return Some(());
    }
    // Texto (subtítulos): una caja con el texto, colocada según su anclaje.
    if layer.kind == LayerKind::Text {
        if let Some(par) = &layer.text {
            if !par.text.trim().is_empty() {
                let bx = crate::tcdraw::render_text(par, fw)?;
                let (x, y) = crate::tcdraw::place_at(par.anchor, par.margin, bx.width() as f32, bx.height() as f32, fw, fh);
                let tr = Transform::from_translate(x, y).post_concat(layer_transform(t, fw, fh, scale));
                let pp = PixmapPaint { opacity: op, blend_mode: blend, quality: FilterQuality::Bilinear, ..Default::default() };
                pm.draw_pixmap(0, 0, bx.as_ref(), &pp, tr, None);
            }
        }
        return Some(());
    }
    // Time Code: una caja con el tiempo, colocada según su anclaje y movida con la transformación de la capa.
    if layer.kind == LayerKind::TimeCode {
        let par = layer.tc.unwrap_or_default();
        let bx = crate::tcdraw::render_box(&par, &crate::tcdraw::runs(p, layer, frame))?;
        let (x, y) = crate::tcdraw::place(&par, bx.width() as f32, bx.height() as f32, fw, fh);
        let tr = Transform::from_translate(x, y).post_concat(layer_transform(t, fw, fh, scale));
        let pp = PixmapPaint { opacity: op, blend_mode: blend, quality: FilterQuality::Bilinear, ..Default::default() };
        pm.draw_pixmap(0, 0, bx.as_ref(), &pp, tr, None);
        return Some(());
    }
    if let Some(d) = layer.drawing_at(frame) {
        let mut lp = Pixmap::new(w, h)?;
        draw_drawing(&mut lp, d, layer_transform(t, fw, fh, scale));
        let pp = PixmapPaint { opacity: op, blend_mode: blend, ..Default::default() };
        pm.draw_pixmap(0, 0, lp.as_ref(), &pp, Transform::identity(), None);
    }
    Some(())
}
/// Dibuja la foto que toca en este cuadro de una capa Stop Motion, con el mismo cálculo de cuadros, ajuste y transformación
/// que el visor. Se lee el **original** (reducido al tamaño que hace falta) y nunca se modifica. Si la carpeta, la foto o la
/// secuencia faltan, la capa no dibuja nada (la exportación no falla por eso).
fn draw_stopmotion(pm: &mut Pixmap, p: &Project, layer: &Layer, frame: u32, t: &XKey, scale: f32, op: f32, blend: BlendMode) {
    let Some(r) = &layer.stopmotion else { return };
    let Some(folder) = p.sm.folder(r, p.base_dir.as_deref()) else { return };
    let Some(idx) = folder.seq.item_for_project_frame(r.start, p.fps, frame) else { return };
    let item = &folder.seq.items[idx];
    let Some(src) = folder.seq.source(&item.source).filter(|_| item.visible) else { return };
    if src.width == 0 || src.height == 0 {
        return;
    }
    let (fw, fh) = (p.width as f32, p.height as f32);
    // La foto se reduce a lo que se va a ver: no hace falta pasar 24 megapíxeles para un fotograma de 1280 px.
    let max_side = (fw.max(fh) * scale * t.s.abs()).ceil().clamp(16.0, 8192.0) as u32;
    let Some(photo) = p.sm.photo(&folder, src, max_side) else { return };
    draw_fitted(pm, p, &photo.pixmap, (src.width as f32, src.height as f32), t, scale, op, blend);
}

/// Dibuja el cuadro del video que toca, ajustado al lienzo igual que en el visor. Si falta en la caché, no dibuja nada (la
/// exportación lo comprueba antes).
#[allow(clippy::too_many_arguments)]
fn draw_video(pm: &mut Pixmap, p: &Project, layer: &Layer, frame: u32, t: &XKey, scale: f32, op: f32, blend: BlendMode) {
    let (Some(v), Some(n), Some(root)) = (&layer.video, layer.video_frame(frame, p.fps), crate::media::cache_root()) else { return };
    if !crate::media::valid_key(&v.key) {
        return;
    }
    // Sin reducir: reducir en cada tamaño de vista costaba más que dibujar, y así vale lo que se precargó.
    let Some(photo) = p.sm.photo_file(&v.key, &root.join(&v.key), &crate::media::frame_file(n), crate::media::MAX_SIDE) else { return };
    let size = (photo.pixmap.width() as f32, photo.pixmap.height() as f32);
    draw_fitted(pm, p, &photo.pixmap, size, t, scale, op, blend);
}

/// Una imagen ajustada al lienzo sin deformarse, con la transformación de la capa. `size` es su tamaño original (la imagen
/// puede venir reducida).
#[allow(clippy::too_many_arguments)]
fn draw_fitted(pm: &mut Pixmap, p: &Project, img: &Pixmap, (sw, sh): (f32, f32), t: &XKey, scale: f32, op: f32, blend: BlendMode) {
    let (fw, fh) = (p.width as f32, p.height as f32);
    let fit = (fw / sw).min(fh / sh);
    let k = img.width() as f32 / sw;
    let (rw, rh) = (sw * fit, sh * fit);
    let fit_t = Transform::from_translate((fw - rw) / 2.0, (fh - rh) / 2.0).pre_scale(fit / k, fit / k);
    let full = layer_transform(t, fw, fh, scale).pre_concat(fit_t);
    let paint = PixmapPaint { opacity: op, quality: FilterQuality::Bicubic, blend_mode: blend, ..Default::default() };
    pm.draw_pixmap(0, 0, img.as_ref(), &paint, full, None);
}

pub fn render_frame(p: &Project, frame: u32, scale: f32) -> Option<Pixmap> {
    render_frame_opts(p, frame, scale, false)
}

pub fn export_png_opts(p: &Project, frame: u32, scale: f32, transparent: bool, path: &Path) -> Result<(), String> {
    let pm = render_frame_opts(p, frame, scale, transparent).ok_or("No se pudo crear la imagen")?;
    pm.save_png(path).map_err(|e| e.to_string())
}

/// Exporta los fotogramas a..=b como fotograma_0001.png, … en una carpeta.
/// El avance de una exportación que corre en otro hilo: la fracción hecha (de 0 a 1), la fase en que va y si se pidió cancelar.
#[derive(Default)]
pub struct Progress {
    per_mille: std::sync::atomic::AtomicU32,
    cancel: std::sync::atomic::AtomicBool,
    phase: std::sync::Mutex<String>,
}

impl Progress {
    pub fn set(&self, frac: f32) {
        self.per_mille.store((frac.clamp(0.0, 1.0) * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        self.per_mille.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
    }

    pub fn cancel(&self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_phase(&self, s: &str) {
        if let Ok(mut p) = self.phase.lock() {
            *p = s.to_string();
        }
    }

    pub fn phase(&self) -> String {
        self.phase.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

/// Anota el avance (`done` de `total` pasos, entre `from` y `to` del total) y devuelve Err si se pidió cancelar.
fn step(progress: Option<&Progress>, done: u32, total: u32, from: f32, to: f32) -> Result<(), String> {
    if let Some(pr) = progress {
        if pr.cancelled() {
            return Err("Exportación cancelada".into());
        }
        pr.set(from + (to - from) * done as f32 / total.max(1) as f32);
    }
    Ok(())
}

pub fn export_sequence_range(p: &Project, dir: &Path, a: u32, b: u32, scale: f32, transparent: bool, progress: Option<&Progress>) -> Result<u32, String> {
    let mut n = 0;
    let b = b.min(p.length - 1);
    let total = b.saturating_sub(a) + 1;
    if let Some(pr) = progress {
        pr.set_phase("Dibujando los fotogramas");
    }
    for f in a..=b {
        step(progress, n, total, 0.0, 1.0)?;
        let path = dir.join(format!("fotograma_{:04}.png", f + 1));
        export_png_opts(p, f, scale, transparent, &path)?;
        n += 1;
    }
    step(progress, n, total, 0.0, 1.0)?;
    Ok(n)
}

/// Hoja de sprites: todos los fotogramas a..=b en una cuadrícula, más un .json con dónde está cada uno.
pub fn export_sprite_sheet(
    p: &Project,
    path: &Path,
    a: u32,
    b: u32,
    scale: f32,
    columns: u32,
    transparent: bool,
    progress: Option<&Progress>,
) -> Result<u32, String> {
    let b = b.min(p.length - 1);
    let n = b.saturating_sub(a) + 1;
    let cols = columns.clamp(1, n.max(1));
    let rows = n.div_ceil(cols);
    let cw = ((p.width as f32 * scale).round() as u32).max(1);
    let ch = ((p.height as f32 * scale).round() as u32).max(1);
    if (cw as u64 * cols as u64) > 16384 || (ch as u64 * rows as u64) > 16384 {
        return Err("La hoja sería demasiado grande: baja la escala o el rango".into());
    }
    // La hoja entera vive en memoria: 64 Mpx son 256 MB (unos 30 fotogramas 1080p al 100 %).
    if (cw as u64 * cols as u64) * (ch as u64 * rows as u64) > 64 << 20 {
        return Err("La hoja sería demasiado grande: baja la escala o el rango".into());
    }
    let mut sheet = Pixmap::new(cw * cols, ch * rows).ok_or("No se pudo crear la imagen")?;
    let mut frames = Vec::new();
    if let Some(pr) = progress {
        pr.set_phase("Dibujando los fotogramas de la hoja");
    }
    for (i, f) in (a..=b).enumerate() {
        step(progress, i as u32, n, 0.0, 0.95)?;
        let pm = render_frame_opts(p, f, scale, transparent).ok_or("No se pudo crear la imagen")?;
        let (x, y) = ((i as u32 % cols) * cw, (i as u32 / cols) * ch);
        sheet.draw_pixmap(x as i32, y as i32, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        frames.push(serde_json::json!({ "frame": f + 1, "x": x, "y": y, "w": cw, "h": ch }));
    }
    if let Some(pr) = progress {
        pr.set_phase("Guardando la hoja y su .json");
    }
    sheet.save_png(path).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({ "image": path.file_name().map(|s| s.to_string_lossy().to_string()),
        "fps": p.fps, "frameWidth": cw, "frameHeight": ch, "columns": cols, "frames": frames });
    std::fs::write(path.with_extension("json"), serde_json::to_string_pretty(&meta).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn export_gif_range(p: &Project, path: &Path, a: u32, b: u32, max_width: u32, progress: Option<&Progress>) -> Result<(), String> {
    let scale = (max_width as f32 / p.width as f32).min(1.0);
    let w = ((p.width as f32 * scale).round() as u32).clamp(1, 65535);
    let h = ((p.height as f32 * scale).round() as u32).clamp(1, 65535);
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = gif::Encoder::new(std::io::BufWriter::new(file), w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
    enc.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
    let delay = ((100.0 / p.fps as f32).round() as u16).max(2);
    let last = b.min(p.length - 1);
    let total = last.saturating_sub(a) + 1;
    if let Some(pr) = progress {
        pr.set_phase("Dibujando y comprimiendo los fotogramas del GIF");
    }
    for f in a..=last {
        step(progress, f - a, total, 0.0, 1.0)?;
        let pm = render_frame(p, f, scale).ok_or("No se pudo crear la imagen")?;
        let mut rgba: Vec<u8> = Vec::with_capacity((pm.width() * pm.height() * 4) as usize);
        for px in pm.pixels() {
            let c = px.demultiply();
            rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), 255]);
        }
        let mut frame = gif::Frame::from_rgba_speed(pm.width() as u16, pm.height() as u16, &mut rgba, 10);
        frame.delay = delay;
        enc.write_frame(&frame).map_err(|e| e.to_string())?;
    }
    step(progress, total, total, 0.0, 1.0)?;
    Ok(())
}

/// ffprobe, que viene junto a ffmpeg (o está en el PATH).
pub fn find_ffprobe(ffmpeg: &Path) -> Option<std::path::PathBuf> {
    let exe = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let beside = ffmpeg.parent().map(|d| d.join(exe)).filter(|c| c.is_file());
    beside.or_else(|| std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(exe)).find(|c| c.is_file()))
}

/// Busca ffmpeg: el que señaló la persona, en el PATH, junto al programa o donde lo deja winget. No se mira en Descargas ni en
/// carpetas sueltas: abrir un proyecto puede lanzarlo sin preguntar.
pub fn find_ffmpeg() -> Option<std::path::PathBuf> {
    if let Some(p) = crate::media::chosen_ffmpeg() {
        return Some(p);
    }
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            let c = d.join(exe);
            if c.is_file() {
                return Some(c);
            }
        }
    }
    if let Ok(me) = std::env::current_exe() {
        if let Some(c) = me.parent().map(|d| d.join(exe)).filter(|c| c.is_file()) {
            return Some(c);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let packages = std::path::PathBuf::from(local).join("Microsoft").join("WinGet").join("Packages");
        let found = std::fs::read_dir(packages).ok().and_then(|rd| {
            rd.flatten().filter(|e| e.file_name().to_string_lossy().to_lowercase().contains("ffmpeg")).find_map(|e| search_dir(&e.path(), exe, 2))
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

fn search_dir(dir: &Path, exe: &str, depth: u32) -> Option<std::path::PathBuf> {
    let c = dir.join(exe);
    if c.is_file() {
        return Some(c);
    }
    if depth == 0 {
        return None;
    }
    let mut dirs: Vec<std::path::PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    // Las carpetas de ffmpeg primero
    dirs.sort_by_key(|p| !p.to_string_lossy().to_lowercase().contains("ffmpeg"));
    dirs.into_iter().take(60).find_map(|d| search_dir(&d, exe, depth - 1))
}

/// La orden de ffmpeg que arma un MP4 con los fotogramas que le llegan por la entrada estándar (RGBA sin comprimir, de
/// `size` píxeles) y, si hay, el WAV de audio.
pub fn video_command(ffmpeg: &Path, fps: u32, size: (u32, u32), audio: Option<&Path>, out: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"]).arg(format!("{}x{}", size.0, size.1)).arg("-r").arg(fps.to_string()).args(["-i", "-"]);
    if let Some(wav) = audio {
        cmd.arg("-i").arg(wav);
    }
    cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
    if audio.is_some() {
        // Sin «-shortest»: la mezcla se corta a los 480 s y el video no debe cortarse con ella.
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    // Con todos los hilos, ffmpeg llega a 930 MB a 1080p y deja el equipo sin responder; con 4 son unos 540 MB.
    cmd.args(["-threads", "4"]);
    cmd.arg(out);
    cmd
}

/// Exporta los fotogramas a..=b a un MP4. Con `audio` (un WAV con la mezcla de ese tramo), el vídeo lleva sonido.
/// ffmpeg escribe en un archivo aparte junto a `path`, que solo pasa a llamarse así si todo sale bien: si algo falla o
/// se cancela, no queda nada a medias y el archivo que hubiera antes sigue como estaba.
pub fn export_video(p: &Project, ffmpeg: &Path, path: &Path, a: u32, b: u32, scale: f32, audio: Option<&Path>, progress: Option<&Progress>) -> Result<u32, String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let part = path.with_extension(format!("parcial-{}-{}.mp4", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let result = encode_video(p, ffmpeg, &part, a, b, scale, audio, progress).and_then(|n| {
        std::fs::rename(&part, path).map_err(|e| format!("No se pudo guardar el vídeo (¿está abierto en otro programa?): {e}"))?;
        Ok(n)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    } else if let Some(pr) = progress {
        pr.set(1.0);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn encode_video(p: &Project, ffmpeg: &Path, out: &Path, a: u32, b: u32, scale: f32, audio: Option<&Path>, progress: Option<&Progress>) -> Result<u32, String> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    let b = b.min(p.length - 1);
    let total = b.saturating_sub(a) + 1;
    let size = (((p.width as f32 * scale).round() as u32).max(1), ((p.height as f32 * scale).round() as u32).max(1));
    let mut cmd = video_command(ffmpeg, p.fps, size, audio, out);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::media::FFMPEG_FLAGS);
    }
    let mut child = cmd.spawn().map_err(|e| format!("No se pudo iniciar ffmpeg: {e}"))?;
    let (Some(mut stdin), Some(mut stderr)) = (child.stdin.take(), child.stderr.take()) else { return Err("No se pudo hablar con ffmpeg".into()) };
    // Los errores se van leyendo aparte (si nadie los lee, ffmpeg se frena) y solo se guarda el final.
    let errors = std::thread::spawn(move || {
        let (mut tail, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Ok(n @ 1..) = stderr.read(&mut buf) {
            tail.extend_from_slice(&buf[..n]);
            tail.drain(..tail.len().saturating_sub(4096));
        }
        String::from_utf8_lossy(&tail).into_owned()
    });
    // Los fotogramas se escriben en otro hilo: así «Cancelar» responde aunque ffmpeg deje de leer. Uno en espera como mucho.
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(1);
    let writer = std::thread::spawn(move || {
        for frame in rx {
            if stdin.write_all(&frame).is_err() {
                break;
            }
        }
    });
    let cancelled = || progress.map_or(false, |pr| pr.cancelled());
    if let Some(pr) = progress {
        pr.set_phase("Dibujando y codificando el vídeo");
    }
    let drawn = || -> Result<(), String> {
        for (n, f) in (a..=b).enumerate() {
            step(progress, n as u32, total, 0.0, 0.9)?;
            let mut data = render_frame_opts(p, f, scale, false).ok_or("No se pudo crear la imagen")?.take();
            straight_alpha(&mut data);
            loop {
                match tx.try_send(data) {
                    Ok(()) => break,
                    // ffmpeg ya no lee (falló, o `-shortest` cortó al acabarse el audio): su salida dirá cuál fue.
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Ok(()),
                    Err(std::sync::mpsc::TrySendError::Full(d)) => data = d,
                }
                step(progress, n as u32, total, 0.0, 0.9)?;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        Ok(())
    };
    let drawn = drawn();
    drop(tx); // fin de la entrada: ffmpeg termina el archivo
    if drawn.is_ok() {
        if let Some(pr) = progress {
            pr.set(0.9);
            pr.set_phase(if audio.is_some() { "Terminando el vídeo y el audio con ffmpeg" } else { "Terminando el vídeo con ffmpeg" });
        }
    }
    let status = loop {
        if drawn.is_err() || cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            break Err("Exportación cancelada".to_string());
        }
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => {
                let _ = child.kill();
                break Err(format!("Se perdió el contacto con ffmpeg: {e}"));
            }
        }
    };
    let _ = writer.join();
    let err = errors.join().unwrap_or_default();
    drawn?;
    if !status?.success() {
        return Err(format!("ffmpeg falló: {}", err.trim().lines().last().unwrap_or("error desconocido")));
    }
    Ok(total)
}

/// El dibujo lleva el color premultiplicado por la transparencia; ffmpeg (como un PNG) lo quiere sin premultiplicar.
fn straight_alpha(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4).filter(|px| px[3] != 255) {
        let a = px[3] as u32;
        for c in &mut px[..3] {
            *c = if a == 0 { 0 } else { ((*c as u32 * 255 + a / 2) / a).min(255) as u8 };
        }
    }
}

/// Guarda píxeles RGBA (de la captura de la ventana) como PNG.
pub fn save_rgba_png(w: u32, h: u32, rgba: &[u8], path: &Path) -> Result<(), String> {
    let mut pm = Pixmap::new(w, h).ok_or("Tamaño de imagen no válido")?;
    let data = pm.data_mut();
    if data.len() != rgba.len() {
        return Err("Tamaño de datos incorrecto".into());
    }
    // La captura es opaca, así que no hace falta premultiplicar.
    for (dst, src) in data.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    pm.save_png(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Interp;
    use crate::tracks::Prop;

    /// Una capa de color sólido rojo en un encuadre de 400×200 con fondo blanco (sin cámara: la de por defecto).
    fn solid_scene(is3d: bool, w: u32, h: u32) -> Project {
        let mut p = Project::blank(w, h, 24, 10);
        p.layers.clear();
        let mut l = Layer::new("rojo");
        l.kind = LayerKind::Solid;
        l.solid = [200, 0, 0, 255];
        l.is3d = is3d;
        l.depth = 0.0;
        p.layers.push(l);
        p
    }

    fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = pm.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    /// Una capa de color sólido 2D se mueve y se escala con su transformación; sin transformar, llena el lienzo.
    #[test]
    fn a_solid_layer_follows_its_position_and_scale() {
        let mut p = solid_scene(false, 400, 200);
        let full = render_frame(&p, 0, 1.0).unwrap();
        assert!(red_width(&full, 100) == 400);
        p.layers[0].tracks.set_all(0, &XKey { x: 100.0, ..XKey::default() });
        let moved = render_frame(&p, 0, 1.0).unwrap();
        assert_eq!(red_width(&moved, 100), 300, "corrida 100 px a la derecha: se ve el fondo a la izquierda");
        assert!(px(&moved, 50, 100)[1] > 200 && px(&moved, 150, 100)[1] < 100);
        p.layers[0].tracks.set_all(0, &XKey { s: 0.5, ..XKey::default() });
        let small = render_frame(&p, 0, 1.0).unwrap();
        assert_eq!(red_width(&small, 100), 200, "a la mitad, centrada");
    }

    fn red_width(pm: &Pixmap, y: u32) -> u32 {
        (0..pm.width()).filter(|x| px(pm, *x, y)[1] < 100).count() as u32
    }

    fn tilt(p: &mut Project, ry: f32) {
        p.layers[0].tracks.set(Prop::RotY, 0, [ry, 0.0], Interp::Linear);
    }

    #[test]
    fn una_capa_inclinada_se_exporta_mas_angosta_y_alabeada() {
        let mut p = solid_scene(true, 400, 200);
        let flat = render_frame(&p, 0, 1.0).unwrap();
        assert_eq!(red_width(&flat, 100), 400);
        tilt(&mut p, 45.0);
        let tilted = render_frame(&p, 0, 1.0).unwrap();
        // El píxel central conserva el color; el ancho ocupado baja de 0.85 del de la capa sin inclinar.
        let c = px(&tilted, 200, 100);
        assert!(c[0] > 190 && c[1] < 10, "centro: {c:?}");
        let w = red_width(&tilted, 100);
        assert!((w as f32) < 400.0 * 0.85, "ancho {w}");
        // Ry positivo aleja el borde derecho (se ve más bajo): el rincón de arriba a la derecha es fondo y el de arriba a la izquierda no.
        assert_eq!(px(&tilted, 397, 2), [255, 255, 255, 255]);
        assert!(px(&tilted, 70, 30)[1] < 10, "el lado cercano de la capa sigue ahí");
    }

    #[test]
    fn de_canto_o_detras_de_la_camara_no_se_dibuja_ni_hay_panico() {
        let mut p = solid_scene(true, 400, 200);
        tilt(&mut p, 90.0);
        let pm = render_frame(&p, 0, 1.0).unwrap();
        assert!(pm.data().chunks(4).all(|c| c == [255, 255, 255, 255]), "de canto: solo fondo");
        let mut p = solid_scene(true, 400, 200);
        p.layers[0].depth = -3000.0; // detrás de la cámara (en -2400)
        tilt(&mut p, 20.0);
        let pm = render_frame(&p, 0, 1.0).unwrap();
        assert!(pm.data().chunks(4).all(|c| c == [255, 255, 255, 255]), "detrás de la cámara: solo fondo");
    }

    #[test]
    fn las_capas_2d_y_las_3d_sin_inclinar_siguen_dibujando_byte_a_byte_lo_mismo() {
        let flat2d = render_frame(&solid_scene(false, 400, 200), 3, 0.5).unwrap();
        // Una capa 2D ignora las propiedades 3D, aunque vengan en el archivo.
        let mut p = solid_scene(false, 400, 200);
        tilt(&mut p, 50.0);
        p.layers[0].tracks.set(Prop::ScaleY, 0, [2.0, 0.0], Interp::Linear);
        assert_eq!(render_frame(&p, 3, 0.5).unwrap().data(), flat2d.data());
        // Una 3D en el plano de la cámara y sin inclinar sale igual que la 2D (camino afín).
        assert_eq!(render_frame(&solid_scene(true, 400, 200), 3, 0.5).unwrap().data(), flat2d.data());
        // Orientación Z sin inclinación = un giro más: el mismo camino afín que `Rotación`.
        let mut a = solid_scene(true, 400, 200);
        a.layers[0].tracks.set(Prop::OrientZ, 0, [30.0, 0.0], Interp::Linear);
        let mut b = solid_scene(true, 400, 200);
        b.layers[0].tracks.set(Prop::Rotation, 0, [30.0, 0.0], Interp::Linear);
        assert_eq!(render_frame(&a, 0, 1.0).unwrap().data(), render_frame(&b, 0, 1.0).unwrap().data());
    }

    #[test]
    fn en_el_visor_solo_se_compone_aparte_cuando_hay_inclinacion() {
        let mut p = solid_scene(true, 400, 200);
        assert!(!p.has_tilt_at(0));
        tilt(&mut p, 30.0);
        assert!(p.has_tilt_at(0));
        // Una capa 2D no cuenta aunque traiga inclinación.
        p.layers[0].is3d = false;
        assert!(!p.has_tilt_at(0));
    }

    /// Mide el costo del alabeo (`cargo test --release tiempos_del_alabeo -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn tiempos_del_alabeo() {
        for (w, h, scale) in [(1920u32, 1080u32, 1.0f32), (1280, 720, 0.5)] {
            let mut p = solid_scene(true, w, h);
            let t0 = std::time::Instant::now();
            for _ in 0..5 {
                let _ = render_frame(&p, 0, scale).unwrap();
            }
            println!("  sin inclinar: {:.1} ms", t0.elapsed().as_secs_f32() * 200.0);
            tilt(&mut p, 45.0);
            let t0 = std::time::Instant::now();
            let n = 5;
            for _ in 0..n {
                let _ = render_frame(&p, 0, scale).unwrap();
            }
            println!("{w}x{h} a escala {scale}: {:.1} ms por cuadro", t0.elapsed().as_secs_f32() * 1000.0 / n as f32);
            // Solo el alabeo (sin dibujar la capa plana ni mezclar).
            let hm = p.layer_homography(0, 0).unwrap();
            let sc = [scale, scale, 1.0];
            let hp = [0, 1, 2].map(|i| [0, 1, 2].map(|j| hm[i][j] * sc[i] / sc[j]));
            let mut src = Pixmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32).unwrap();
            src.fill(Color::from_rgba8(200, 0, 0, 255));
            let mut dst = Pixmap::new(src.width(), src.height()).unwrap();
            let t0 = std::time::Instant::now();
            for _ in 0..n {
                warp_over(&mut dst, &src, &hp, 1.0, BlendMode::SourceOver);
            }
            println!("  solo warp_over: {:.1} ms", t0.elapsed().as_secs_f32() * 1000.0 / n as f32);
        }
    }

    #[test]
    fn la_camara_de_un_nodo_con_roty_cambia_la_exportacion_y_la_de_dos_nodos_mira_al_interes() {
        let mut base = solid_scene(true, 400, 200);
        base.layers[0].depth = 0.0;
        let mut cam = Layer::new("cam");
        cam.kind = LayerKind::Camera;
        cam.is3d = true;
        cam.depth = -crate::model::CAM_DIST;
        base.layers.push(cam);
        let recto = render_frame(&base, 0, 1.0).unwrap();
        assert_eq!(red_width(&recto, 100), 400);
        // Un nodo: RotY = 5° de la cámara corre y deforma la capa; las 3D pasan por el alabeo.
        let mut a = base.clone();
        a.layers[1].tracks.set(Prop::RotY, 0, [5.0, 0.0], Interp::Linear);
        let pa = render_frame(&a, 0, 1.0).unwrap();
        assert_ne!(pa.data(), recto.data());
        assert!(px(&pa, 399, 100)[1] > 200, "el borde derecho queda libre al correrse a la izquierda");
        assert!(px(&pa, 50, 100)[1] < 10 && px(&pa, 50, 100)[0] > 150);
        // Dos nodos: con el interés por defecto es igual a un nodo sin giro; mirando a la derecha corre lo que se ve a la izquierda.
        let mut b = base.clone();
        b.layers[1].cam = crate::model::CameraKind::TwoNode;
        assert_eq!(render_frame(&b, 0, 1.0).unwrap().data(), recto.data(), "interés por defecto: igual que un nodo sin giro");
        b.layers[1].tracks.set(Prop::Interest, 0, [300.0, 0.0], Interp::Linear);
        let pb = render_frame(&b, 0, 1.0).unwrap();
        assert_ne!(pb.data(), recto.data());
        assert!(px(&pb, 399, 100)[1] > 200);
        // Una capa 2D sigue fija a la cámara.
        let mut c = a.clone();
        c.layers[0].is3d = false;
        assert_eq!(render_frame(&c, 0, 1.0).unwrap().data(), recto.data());
    }
}
