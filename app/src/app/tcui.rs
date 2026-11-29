//! Panel N, pestaña Ítem, de la capa Time Code.

use super::*;
use super::shell::{muted, panel_header, pill};
use crate::model::{TcFormat, TcSource, TimeCodeParams};

impl LeonApp {
    pub(super) fn timecode_panel(&mut self, ui: &mut egui::Ui) {
        let cl = self.cl;
        let fps = self.project.fps.max(1);
        let old = self.project.layers[cl].tc.unwrap_or_default();
        let mut p = old;
        panel_header(ui, "Time Code");
        let combo = |ui: &mut egui::Ui, id: &str, label: &str| {
            ui.label(RichText::new(label).color(MU));
            egui::ComboBox::from_id_salt(id.to_string())
        };
        ui.horizontal(|ui| {
            let c = combo(ui, "tc_fmt", "Formato");
            c.selected_text(match p.format {
                TcFormat::Full => "HH:MM:SS:FF",
                TcFormat::MinSecFrames => "MM:SS:FF",
                TcFormat::SecFrames => "SS:FF",
                TcFormat::Frames => "Cuadros",
                TcFormat::Seconds => "Segundos",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut p.format, TcFormat::Full, "HH:MM:SS:FF");
                ui.selectable_value(&mut p.format, TcFormat::MinSecFrames, "MM:SS:FF");
                ui.selectable_value(&mut p.format, TcFormat::SecFrames, "SS:FF");
                ui.selectable_value(&mut p.format, TcFormat::Frames, "Cuadros");
                ui.selectable_value(&mut p.format, TcFormat::Seconds, "Segundos");
            });
        });
        ui.horizontal(|ui| {
            let c = combo(ui, "tc_src", "Tiempo");
            c.selected_text(if p.source == TcSource::Global { "Todo el animatic" } else { "Dentro de cada plano" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut p.source, TcSource::Global, "Todo el animatic");
                ui.selectable_value(&mut p.source, TcSource::PerPanel, "Dentro de cada plano");
            });
        });
        ui.checkbox(&mut p.hours_from_one, "Horas desde 1 (en vez de 0)");
        ui.checkbox(&mut p.frames_from_one, "Cuadros desde 1 (en vez de 0)");
        ui.horizontal(|ui| {
            ui.label(RichText::new("Inicio").color(MU));
            ui.add(egui::DragValue::new(&mut p.offset_frames).range(0..=fps * 3600 * 24).suffix(" cuadros"));
            if pill(ui, "01:00:00:00", false).on_hover_text("Inicio de emisión: una hora").clicked() {
                p.offset_frames = fps * 3600;
            }
            if pill(ui, "0", false).clicked() {
                p.offset_frames = 0;
            }
        });
        ui.checkbox(&mut p.show_total, "Mostrar la duración total");
        ui.checkbox(&mut p.show_panel, "Mostrar el número de plano");
        panel_header(ui, "Tipografía y posición");
        ui.horizontal(|ui| {
            let c = combo(ui, "tc_font", "Fuente");
            c.selected_text(if p.font == 0 { "Space Grotesk" } else { "Inter" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut p.font, 0, "Space Grotesk");
                ui.selectable_value(&mut p.font, 1, "Inter");
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tamaño").color(MU));
            ui.add(egui::Slider::new(&mut p.size, 12.0..=160.0).max_decimals(0).suffix(" px"));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Anclaje").color(MU));
            egui::Grid::new("tc_anchor").spacing([2.0, 2.0]).show(ui, |ui| {
                for i in 0..9u8 {
                    if ui.selectable_label(p.anchor == i, if p.anchor == i { "●" } else { "·" }).clicked() {
                        p.anchor = i;
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Margen").color(MU));
            ui.add(egui::DragValue::new(&mut p.margin[0]).range(0.0..=1000.0).prefix("x ").max_decimals(0));
            ui.add(egui::DragValue::new(&mut p.margin[1]).range(0.0..=1000.0).prefix("y ").max_decimals(0));
        });
        panel_header(ui, "Colores");
        let rgb = |ui: &mut egui::Ui, label: &str, c: &mut crate::model::Rgba| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).color(MU));
                let mut v = [c[0], c[1], c[2]];
                if egui::color_picker::color_edit_button_srgb(ui, &mut v).changed() {
                    *c = [v[0], v[1], v[2], c[3]];
                }
            });
        };
        rgb(ui, "Texto", &mut p.text);
        rgb(ui, "Cuadros y plano", &mut p.accent);
        rgb(ui, "Fondo", &mut p.bg);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Opacidad del fondo").color(MU));
            let mut o = p.bg[3] as f32 / 2.55;
            if ui.add(egui::Slider::new(&mut o, 0.0..=100.0).max_decimals(0).suffix(" %")).changed() {
                p.bg[3] = (o * 2.55).round().clamp(0.0, 255.0) as u8;
            }
        });
        if pill(ui, "Colores y tipografía de la marca", false).clicked() {
            let d = TimeCodeParams::default();
            p.font = d.font;
            p.text = d.text;
            p.bg = d.bg;
            p.accent = d.accent;
        }
        if p != old {
            self.checkpoint();
            self.project.layers[cl].tc = Some(p);
        }
    }
}

