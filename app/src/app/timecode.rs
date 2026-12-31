//! Formato del tiempo en las líneas de tiempo: código de tiempo HH:MM:SS:FF (por defecto), fotogramas o segundos.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TimeMode {
    #[default]
    Timecode,
    Frames,
    Seconds,
}

impl TimeMode {
    fn next(self) -> Self {
        match self {
            TimeMode::Timecode => TimeMode::Frames,
            TimeMode::Frames => TimeMode::Seconds,
            TimeMode::Seconds => TimeMode::Timecode,
        }
    }
}

impl LeonApp {
    /// Código de tiempo `HH:MM:SS:FF` de un cuadro (el 0 es 00:00:00:00).
    pub(super) fn tc(&self, frame: u32) -> String {
        let fps = self.project.fps.max(1);
        let s = frame / fps;
        format!("{:02}:{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60, frame % fps)
    }

    /// Un cuadro como texto, según el formato elegido.
    pub(super) fn frame_text(&self, frame: u32) -> String {
        let fps = self.project.fps.max(1) as f32;
        match self.time_mode {
            TimeMode::Timecode => self.tc(frame),
            TimeMode::Frames => format!("Cuadro {}", frame + 1),
            TimeMode::Seconds => format!("{:.2} s", frame as f32 / fps),
        }
    }

    /// Etiqueta de una marca de la regla, en cuadros, según el formato elegido.
    pub(super) fn ruler_text(&self, frame: u32) -> String {
        let fps = self.project.fps.max(1) as f32;
        match self.time_mode {
            TimeMode::Timecode => self.tc(frame),
            TimeMode::Frames => format!("{}", frame + 1),
            TimeMode::Seconds => format!("{:.1} s", frame as f32 / fps),
        }
    }

    /// El texto del contador, según el formato elegido (sirve también para saber si cabe).
    pub(super) fn time_text(&self, frame: u32, total: u32) -> String {
        let fps = self.project.fps.max(1) as f32;
        match self.time_mode {
            TimeMode::Timecode => format!("{} / {}", self.tc(frame), self.tc(total)),
            TimeMode::Frames => format!("{:>5} / {:>5}", frame + 1, total),
            TimeMode::Seconds => format!("{:>7.2} / {:>7.2} s", frame as f32 / fps, total as f32 / fps),
        }
    }

    /// Contador «posición / duración»; un clic cambia el formato (código de tiempo, fotogramas, segundos).
    pub(super) fn time_counter(&mut self, ui: &mut egui::Ui, frame: u32, total: u32, size: f32) {
        let text = self.time_text(frame, total);
        let r = ui.add(egui::Label::new(RichText::new(text).monospace().size(size).color(TX).strong()).sense(Sense::click()));
        if r.on_hover_text("Clic: cambia el formato del tiempo (código de tiempo HH:MM:SS:FF, fotogramas o segundos)").clicked() {
            self.time_mode = self.time_mode.next();
        }
    }
}
