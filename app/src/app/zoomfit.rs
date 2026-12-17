//! Zoom horizontal mínimo de las líneas de tiempo: el que deja ver TODO el contenido en el ancho visible.

use eframe::egui;

/// Holgura (px) para que, con todo a la vista, no aparezca una barra de desplazamiento por un píxel de más.
const SLACK: f32 = 2.0;

/// El zoom más pequeño permitido (px por unidad de contenido: segundo, cuadro, celda…): el que hace que `contenido` unidades
/// ocupen justo `visible` px. Nunca es mayor que `viejo_min` (si el contenido es corto, sigue valiendo el límite de antes) ni menor
/// que `piso` (para no llegar a cero). Con contenido vacío o ancho desconocido (0), devuelve `viejo_min`.
pub(super) fn fit_zoom(content: f32, visible: f32, old_min: f32, floor: f32) -> f32 {
    if !(content > 0.0) || !(visible > 0.0) {
        return old_min;
    }
    ((visible - SLACK).max(0.0) / content).min(old_min).max(floor)
}

/// Qué parte del pulgar de la barra se está arrastrando.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Grip {
    /// El centro: desplaza.
    Move,
    /// El asa del inicio: cambia el inicio y el zoom; el final visible queda fijo.
    Start,
    /// El asa del final: cambia el zoom; el inicio visible queda fijo.
    End,
}

/// Mueve el pulgar: `start`/`visible`/`total` en las mismas unidades que `delta`; `min_visible` es lo mínimo que puede quedar a la vista
/// (el zoom máximo). Devuelve `(inicio, visible)` con inicio >= 0, inicio + visible <= total y el borde opuesto al asa quieto.
pub(super) fn thumb_drag(grip: Grip, start: f32, visible: f32, total: f32, delta: f32, min_visible: f32) -> (f32, f32) {
    let total = total.max(0.0);
    let visible = visible.clamp(0.0, total);
    let start = start.clamp(0.0, total - visible);
    let end = start + visible;
    let min_v = min_visible.clamp(0.0, total);
    match grip {
        Grip::Move => ((start + delta).clamp(0.0, total - visible), visible),
        Grip::Start => {
            let s = (start + delta).clamp(0.0, (end - min_v).max(0.0));
            (s, end - s)
        }
        Grip::End => {
            let e = (end + delta).clamp((start + min_v).min(total), total);
            (start, e - start)
        }
    }
}

/// Arrastre del pulgar traducido a zoom: `off`/`view`/`content` en px del contenido (como el ScrollArea), `delta` en esos mismos px.
/// Devuelve `(zoom nuevo, desplazamiento nuevo)` con el zoom entre `zmin` y `zmax` y el borde opuesto al asa en el mismo punto del contenido.
pub(super) fn zoom_drag(grip: Grip, off: f32, view: f32, content: f32, delta: f32, zoom: f32, zmin: f32, zmax: f32) -> (f32, f32) {
    if !(zoom > 0.0) || !(view > 0.0) {
        return (zoom, off.max(0.0));
    }
    let total = content.max(view);
    let (o, v) = thumb_drag(grip, off, view, total, delta, view * zoom / zmax.max(1e-6));
    if grip == Grip::Move || v <= 0.0 {
        return (zoom, o);
    }
    let nz = (zoom * view / v).clamp(zmin.min(zmax), zmax);
    let k = nz / zoom;
    let new_off = if grip == Grip::Start { (off.clamp(0.0, total - view) + view) * k - view } else { off.clamp(0.0, total - view) * k };
    (nz, new_off.max(0.0))
}

/// Grosor de las barras y ancho de las asas (px).
pub(super) const BAR: f32 = 11.0;
const HANDLE: f32 = 8.0;

/// El área de contenido sin las dos barras (derecha y abajo).
pub(super) fn inner(avail: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(avail.min, egui::Pos2::new((avail.max.x - BAR).max(avail.min.x), (avail.max.y - BAR).max(avail.min.y)))
}

/// Desplazamiento pedido por las barras para el próximo cuadro: (x, y).
pub(super) fn pending(ctx: &egui::Context, key: egui::Id) -> (Option<f32>, Option<f32>) {
    ctx.data_mut(|d| (d.remove_temp::<f32>(key.with("bx")), d.remove_temp::<f32>(key.with("by"))))
}

