//! La tira de dibujos: una miniatura por dibujo de la capa activa, para ir a él, elegirlos, moverlos, copiarlos y pegarlos.

use super::*;
use crate::model::Drawing;
use std::sync::{Arc, Weak};

const CARD_PAD: f32 = 4.0;
const LABEL_H: f32 = 16.0;

/// Miniaturas ya dibujadas. Se guarda una referencia débil: al editar un dibujo, `Arc::make_mut` lo muda de sitio (sin
/// copiarlo) y la miniatura vieja deja de valer sola.
pub(super) type ThumbCache = std::collections::HashMap<usize, (Weak<Drawing>, egui::TextureHandle)>;

impl LeonApp {
    fn drawing_thumb(&mut self, ctx: &egui::Context, d: &Arc<Drawing>, w: u32, h: u32) -> Option<egui::TextureId> {
        let key = Arc::as_ptr(d) as usize;
        if let Some((weak, tex)) = self.strip_tex.get(&key) {
            if weak.strong_count() > 0 && std::ptr::eq(weak.as_ptr(), Arc::as_ptr(d)) && tex.size() == [w as usize, h as usize] {
                return Some(tex.id());
            }
        }
        let mut pm = tiny_skia::Pixmap::new(w, h)?;
        pm.fill(tiny_skia::Color::WHITE);
        let scale = w as f32 / self.project.width.max(1) as f32;
        crate::render::draw_drawing(&mut pm, d, tiny_skia::Transform::from_scale(scale, scale));
        let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data());
        let tex = ctx.load_texture("tira-dibujo", img, egui::TextureOptions::LINEAR);
        let id = tex.id();
        self.strip_tex.insert(key, (Arc::downgrade(d), tex));
        Some(id)
    }

    /// Cabecera de la tira: de qué fotograma a cuál se reproduce.
    fn strip_range_bar(&mut self, ui: &mut egui::Ui) {
        let hr = self.slot_head(ui);
        let mut h = ui.new_child(egui::UiBuilder::new().max_rect(hr).layout(egui::Layout::left_to_right(egui::Align::Center)));
        h.spacing_mut().item_spacing.x = 5.0;
        let n = self.project.length.max(1);
        let (mut a, mut b) = self.project.range.map_or((1, n), |r| (r.0 + 1, r.1 + 1));
        h.label(RichText::new("Reproducir de").size(11.5).color(MU));
        let ra = h.add(egui::DragValue::new(&mut a).range(1..=n));
        h.label(RichText::new("a").size(11.5).color(MU));
        let rb = h.add(egui::DragValue::new(&mut b).range(1..=n));
        if ra.changed() {
            self.set_play_range(a - 1, b.max(a) - 1);
        } else if rb.changed() {
            self.set_play_range(a.min(b) - 1, b - 1);
        }
        h.checkbox(&mut self.loop_play, "Bucle");
        let picked = !self.frame_sel().is_empty();
        if h.add_enabled(picked, egui::Button::new("Lo elegido")).on_hover_text("Reproducir en bucle solo los dibujos elegidos").on_disabled_hover_text("Elige dibujos en la tira o en la hoja").clicked() {
            self.range_from_selection();
        }
        if h.add_enabled(self.project.range.is_some(), egui::Button::new("Toda la escena")).clicked() {
            self.set_play_range(0, n - 1);
        }
    }

    pub(super) fn drawing_strip(&mut self, ui: &mut egui::Ui) {
        self.strip_range_bar(ui);
        // Las miniaturas de dibujos que ya no existen se sueltan.
        self.strip_tex.retain(|_, (w, _)| w.strong_count() > 0);
        let blocks = self.layer().drawing_blocks(self.project.length);
        if blocks.is_empty() {
            ui.centered_and_justified(|ui| ui.label(RichText::new("Esta capa no tiene dibujos. Dibuja en el visor para crear el primero.").color(MU)));
            return;
        }
        let area = ui.available_rect_before_wrap();
        let aspect = self.project.width.max(1) as f32 / self.project.height.max(1) as f32;
        let th = (area.height() - LABEL_H - CARD_PAD * 3.0 - 8.0).clamp(30.0, 110.0);
        let tw = (th * aspect).clamp(30.0, 220.0);
        let th = tw / aspect;
        let size = Vec2::new(tw + CARD_PAD * 2.0, th + LABEL_H + CARD_PAD * 2.0);
        let shown = self.layer().key_at_or_before(self.frame);
        let follow_id = ui.id().with("strip_follow");
        let follow = ui.data(|d| d.get_temp::<(usize, Option<u32>)>(follow_id)) != Some((self.cl, shown));
        ui.data_mut(|d| d.insert_temp(follow_id, (self.cl, shown)));
        let drag_id = ui.id().with("strip_drag");
        // El arrastre en curso: si mueve lo elegido (o si va eligiendo) y desde qué dibujo empezó.
        let mut drag = ui.data(|d| d.get_temp::<(bool, u32)>(drag_id));
        // Esc cancela lo que se está moviendo.
        if drag.is_some_and(|d| d.0) && ui.input(|i| i.key_down(egui::Key::Escape)) {
            ui.data_mut(|d| d.remove::<(bool, u32)>(drag_id));
            drag = None;
            self.say("Movimiento cancelado");
        }
        let dragging = drag.is_some();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let released = ui.input(|i| i.pointer.primary_released());
        let mut drop_at: Option<usize> = None;
        let mut act: Option<(u8, u32)> = None;
        egui::ScrollArea::horizontal().id_salt("strip").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let clip = ui.clip_rect();
                // Arrastrando cerca de un borde, la tira se desplaza para alcanzar lo que no se ve.
                if let Some(p) = pointer.filter(|p| dragging && clip.y_range().contains(p.y)) {
                    let step = if p.x > clip.max.x - 40.0 { -14.0 } else if p.x < clip.min.x + 40.0 { 14.0 } else { 0.0 };
                    if step != 0.0 {
                        ui.scroll_with_delta(Vec2::new(step, 0.0));
                        ui.ctx().request_repaint();
                    }
                }
                for (i, (start, dur, d)) in blocks.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                    if follow && shown == Some(*start) {
                        ui.scroll_to_rect(rect, None);
                    }
                    if resp.drag_started() {
                        let moving = self.frame_sel().contains(start);
                        if !moving {
                            self.playing = false;
                            self.frame = *start;
                            self.sel = None;
                            self.set_frame_sel([*start].into());
                        }
                        ui.data_mut(|d| d.insert_temp(drag_id, (moving, *start)));
                    }
                    if resp.clicked() {
                        act = Some((0, *start));
                    }
                    resp.context_menu(|ui| {
                        if !self.frame_sel().contains(start) {
                            self.set_frame_sel([*start].into());
                            self.frame = *start;
                        }
                        for (label, a) in [("Copiar   Ctrl+C", 1u8), ("Cortar   Ctrl+X", 2), ("Pegar delante   Ctrl+V", 3)] {
                            if ui.button(label).clicked() {
                                ui.close_menu();
                                act = Some((a, *start));
                            }
                        }
                    });
                    if let Some(p) = pointer.filter(|p| dragging && rect.expand(2.0).contains(*p) && clip.contains(*p)) {
                        if let Some((false, anchor)) = drag {
                            let (a, b) = (anchor.min(*start), anchor.max(*start));
                            self.set_frame_sel(blocks.iter().map(|x| x.0).filter(|k| (a..=b).contains(k)).collect());
                        } else {
                            let after = p.x > rect.center().x;
                            drop_at = Some(if after { i + 1 } else { i });
                            let x = if after { rect.max.x + 2.0 } else { rect.min.x - 2.0 };
                            ui.painter().vline(x, rect.y_range(), stk(3.0, ACCENT));
                        }
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let picked = self.frame_sel().contains(start);
                    let p = ui.painter();
                    p.rect_filled(rect, 4.0, if picked { SEL_BG } else { BG3 });
                    let img = Rect::from_min_size(rect.min + Vec2::splat(CARD_PAD), Vec2::new(tw, th));
                    if let Some(id) = self.drawing_thumb(ui.ctx(), d, tw.round() as u32, th.round() as u32) {
                        ui.painter().image(id, img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    let p = ui.painter();
                    if shown == Some(*start) {
                        p.rect_stroke(rect, 4.0, stk(2.0, ACCENT), EStrokeKind::Inside);
                    }
                    // El último dura hasta que acaba la escena: se dice hasta qué fotograma, para no leerlo como su ritmo.
                    let text = if i + 1 == blocks.len() && *dur > 1 { format!("f {} · hasta f {}", start + 1, start + dur) } else { format!("f {} · ×{}", start + 1, dur) };
                    p.text(Pos2::new(rect.center().x, img.max.y + LABEL_H * 0.5 + 1.0), Align2::CENTER_CENTER, text, FontId::proportional(11.0), if picked { Color32::WHITE } else { TX });
                    resp.on_hover_text("Clic: ir · Mayús: rango · Ctrl: sueltos · arrastrar: elegir, o mover lo elegido");
                }
            });
        });
        if dragging && released {
            ui.data_mut(|d| d.remove::<(bool, u32)>(drag_id));
            if let Some(to) = drop_at {
                self.move_frames(to);
            }
        }
        let Some((a, start)) = act else { return };
        match a {
            0 => {
                let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
                let mut sel = self.frame_sel();
                if ctrl {
                    if !sel.remove(&start) {
                        sel.insert(start);
                    }
                } else if shift && !sel.is_empty() {
                    let anchor = *sel.first().unwrap_or(&start);
                    sel = blocks.iter().map(|b| b.0).filter(|k| *k >= anchor.min(start) && *k <= anchor.max(start)).collect();
                } else {
                    sel = [start].into();
                }
                self.playing = false;
                self.frame = start;
                self.sel = None;
                self.set_frame_sel(sel);
            }
            1 => self.copy_any(),
            2 => self.cut_any(),
            _ => {
                self.frame = start;
                self.paste_any();
            }
        }
    }
}
