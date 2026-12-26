//! Capas de video en la interfaz: importar (con su avance), volver a sacar la caché que falte al abrir y ver el video en el
//! visor. Todo lo lento (leer el video, extraerlo, decodificar cuadros) va en otros hilos: la ventana nunca espera.

use super::shell::{muted, pill};
use super::*;
use crate::media::{self, Extracted, Info, Options};
use crate::model::VideoRef;
use crate::render::Progress;
use crate::stopmotion::{Key, Loader, SourceFrame};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

/// Cuadros que se mantienen como textura (a 1080p, unos 8 MB cada uno).
const KEEP_TEXTURES: usize = 16;
/// Cuadros pedidos a la vez como mucho (y por delante del actual).
const AHEAD: usize = 8;

enum Msg {
    Probed(Result<Info, String>),
    Done(Result<(Extracted, Option<crate::audio::Entry>), String>),
}

/// Una importación en marcha.
struct Import {
    src: PathBuf,
    name: String,
    /// Cuadro donde empezarán las capas (el del cabezal al elegir el archivo).
    at: u32,
    ffmpeg: PathBuf,
    opt: Options,
    /// Lo leído del video; con `ask`, falta elegir qué hacer con sus fps.
    info: Option<Info>,
    ask: bool,
    progress: Arc<Progress>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Import {
    /// Cancelar, abrir otro proyecto o cerrar el programa matan a ffmpeg y esperan a que se limpie lo que dejó a medias.
    fn drop(&mut self) {
        self.progress.cancel();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// La caché de los videos del proyecto que se abrió, revisada (y rehecha si falta) en otro hilo.
struct Regen {
    progress: Arc<Progress>,
    rx: mpsc::Receiver<Checked>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Regen {
    fn drop(&mut self) {
        self.progress.cancel();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

#[derive(Debug, PartialEq)]
enum Checked {
    /// Falta la caché y se está sacando otra vez.
    Working(String),
    Rebuilt(String),
    /// La caché sirve, pero el video original ya no está donde estaba.
    Moved(String),
    Problem(String),
}

pub(super) struct State {
    import: Option<Import>,
    regen: Option<Regen>,
    /// Aviso que hay que leer (por ejemplo, que falta ffmpeg).
    notice: Option<String>,
    loader: Loader,
    tex: HashMap<Key, (egui::TextureHandle, u64)>,
    failed: HashSet<Key>,
    /// El último cuadro que se vio de cada capa: se deja puesto mientras llega el nuevo.
    shown: HashMap<usize, Key>,
}

impl Default for State {
    fn default() -> Self {
        State { import: None, regen: None, notice: None, loader: Loader::new(), tex: Default::default(), failed: Default::default(), shown: Default::default() }
    }
}

/// Revisa un video del proyecto: si su caché está completa no hace nada; si no, la vuelve a sacar del original.
fn check_video(name: &str, v: &VideoRef, base: Option<&Path>, root: &Path, tools: Option<&(PathBuf, PathBuf)>, progress: &Progress, say: &dyn Fn(Checked)) {
    let source = media::resolve_source(&v.path, v.rel.as_deref(), base);
    if media::cached(root, &v.key).is_some() {
        if source.is_none() {
            say(Checked::Moved(format!("No encuentro el video original de «{name}»: se usa la copia en caché")));
        }
        return;
    }
    let Some(src) = source else {
        return say(Checked::Problem(format!("Video no encontrado en la capa «{name}»: vuelve a poner el archivo en su sitio o importa el video otra vez")));
    };
    let Some((ffmpeg, ffprobe)) = tools else {
        return say(Checked::Problem(format!("Falta ffmpeg para volver a preparar el video de «{name}»: instálalo con «winget install Gyan.FFmpeg» y abre otra vez el proyecto")));
    };
    // El archivo tiene que ser el mismo: si cambió, sus cuadros ya no serían los de la capa.
    if media::fingerprint(&src, v.per_frame, v.rate, v.base_fps).as_deref() != Ok(v.key.as_str()) {
        return say(Checked::Problem(format!("El video de «{name}» cambió desde que se importó: impórtalo otra vez")));
    }
    say(Checked::Working(format!("Preparando otra vez el video de «{name}»…")));
    let opt = Options { per_frame: v.per_frame, base_fps: v.base_fps };
    let done = media::probe(ffprobe, &src).and_then(|info| media::extract(ffmpeg, root, &src, &info, opt, progress));
    say(match done {
        Ok(_) => Checked::Rebuilt(format!("El video de «{name}» está listo")),
        Err(e) => Checked::Problem(format!("No se pudo preparar el video de «{name}»: {e}")),
    });
}

impl LeonApp {
    /// Elige un video y lo pone como capa de video (con su capa de audio) en la composición actual, desde el cabezal.
    pub(super) fn import_video(&mut self) {
        if self.video.import.is_some() {
            self.say("Ya se está importando un video");
            return;
        }
        let Some(path) = rfd::FileDialog::new().set_title("Importar video").add_filter("Video MP4 o MOV", &media::EXTENSIONS).pick_file() else { return };
        if let Err(e) = media::check_source(&path) {
            self.say(e);
            return;
        }
        let ffmpeg = self.ensure_ffmpeg();
        let ffprobe = ffmpeg.as_deref().and_then(|f| {
            render::find_ffprobe(f).or_else(|| rfd::FileDialog::new().set_title("No encuentro ffprobe: indica dónde está ffprobe.exe").add_filter("ffprobe", &["exe"]).pick_file())
        });
        let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg, ffprobe) else {
            self.video.notice = Some("Para importar video hace falta ffmpeg (gratuito, ffmpeg.org). Instálalo con «winget install Gyan.FFmpeg», vuelve a abrir LeonToon e importa el video. El proyecto no se ha cambiado.".into());
            return;
        };
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        progress.set_phase("Leyendo el video");
        let (tx2, src) = (tx.clone(), path.clone());
        std::thread::spawn(move || {
            let _ = tx2.send(Msg::Probed(media::probe(&ffprobe, &src)));
        });
        let name = path.file_stem().map_or_else(|| "Video".to_string(), |s| s.to_string_lossy().to_string());
        let opt = Options { per_frame: false, base_fps: self.project.fps.max(1) };
        self.video.import = Some(Import { src: path, name, at: self.head_frame(), ffmpeg, opt, info: None, ask: false, progress, tx, rx, worker: None });
    }

    fn start_extract(&mut self, per_frame: bool) {
        let Some(job) = self.video.import.as_mut() else { return };
        let Some(info) = job.info else { return };
        job.ask = false;
        job.opt.per_frame = per_frame;
        let Some(root) = media::cache_root() else {
            self.video.import = None;
            self.say("No encuentro la carpeta local para la caché de video");
            return;
        };
        let (tx, progress) = (job.tx.clone(), job.progress.clone());
        let (ffmpeg, src, opt) = (job.ffmpeg.clone(), job.src.clone(), job.opt);
        job.worker = Some(std::thread::spawn(move || {
            let done = media::extract(&ffmpeg, &root, &src, &info, opt, &progress).map(|x| {
                // El sonido se lee ya aquí: un WAV largo frenaría la ventana.
                let wav = x.audio.then(|| crate::audio::decode(&media::audio_path(&root, &x.key)).ok().map(crate::audio::Entry::new)).flatten();
                (x, wav)
            });
            let _ = tx.send(Msg::Done(done));
        }));
    }

    fn finish_import(&mut self, job: Import, done: Extracted, wav: Option<crate::audio::Entry>) {
        let Some(info) = job.info else { return };
        let path = job.src.to_string_lossy().to_string();
        let rel = self.project.base_dir.as_ref().and_then(|b| job.src.strip_prefix(b).ok()).map(|r| r.to_string_lossy().to_string());
        let v = VideoRef { path, rel, name: job.name.clone(), key: done.key.clone(), per_frame: job.opt.per_frame, rate: job.opt.rate(&info), base_fps: job.opt.base_fps, frames: done.frames, start: 0, audio: done.audio };
        if let (Some(e), Some(root)) = (wav, media::cache_root()) {
            self.audio.cache.insert(media::audio_path(&root, &done.key), e);
        }
        self.checkpoint();
        self.lsel.clear();
        self.sel = None;
        self.cl = self.project.insert_video(self.cl, job.at, v);
        self.video.failed.clear();
        let name = &job.name;
        self.say(if done.audio { format!("Video «{name}» importado, con su capa de audio") } else { format!("Video «{name}» importado. El video no tiene sonido") });
    }

    /// Recoge lo que hayan terminado los hilos de video y dibuja sus ventanas (avance, pregunta de fps y avisos).
    pub(super) fn video_poll(&mut self, ctx: &egui::Context) {
        self.regen_poll(ctx);
        if let Some(msg) = self.video.import.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            let Some(mut job) = self.video.import.take() else { return };
            match msg {
                Msg::Probed(Ok(info)) if !job.progress.cancelled() => {
                    job.info = Some(info);
                    job.ask = (info.fps - job.opt.base_fps as f64).abs() > 0.01;
                    let ask = job.ask;
                    self.video.import = Some(job);
                    if !ask {
                        self.start_extract(false);
                    }
                }
                Msg::Done(Ok((done, wav))) if !job.progress.cancelled() => self.finish_import(job, done, wav),
                Msg::Probed(Err(e)) | Msg::Done(Err(e)) if !job.progress.cancelled() => self.video.notice = Some(e),
                _ => self.say("Importación cancelada: no se agregó nada"),
            }
        }
        self.import_window(ctx);
        if let Some(text) = self.video.notice.clone() {
            let mut ok = false;
            egui::Window::new("Video").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&text);
                ok = ui.button("Entendido").clicked();
            });
            if ok {
                self.video.notice = None;
            }
        }
    }

    fn import_window(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.video.import else { return };
        let (mut choice, mut cancel) = (None, false);
        let fps = job.opt.base_fps;
        egui::Window::new("Importar video").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(&job.name).strong().color(TX));
            if job.ask {
                let video = job.info.map_or(0.0, |i| i.fps);
                let shown = format!("{video:.2}").trim_end_matches('0').trim_end_matches('.').replace('.', ",");
                ui.label(format!("El video va a {shown} cuadros por segundo y el proyecto a {fps}. ¿Cómo lo pongo?"));
                ui.add_space(4.0);
                if ui.button("Conservar duración").on_hover_text("Dura lo mismo que el original: se saltan o repiten cuadros").clicked() {
                    choice = Some(false);
                }
                if ui.button("Cuadro por cuadro").on_hover_text("Cada cuadro del video es un cuadro del proyecto: cambia la duración y el sonido se estira con la imagen").clicked() {
                    choice = Some(true);
                }
                cancel = ui.button("Cancelar").clicked();
            } else {
                ui.add(egui::ProgressBar::new(job.progress.get()).show_percentage().animate(true).desired_height(16.0));
                ui.horizontal(|ui| {
                    muted(ui, if job.progress.cancelled() { "Cancelando…".to_string() } else { job.progress.phase() });
                    cancel = pill(ui, "Cancelar", false).clicked();
                });
            }
        });
        if let Some(per_frame) = choice {
            self.start_extract(per_frame);
        } else if cancel {
            // Sin trabajo en marcha se cierra ya; extrayendo, se espera a que ffmpeg muera y se limpie.
            if job_is_idle(&self.video.import) {
                self.video.import = None;
                self.say("Importación cancelada: no se agregó nada");
            } else if let Some(j) = &self.video.import {
                j.progress.cancel();
            }
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    /// Al abrir un proyecto: se suelta lo del anterior y se revisa en otro hilo la caché de sus videos.
    pub(super) fn video_after_load(&mut self) {
        self.video = State::default();
        let mut seen = HashSet::new();
        let videos: Vec<(String, VideoRef)> = self
            .project
            .layers
            .iter()
            .chain(self.project.comps.iter().flat_map(|c| c.layers.iter()))
            .filter_map(|l| l.video.clone().map(|v| (l.name.clone(), v)))
            .filter(|(_, v)| seen.insert(v.key.clone()))
            .collect();
        let (false, Some(root)) = (videos.is_empty(), media::cache_root()) else { return };
        let base = self.project.base_dir.clone();
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        let worker = std::thread::spawn(move || {
            let tools = render::find_ffmpeg().and_then(|f| render::find_ffprobe(&f).map(|fp| (f, fp)));
            for (name, v) in videos {
                if p.cancelled() {
                    break;
                }
                check_video(&name, &v, base.as_deref(), &root, tools.as_ref(), &p, &|m| {
                    let _ = tx.send(m);
                });
            }
        });
        self.video.regen = Some(Regen { progress, rx, worker: Some(worker) });
    }

    fn regen_poll(&mut self, ctx: &egui::Context) {
        let Some(regen) = &self.video.regen else { return };
        let mut got = Vec::new();
        let end = loop {
            match regen.rx.try_recv() {
                Ok(m) => got.push(m),
                Err(e) => break e == mpsc::TryRecvError::Disconnected,
            }
        };
        for m in got {
            if let Checked::Rebuilt(_) = m {
                // Ya hay cuadros y sonido: se vuelve a intentar lo que antes faltaba.
                self.video.failed.clear();
                self.audio.failed.clear();
                self.audio.mix = None;
            }
            match m {
                Checked::Working(t) | Checked::Rebuilt(t) | Checked::Moved(t) | Checked::Problem(t) => self.say(t),
            }
        }
        if end {
            self.video.regen = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Antes de dibujar el visor: recoge los cuadros que terminaron de decodificarse y pide el actual y los siguientes.
    pub(super) fn video_prepare(&mut self, ctx: &egui::Context) {
        for (key, res) in self.video.loader.poll() {
            match res {
                Ok(d) => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([d.w as usize, d.h as usize], &d.rgba);
                    let tex = ctx.load_texture(format!("video_{}_{}", key.0, key.1), img, egui::TextureOptions::LINEAR);
                    self.video.tex.insert(key, (tex, self.frame_no));
                }
                Err(_) => {
                    self.video.failed.insert(key);
                }
            }
        }
        let Some(root) = media::cache_root() else { return };
        let (f, fps) = (self.frame, self.project.fps.max(1));
        let layers: Vec<usize> = (0..self.project.layers.len()).filter(|&i| self.project.layers[i].video.is_some() && self.project.layers[i].visible && self.project.layers[i].active_at(f)).collect();
        if layers.is_empty() {
            return;
        }
        // Primero los cuadros actuales de todas las capas; después, los que vienen.
        let ahead = (AHEAD / layers.len()).max(1) as u32;
        for d in 0..=ahead {
            for &li in &layers {
                let layer = &self.project.layers[li];
                let (Some(v), Some(n)) = (&layer.video, layer.video_frame(f + d, fps)) else { continue };
                if d > 0 && !layer.active_at(f + d) {
                    continue;
                }
                let key: Key = (v.key.clone(), n.to_string());
                if let Some((_, used)) = self.video.tex.get_mut(&key) {
                    *used = self.frame_no;
                    if d == 0 {
                        self.video.shown.insert(li, key);
                    }
                    continue;
                }
                if let Some((_, used)) = self.video.shown.get(&li).and_then(|k| self.video.tex.get_mut(k)) {
                    *used = self.frame_no;
                }
                if !self.video.failed.contains(&key) && self.video.loader.pending() < AHEAD {
                    // Sin medidas: el cargador lee el archivo tal cual, sin crear copias reducidas.
                    let source = SourceFrame { id: key.1.clone(), file: media::frame_file(n), ..Default::default() };
                    let dir = root.join(&v.key);
                    self.video.loader.request(key, dir, source);
                }
            }
        }
        while self.video.tex.len() > KEEP_TEXTURES {
            let Some(oldest) = self.video.tex.iter().min_by_key(|(_, (_, used))| *used).map(|(k, _)| k.clone()) else { break };
            self.video.tex.remove(&oldest);
        }
        if self.video.loader.pending() > 0 {
            ctx.request_repaint();
        }
    }

    /// Dibuja el video de la capa en el cuadro `f` dentro del visor (mientras carga, el último que se vio).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_video(&self, painter: &egui::Painter, li: usize, layer: &Layer, origin: Pos2, z: f32, f: u32, alpha: f32) {
        let (Some(v), Some(n)) = (&layer.video, layer.video_frame(f, self.project.fps.max(1))) else { return };
        let (pw, ph) = (self.project.width as f32, self.project.height as f32);
        let t = self.project.effective_at(li, f);
        let key: Key = (v.key.clone(), n.to_string());
        let found = self.video.tex.get(&key).or_else(|| self.video.shown.get(&li).filter(|k| k.0 == v.key).and_then(|k| self.video.tex.get(k)));
        if let Some((tex, _)) = found {
            let [w, h] = tex.size();
            let color = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
            super::smview::paint_fitted(painter, tex.id(), (w as f32, h as f32), (pw, ph), t, origin, z, color);
        } else if self.video.failed.contains(&key) {
            let map = |p: [f32; 2]| {
                let q = t.apply(pw, ph, p);
                Pos2::new(origin.x + q[0] * z, origin.y + q[1] * z)
            };
            let corners = [[0.0, 0.0], [pw, 0.0], [pw, ph], [0.0, ph]].map(map).to_vec();
            painter.add(Shape::convex_polygon(corners, with_alpha(Color32::from_gray(40), alpha), stk(1.5, ACCENT)));
            let text = if self.video.regen.is_some() { "Regenerando el video…" } else { "Video no encontrado" };
            painter.text(map([pw / 2.0, ph / 2.0]), Align2::CENTER_CENTER, format!("{text}\n{}", v.name), FontId::proportional(14.0), Color32::WHITE);
        }
    }
}