impl LeonApp {
    /// Panel N de una capa de Texto (los subtítulos del animatic son capas de Texto generadas desde el «Diálogo»).
    pub(super) fn text_panel(&mut self, ui: &mut egui::Ui) {
        let cl = self.cl;
        let Some(old) = self.project.layers[cl].text.clone() else { return };
        let mut p = old.clone();
        let mut regenerate = false;
        panel_header(ui, if p.panel.is_some() { "Subtítulo" } else { "Texto" });
        ui.add(egui::TextEdit::multiline(&mut p.text).desired_rows(3).desired_width(f32::INFINITY));
        if p.panel.is_some() {
            if p.edited {
                muted(ui, "Editado a mano: «Crear animatic» lo conserva y solo lo sigue en el tiempo.");
                if pill(ui, "Volver a generar desde el Diálogo", false).clicked() {
                    p.edited = false;
                    regenerate = true;
                }
            } else {
                muted(ui, "Generado desde el «Diálogo» del plano. Si lo editas aquí, ya no se vuelve a generar.");
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Fuente").color(MU));
            egui::ComboBox::from_id_salt("tx_font").selected_text(if p.font == 0 { "Space Grotesk" } else { "Inter" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut p.font, 0, "Space Grotesk");
                ui.selectable_value(&mut p.font, 1, "Inter");
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tamaño").color(MU));
            ui.add(egui::Slider::new(&mut p.size, 12.0..=160.0).max_decimals(0).suffix(" px"));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Anclaje").color(MU));
            egui::Grid::new("tx_anchor").spacing([2.0, 2.0]).show(ui, |ui| {
                for i in 0..9u8 {
                    if ui.selectable_label(p.anchor == i, if p.anchor == i { "●" } else { "·" }).clicked() {
                        p.anchor = i;
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Margen").color(MU));
            ui.add(egui::DragValue::new(&mut p.margin[0]).range(0.0..=1000.0).prefix("x ").max_decimals(0));
            ui.add(egui::DragValue::new(&mut p.margin[1]).range(0.0..=1000.0).prefix("y ").max_decimals(0));
        });
        for (label, c) in [("Texto", &mut p.color), ("Fondo", &mut p.bg)] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).color(MU));
                let mut v = [c[0], c[1], c[2]];
                if egui::color_picker::color_edit_button_srgb(ui, &mut v).changed() {
                    *c = [v[0], v[1], v[2], c[3]];
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Opacidad del fondo").color(MU));
            let mut o = p.bg[3] as f32 / 2.55;
            if ui.add(egui::Slider::new(&mut o, 0.0..=100.0).max_decimals(0).suffix(" %")).changed() {
                p.bg[3] = (o * 2.55).round().clamp(0.0, 255.0) as u8;
            }
        });
        if p != old {
            if p.panel.is_some() && !regenerate {
                p.edited = true;
            }
            self.checkpoint();
            self.project.layers[cl].text = Some(p);
            if regenerate {
                self.project.refresh_animatic();
            }
        }
    }
}