/// Barras de desplazamiento propias de una línea de tiempo (la horizontal con asas de zoom si `hzoom = (zoom, mín, máx)`; la vertical
/// solo desplaza). Se dibujan en los bordes derecho e inferior de `avail`. Devuelve el zoom nuevo si cambió. Doble clic en el pulgar
/// horizontal = todo a la vista.
pub(super) fn bars(ui: &mut egui::Ui, avail: egui::Rect, key: egui::Id, off: egui::Vec2, view: egui::Vec2, content: egui::Vec2, hzoom: Option<(f32, f32, f32)>) -> Option<f32> {
    let mut new_zoom = None;
    for vertical in [false, true] {
        let (o, v, c) = if vertical { (off.y, view.y, content.y) } else { (off.x, view.x, content.x) };
        let track = if vertical {
            egui::Rect::from_min_max(egui::Pos2::new(avail.max.x - BAR, avail.min.y), egui::Pos2::new(avail.max.x, avail.max.y - BAR))
        } else {
            egui::Rect::from_min_max(egui::Pos2::new(avail.min.x, avail.max.y - BAR), egui::Pos2::new(avail.max.x - BAR, avail.max.y))
        };
        let len = if vertical { track.height() } else { track.width() };
        if len < 24.0 || v <= 0.0 {
            continue;
        }
        let id = key.with(("zbar", vertical));
        let total = c.max(v);
        let o = o.clamp(0.0, total - v);
        let min_th = 16.0f32.min(len);
        let th_len = (v / total * len).max(min_th).min(len);
        let th_pos = if total > v { o / (total - v) * (len - th_len) } else { 0.0 };
        let thumb = if vertical {
            egui::Rect::from_min_size(egui::Pos2::new(track.min.x, track.min.y + th_pos), egui::Vec2::new(BAR, th_len))
        } else {
            egui::Rect::from_min_size(egui::Pos2::new(track.min.x + th_pos, track.min.y), egui::Vec2::new(th_len, BAR))
        };
        let tr = ui.interact(track, id.with("track"), egui::Sense::click());
        let resp = ui.interact(thumb, id, egui::Sense::click_and_drag());
        let zoomable = !vertical && hzoom.is_some();
        let h = HANDLE.min(th_len / 3.0);
        let grip_at = |p: egui::Pos2| {
            if !zoomable {
                Grip::Move
            } else if p.x < thumb.min.x + h {
                Grip::Start
            } else if p.x > thumb.max.x - h {
                Grip::End
            } else {
                Grip::Move
            }
        };
        let hover = resp.hover_pos().map(grip_at);
        if resp.hovered() || resp.dragged() {
            let g = ui.ctx().data(|d| d.get_temp::<Grip>(id)).filter(|_| resp.dragged()).or(hover);
            ui.ctx().set_cursor_icon(match (g, vertical) {
                (Some(Grip::Move), _) | (None, _) => egui::CursorIcon::Default,
                _ => egui::CursorIcon::ResizeHorizontal,
            });
        }
        let painter = ui.painter();
        painter.rect_filled(track, 0.0, egui::Color32::from_gray(0x1c));
        let lit = resp.hovered() || resp.dragged();
        let thumb_fill = if lit { egui::Color32::from_gray(0x6a) } else { egui::Color32::from_gray(0x50) };
        painter.rect_filled(thumb.shrink(1.0), 3.0, thumb_fill);
        if zoomable {
            for hr in [egui::Rect::from_min_size(thumb.min, egui::Vec2::new(h, BAR)), egui::Rect::from_min_max(egui::Pos2::new(thumb.max.x - h, thumb.min.y), thumb.max)] {
                painter.rect_filled(hr.shrink2(egui::Vec2::new(1.5, 2.5)), 2.0, egui::Color32::from_gray(if lit { 0xa0 } else { 0x80 }));
            }
        }
        let to_content = if len > th_len { (total - v) / (len - th_len) } else { 0.0 };
        let set = |ui: &egui::Ui, o: f32| {
            ui.ctx().data_mut(|d| d.insert_temp(key.with(if vertical { "by" } else { "bx" }), o.max(0.0)));
            ui.ctx().request_repaint();
        };
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                ui.ctx().data_mut(|d| d.insert_temp(id, grip_at(p)));
            }
        }
        if resp.double_clicked() && zoomable {
            let (_, zmin, _) = hzoom.unwrap();
            new_zoom = Some(zmin);
            set(ui, 0.0);
        } else if resp.dragged() {
            let dx = if vertical { resp.drag_delta().y } else { resp.drag_delta().x };
            let grip = ui.ctx().data(|d| d.get_temp::<Grip>(id)).unwrap_or(Grip::Move);
            if let (true, Some((z, zmin, zmax))) = (zoomable, hzoom) {
                // En px de contenido: el pulgar mide `th_len` para `v` px, así que 1 px de barra = v / th_len px de contenido.
                let (nz, no) = if grip == Grip::Move { (z, o + dx * to_content) } else { zoom_drag(grip, o, v, total, dx * v / th_len, z, zmin, zmax) };
                if (nz - z).abs() > 1e-6 {
                    new_zoom = Some(nz);
                }
                set(ui, no);
            } else {
                set(ui, o + dx * to_content);
            }
        } else if tr.clicked() {
            if let Some(p) = tr.interact_pointer_pos() {
                let pos = (if vertical { p.y - track.min.y } else { p.x - track.min.x }) - th_len / 2.0;
                set(ui, pos * to_content);
            }
        }
    }
    new_zoom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_content_fits() {
        // 143 s en 1000 px: 998 / 143 px por segundo, bajo el viejo mínimo de 20.
        let z = fit_zoom(143.0, 1000.0, 20.0, 1.0);
        assert!((z - 998.0 / 143.0).abs() < 1e-4);
        assert!(143.0 * z <= 1000.0);
    }

    #[test]
    fn short_content_keeps_old_min() {
        assert_eq!(fit_zoom(10.0, 1000.0, 20.0, 1.0), 20.0);
    }

    #[test]
    fn unknown_width_or_empty_content_keeps_old_min() {
        assert_eq!(fit_zoom(143.0, 0.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(143.0, -5.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(0.0, 800.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(f32::NAN, 800.0, 20.0, 1.0), 20.0);
    }

    #[test]
    fn absolute_floor() {
        assert_eq!(fit_zoom(1_000_000.0, 500.0, 2.0, 0.05), 0.05);
        assert_eq!(fit_zoom(100.0, 1.0, 2.0, 0.05), 0.05);
    }

    #[test]
    fn floor_wins_over_tiny_old_min() {
        assert_eq!(fit_zoom(1_000.0, 100.0, 0.02, 0.05), 0.05);
    }

    #[test]
    fn exact_fit_is_not_larger_than_visible() {
        for (c, v) in [(72.0, 1280.0), (5000.0, 900.0), (333.3, 777.7)] {
            let z = fit_zoom(c, v, 1000.0, 0.01);
            assert!(c * z <= v);
        }
    }

    fn ok(o: f32, v: f32, t: f32) {
        assert!(o >= -1e-4 && o + v <= t + 1e-3, "{o} {v} {t}");
    }

    #[test]
    fn thumb_start_keeps_end_fixed() {
        for d in [-500.0, -30.0, 0.0, 40.0, 300.0, 5000.0] {
            let (o, v) = thumb_drag(Grip::Start, 100.0, 200.0, 1000.0, d, 20.0);
            ok(o, v, 1000.0);
            assert!((o + v - 300.0).abs() < 1e-3 && v >= 20.0 - 1e-3);
        }
    }

    #[test]
    fn thumb_end_keeps_start_fixed() {
        for d in [-500.0, -30.0, 0.0, 40.0, 300.0, 5000.0] {
            let (o, v) = thumb_drag(Grip::End, 100.0, 200.0, 1000.0, d, 20.0);
            ok(o, v, 1000.0);
            assert_eq!(o, 100.0);
            assert!(v >= 20.0 - 1e-3);
        }
    }

    #[test]
    fn thumb_move_clamps() {
        assert_eq!(thumb_drag(Grip::Move, 100.0, 200.0, 1000.0, -999.0, 20.0), (0.0, 200.0));
        assert_eq!(thumb_drag(Grip::Move, 100.0, 200.0, 1000.0, 9999.0, 20.0), (800.0, 200.0));
    }

    #[test]
    fn zoom_drag_end_right_zooms_out_and_keeps_left() {
        // Vista 500 de 2000 px de contenido a zoom 10: estirar el asa derecha 500 px deja 1000 a la vista, zoom 5.
        let (z, o) = zoom_drag(Grip::End, 300.0, 500.0, 2000.0, 500.0, 10.0, 1.0, 100.0);
        assert!((z - 5.0).abs() < 1e-3);
        assert!((o - 150.0).abs() < 1e-3);
    }

    #[test]
    fn zoom_drag_respects_limits() {
        let (z, _) = zoom_drag(Grip::End, 0.0, 500.0, 2000.0, 99_999.0, 10.0, 8.0, 100.0);
        assert!((z - 8.0).abs() < 1e-3);
        let (z, _) = zoom_drag(Grip::End, 0.0, 500.0, 2000.0, -99_999.0, 10.0, 1.0, 40.0);
        assert!((z - 40.0).abs() < 1e-3);
    }

    #[test]
    fn zoom_drag_start_keeps_right_edge() {
        let (z, o) = zoom_drag(Grip::Start, 400.0, 500.0, 2000.0, 100.0, 10.0, 1.0, 100.0);
        // Visible 400 (de 500): zoom x1.25; el borde derecho (900 px de contenido) sigue en el mismo punto relativo.
        assert!((z - 12.5).abs() < 1e-3);
        assert!(((o + 500.0) / 1.25 - 900.0).abs() < 1e-3);
    }
}
