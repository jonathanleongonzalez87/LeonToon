//! Capa Time Code: calcula el tiempo que imprime y lo dibuja (caja con texto) para el visor y la exportación.
//! El texto usa las fuentes de la marca (Space Grotesk e Inter) y los dígitos van en celdas de ancho fijo.

use crate::model::{Layer, Project, Rgba, TcFormat, TcSource, TextParams, TimeCodeParams};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

const GROTESK: &[u8] = include_bytes!("../assets/fonts/SpaceGrotesk_700Bold.ttf");
const INTER: &[u8] = include_bytes!("../assets/fonts/Inter_600SemiBold.ttf");

/// Un tramo de texto con su color.
pub type Run = (String, Rgba);

fn split(frames: u32, fps: u32) -> (u32, u32, u32, u32) {
    let s = frames / fps;
    (s / 3600, s / 60 % 60, s % 60, frames % fps)
}

/// Un número de cuadros en el formato elegido. Devuelve el texto principal y los cuadros (que se pintan con el acento).
fn fmt_frames(par: &TimeCodeParams, frames: u32, fps: u32) -> (String, String) {
    let one = par.frames_from_one as u32;
    let (h, m, s, f) = split(frames, fps);
    let hh = h + par.hours_from_one as u32;
    match par.format {
        TcFormat::Full => (format!("{hh:02}:{m:02}:{s:02}:"), format!("{:02}", f + one)),
        TcFormat::MinSecFrames => (format!("{:02}:{s:02}:", frames / fps / 60), format!("{:02}", f + one)),
        TcFormat::SecFrames => (format!("{:02}:", frames / fps), format!("{:02}", f + one)),
        TcFormat::Frames => (String::new(), format!("{}", frames + one)),
        TcFormat::Seconds => (format!("{:.2} s", frames as f32 / fps as f32), String::new()),
    }
}

/// Los tramos de texto de la capa en el cuadro `frame` de su composición.
pub fn runs(p: &Project, l: &Layer, frame: u32) -> Vec<Run> {
    let par = l.tc.unwrap_or_default();
    let fps = p.fps.max(1);
    let (mut local, mut total) = (frame, p.length);
    let mut panel = None;
    // Cada plano ocupa, uno tras otro, los cuadros de su duración (como en el animatic).
    let mut start = 0u32;
    for (i, pn) in p.storyboard.iter().enumerate() {
        let len = crate::animatic::panel_frames(pn, fps);
        if frame < start + len || i + 1 == p.storyboard.len() {
            panel = Some((pn.label(i), start, len));
            break;
        }
        start += len;
    }
    if par.source == TcSource::PerPanel {
        if let Some((_, s, len)) = &panel {
            local = frame.saturating_sub(*s);
            total = *len;
        }
    }
    let shown = local + par.offset_frames;
    let ink = par.text;
    let accent = par.accent;
    let mut out: Vec<Run> = Vec::new();
    if par.show_panel {
        if let Some((label, _, _)) = &panel {
            out.push((format!("{label}  "), accent));
        }
    }
    let (main, fr) = fmt_frames(&par, shown, fps);
    out.push((main, ink));
    if !fr.is_empty() {
        out.push((fr, accent));
    }
    if par.show_total {
        let (m2, f2) = fmt_frames(&par, total, fps);
        out.push((format!("  /  {m2}{f2}"), [ink[0], ink[1], ink[2], 150]));
    }
    out
}

fn font(id: u8) -> FontRef<'static> {
    FontRef::try_from_slice(if id == 1 { INTER } else { GROTESK }).expect("fuente incluida")
}

fn rounded(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0);
    pb.quad_to(w, 0.0, w, r);
    pb.line_to(w, h - r);
    pb.quad_to(w, h, w - r, h);
    pb.line_to(r, h);
    pb.quad_to(0.0, h, 0.0, h - r);
    pb.line_to(0.0, r);
    pb.quad_to(0.0, 0.0, r, 0.0);
    pb.close();
    pb.finish()
}