/// ¿La importación no tiene ningún hilo extrayendo (está leyendo el video o esperando la respuesta)?
fn job_is_idle(job: &Option<Import>) -> bool {
    job.as_ref().map_or(true, |j| j.worker.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn run(v: &VideoRef, root: &Path, tools: Option<&(PathBuf, PathBuf)>) -> Vec<Checked> {
        let got = RefCell::new(Vec::new());
        check_video("toma", v, None, root, tools, &Progress::default(), &|m| got.borrow_mut().push(m));
        got.into_inner()
    }

    #[test]
    fn a_missing_cache_is_rebuilt_from_the_original_and_a_moved_original_is_reported() {
        let Some(tools) = media::tests::tools() else { return };
        let d = media::tests::temp("regenerar");
        let (root, src) = (d.join("c"), d.join("v.mp4"));
        media::tests::make_video(&tools.0, &src, 30, true);
        let info = media::probe(&tools.1, &src).unwrap();
        let opt = Options { per_frame: true, base_fps: 24 };
        let x = media::extract(&tools.0, &root, &src, &info, opt, &Progress::default()).unwrap();
        let v = VideoRef { path: src.to_string_lossy().into_owned(), key: x.key.clone(), per_frame: true, rate: opt.rate(&info), base_fps: 24, frames: x.frames, audio: true, ..Default::default() };
        assert!(run(&v, &root, Some(&tools)).is_empty(), "completa: no se hace nada");

        // Sin caché, con el original: se rehace igual.
        std::fs::remove_dir_all(root.join(&v.key)).unwrap();
        assert!(matches!(run(&v, &root, Some(&tools))[..], [Checked::Working(_), Checked::Rebuilt(_)]));
        assert_eq!(media::cached(&root, &v.key).unwrap().frames, 60);

        // Original movido, con caché: se ve igual y se avisa.
        let moved = d.join("otro.mp4");
        std::fs::rename(&src, &moved).unwrap();
        assert!(matches!(run(&v, &root, Some(&tools))[..], [Checked::Moved(_)]));
        // Faltan los dos.
        std::fs::remove_dir_all(root.join(&v.key)).unwrap();
        assert!(matches!(&run(&v, &root, Some(&tools))[..], [Checked::Problem(t)] if t.contains("no encontrado") && t.contains("toma")));
        // Otro video en la ruta original: no se usa.
        media::tests::make_video(&tools.0, &src, 24, false);
        assert!(matches!(&run(&v, &root, Some(&tools))[..], [Checked::Problem(t)] if t.contains("cambió")));
        assert!(media::cached(&root, &v.key).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}