/// Dibuja la caja (fondo y texto) en un mapa de píxeles del tamaño justo, a escala 1 (en píxeles de la escena).
pub fn render_box(par: &TimeCodeParams, runs: &[Run]) -> Option<Pixmap> {
    let f = font(par.font);
    let size = par.size.clamp(8.0, 400.0);
    let sc = f.as_scaled(PxScale::from(size));
    // Los dígitos ocupan todos lo mismo para que el texto no tiemble al correr el tiempo.
    let cell = ('0'..='9').map(|c| sc.h_advance(f.glyph_id(c))).fold(0.0f32, f32::max);
    let adv = |c: char| if c.is_ascii_digit() { cell } else { sc.h_advance(f.glyph_id(c)) };
    let text_w: f32 = runs.iter().flat_map(|(t, _)| t.chars()).map(adv).sum();
    let (pad_x, pad_y) = (size * 0.45, size * 0.28);
    let (w, h) = ((text_w + 2.0 * pad_x).ceil(), (sc.height() + 2.0 * pad_y).ceil());
    let mut pm = Pixmap::new(w as u32, h as u32)?;
    if par.bg[3] > 0 {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(par.bg[0], par.bg[1], par.bg[2], par.bg[3]));
        paint.anti_alias = true;
        if let Some(path) = rounded(w, h, size * 0.25) {
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    let mut x = pad_x;
    let base = pad_y + sc.ascent();
    let width = pm.width() as i32;
    let height = pm.height() as i32;
    let data = pm.data_mut();
    for (t, col) in runs {
        for c in t.chars() {
            let a = adv(c);
            let gid = f.glyph_id(c);
            let off = if c.is_ascii_digit() { (cell - sc.h_advance(gid)) / 2.0 } else { 0.0 };
            let g = gid.with_scale_and_position(PxScale::from(size), ab_glyph::point(x + off, base));
            if let Some(og) = f.outline_glyph(g) {
                let b = og.px_bounds();
                let (bx, by) = (b.min.x.floor() as i32, b.min.y.floor() as i32);
                og.draw(|gx, gy, cov| {
                    let (px, py) = (bx + gx as i32, by + gy as i32);
                    if px < 0 || py < 0 || px >= width || py >= height {
                        return;
                    }
                    let al = cov * col[3] as f32 / 255.0;
                    let i = ((py * width + px) * 4) as usize;
                    for k in 0..3 {
                        data[i + k] = (col[k] as f32 * al + data[i + k] as f32 * (1.0 - al)).round().min(255.0) as u8;
                    }
                    data[i + 3] = (255.0 * al + data[i + 3] as f32 * (1.0 - al)).round().min(255.0) as u8;
                });
            }
            x += a;
        }
    }
    Some(pm)
}

/// Esquina superior izquierda de la caja en la escena, según el anclaje (0 a 8, por filas) y el margen.
pub fn place(par: &TimeCodeParams, bw: f32, bh: f32, sw: f32, sh: f32) -> (f32, f32) {
    place_at(par.anchor, par.margin, bw, bh, sw, sh)
}

pub fn place_at(anchor: u8, margin: [f32; 2], bw: f32, bh: f32, sw: f32, sh: f32) -> (f32, f32) {
    let x = match anchor % 3 {
        0 => margin[0],
        1 => (sw - bw) / 2.0,
        _ => sw - bw - margin[0],
    };
    let y = match anchor / 3 {
        0 => margin[1],
        1 => (sh - bh) / 2.0,
        _ => sh - bh - margin[1],
    };
    (x, y)
}

/// Reparte el texto en líneas que caben en `max_w` (respeta los saltos de línea de la persona).
fn wrap(f: &FontRef<'static>, size: f32, text: &str, max_w: f32) -> Vec<String> {
    let sc = f.as_scaled(PxScale::from(size));
    let width = |s: &str| s.chars().map(|c| sc.h_advance(f.glyph_id(c))).sum::<f32>();
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && width(&cand) > max_w {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = cand;
            }
        }
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Dibuja un texto de varias líneas, centrado, en una caja que no pasa del 86 % del ancho de la escena.
pub fn render_text(par: &TextParams, scene_w: f32) -> Option<Pixmap> {
    let f = font(par.font);
    let size = par.size.clamp(8.0, 400.0);
    let sc = f.as_scaled(PxScale::from(size));
    let (pad_x, pad_y) = (size * 0.45, size * 0.28);
    let lines = wrap(&f, size, &par.text, (scene_w * 0.86 - 2.0 * pad_x).max(size));
    let adv = |c: char| sc.h_advance(f.glyph_id(c));
    let widths: Vec<f32> = lines.iter().map(|l| l.chars().map(adv).sum()).collect();
    let text_w = widths.iter().cloned().fold(1.0f32, f32::max);
    let line_h = sc.height() + sc.line_gap();
    let (w, h) = ((text_w + 2.0 * pad_x).ceil(), (line_h * lines.len() as f32 - sc.line_gap() + 2.0 * pad_y).ceil());
    let mut pm = Pixmap::new(w as u32, h as u32)?;
    if par.bg[3] > 0 {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(par.bg[0], par.bg[1], par.bg[2], par.bg[3]));
        paint.anti_alias = true;
        if let Some(path) = rounded(w, h, size * 0.25) {
            pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    let (width, height) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for (n, line) in lines.iter().enumerate() {
        let mut x = pad_x + (text_w - widths[n]) / 2.0;
        let base = pad_y + sc.ascent() + n as f32 * line_h;
        for c in line.chars() {
            let gid = f.glyph_id(c);
            let g = gid.with_scale_and_position(PxScale::from(size), ab_glyph::point(x, base));
            put_glyph(data, width, height, &f, g, par.color);
            x += sc.h_advance(gid);
        }
    }
    Some(pm)
}

/// Mezcla un glifo (cobertura × color) sobre un mapa de píxeles premultiplicado.
fn put_glyph(data: &mut [u8], width: i32, height: i32, f: &FontRef<'static>, g: ab_glyph::Glyph, col: Rgba) {
    if let Some(og) = f.outline_glyph(g) {
        let b = og.px_bounds();
        let (bx, by) = (b.min.x.floor() as i32, b.min.y.floor() as i32);
        og.draw(|gx, gy, cov| {
            let (px, py) = (bx + gx as i32, by + gy as i32);
            if px < 0 || py < 0 || px >= width || py >= height {
                return;
            }
            let al = cov * col[3] as f32 / 255.0;
            let i = ((py * width + px) * 4) as usize;
            for k in 0..3 {
                data[i + k] = (col[k] as f32 * al + data[i + k] as f32 * (1.0 - al)).round().min(255.0) as u8;
            }
            data[i + 3] = (255.0 * al + data[i + 3] as f32 * (1.0 - al)).round().min(255.0) as u8;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_count_hours_minutes_seconds_and_frames() {
        let mut par = TimeCodeParams::default();
        assert_eq!(fmt_frames(&par, 24 * 3600 + 24 * 61 + 5, 24), ("01:01:01:".to_string(), "05".to_string()));
        par.hours_from_one = true;
        par.frames_from_one = true;
        assert_eq!(fmt_frames(&par, 0, 24), ("01:00:00:".to_string(), "01".to_string()));
        par.format = TcFormat::Seconds;
        assert_eq!(fmt_frames(&par, 36, 24).0, "1.50 s");
    }

    #[test]
    fn the_box_has_the_same_width_for_any_time() {
        let par = TimeCodeParams::default();
        let a = render_box(&par, &[("00:00:00:".into(), [255; 4]), ("00".into(), [255; 4])]).unwrap();
        let b = render_box(&par, &[("11:11:11:".into(), [255; 4]), ("11".into(), [255; 4])]).unwrap();
        assert_eq!((a.width(), a.height()), (b.width(), b.height()));
        assert!(a.data().iter().any(|v| *v != 0));
    }

    #[test]
    fn a_text_layer_is_drawn_wrapped_and_at_its_anchor() {
        let mut par = TextParams { text: "Una frase bastante larga para comprobar que el texto se reparte en varias líneas dentro de la caja".into(), ..Default::default() };
        let one = render_text(&TextParams { text: "Hola".into(), ..par.clone() }, 1280.0).unwrap();
        let many = render_text(&par, 1280.0).unwrap();
        assert!(many.height() > one.height() && many.width() as f32 <= 1280.0 * 0.86 + 1.0);
        let mut p = Project::demo();
        p.layers.clear();
        par.text = "Hola".into();
        let mut l = Layer::new("Sub");
        l.kind = crate::model::LayerKind::Text;
        l.text = Some(par);
        p.layers.push(l);
        let pm = crate::render::render_frame(&p, 0, 1.0).unwrap();
        let (x, y) = (pm.width() / 2, pm.height() - 56 - 20);
        // El papel es claro: la caja oscura del subtítulo oscurece el centro de abajo y no la parte de arriba.
        assert!(pm.pixel(x, y).unwrap().red() < pm.pixel(x, 10).unwrap().red());
    }
}
