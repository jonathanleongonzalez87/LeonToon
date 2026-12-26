//! Capas de video en la interfaz: importar (con su avance), volver a sacar la caché que falte al abrir y ver el video en el
//! visor. Todo lo lento (leer el video, extraerlo, decodificar cuadros) va en otros hilos: la ventana nunca espera.

use super::shell::{muted, pill};
use super::*;
use crate::media::{self, Blocked, Extracted, Info, Options};
use crate::model::VideoRef;
use crate::render::Progress;
use crate::stopmotion::{Key as TexKey, Loader, SmCache, SourceFrame};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

/// Cuadros que se mantienen como textura (a 1080p, unos 8 MB cada uno).
const KEEP_TEXTURES: usize = 16;
/// Cuadros que se piden por delante del actual.
const AHEAD: u32 = 8;
/// Pedidos pendientes por capa como mucho: con más, lo que llega ya pasó y la imagen se quedaría atrás.
const PENDING_PER_LAYER: usize = 2;
/// Cuadros que se leen por delante cuando la escena se compone entera (fusión, inclinación o precomposición).
const PRELOAD: u32 = 4;
const INSTALL: &str = "winget install Gyan.FFmpeg";

enum Msg {
    /// Lo leído del video y lo que impide importarlo conservando la duración o cuadro por cuadro.
    Probed(Result<(Info, [Option<Blocked>; 2]), String>),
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
    /// La huella del video que este sustituye («Localizar video…» con otro archivo); sin ella, son capas nuevas.
    replace: Option<String>,
    /// Lo leído del video; con `ask`, falta elegir qué hacer con sus fps.
    info: Option<Info>,
    ask: bool,
    blocked: [Option<Blocked>; 2],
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
    /// Falta la caché y se está sacando otra vez (el nombre de la capa).
    Working(String),
    Rebuilt(String),
    /// La caché sirve, pero el video original ya no está donde estaba.
    Moved(String),
    Problem(String),
}

/// Un aviso que hay que leer, con la carpeta que conviene abrir si la hay.
struct Notice {
    text: String,
    folder: Option<PathBuf>,
}

impl Notice {
    fn blocked(b: &Blocked) -> Notice {
        Notice { text: b.text(), folder: matches!(b, Blocked::Full { .. }).then(media::cache_root).flatten() }
    }
}

fn file_name(path: &Path) -> String {
    path.file_stem().map_or_else(|| "Video".to_string(), |s| s.to_string_lossy().to_string())
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1u64 << 20) as f64;
    if mb < 1024.0 {
        format!("{} MB", mb.ceil())
    } else {
        format!("{:.1} GB", mb / 1024.0).replace('.', ",")
    }
}

/// Borra lo que lleva una semana en la papelera de la caché, sin frenar el arranque.
pub(super) fn purge_old_trash() {
    let Some(root) = media::cache_root() else { return };
    std::thread::spawn(move || media::purge_trash(&root, std::time::SystemTime::now()));
}

/// Lo que se muestra antes de vaciar la caché: es exactamente lo que se moverá.
struct Emptying {
    root: PathBuf,
    list: Vec<media::Unused>,
    used: u64,
    trash: u64,
}

/// Un cuadro por leer antes de que haga falta: identificador en la caché, carpeta y archivo.
type Upcoming = (String, PathBuf, String);

/// El hilo que lee por delante los cuadros que compondrá el motor de exportación. Solo importa el último pedido.
fn preloader() -> mpsc::Sender<(SmCache, Vec<Upcoming>)> {
    let (tx, rx) = mpsc::channel::<(SmCache, Vec<Upcoming>)>();
    std::thread::spawn(move || {
        let mut next = rx.recv().ok();
        while let Some((cache, items)) = next.take() {
            for (id, dir, file) in items {
                cache.photo_file(&id, &dir, &file, media::MAX_SIDE);
                if let Ok(newer) = rx.try_recv() {
                    next = Some(newer);
                    break;
                }
            }
            next = next.or_else(|| rx.recv().ok());
        }
    });
    tx
}

/// Los cuadros de video que se compondrán en los próximos `PRELOAD` cuadros desde `f`, también dentro de precomposiciones.
fn upcoming(p: &Project, layers: &[Layer], root: &Path, f: u32, depth: u8, out: &mut Vec<Upcoming>) {
    for l in layers.iter().filter(|l| l.visible) {
        for d in 1..=PRELOAD {
            if !l.active_at(f + d) {
                continue;
            }
            if let (Some(v), Some(n)) = (&l.video, l.video_frame(f + d, p.fps.max(1))) {
                let item = (v.key.clone(), root.join(&v.key), media::frame_file(n));
                if !out.contains(&item) {
                    out.push(item);
                }
            }
        }
        if let Some(c) = l.precomp.filter(|_| depth < 8 && l.active_at(f)).and_then(|id| p.comp(id)) {
            upcoming(p, &c.layers, root, f - l.in_f, depth + 1, out);
        }
    }
}

/// ¿Vale más el cuadro que acaba de llegar que el que se ve? Solo si está más cerca del que toca: así no se retrocede.
fn closer(shown: Option<u32>, arrived: u32, want: u32) -> bool {
    shown.map_or(true, |s| arrived.abs_diff(want) < s.abs_diff(want))
}

#[derive(Default)]
pub(super) struct State {
    import: Option<Import>,
    regen: Option<Regen>,
    notice: Option<Notice>,
    /// La ventana «Falta un programa gratuito», con lo que se sepa de por qué.
    missing_tool: Option<String>,
    /// Lo que salió mal al revisar los videos del proyecto abierto: se queda a la vista hasta que se lea.
    problems: Vec<String>,
    /// El video cuya caché se está volviendo a sacar.
    preparing: Option<String>,
    /// El archivo elegido en «Localizar video…» que no es el mismo, a la espera de confirmación.
    other: Option<(VideoRef, PathBuf)>,
    emptying: Option<Emptying>,
    loader: Loader,
    tex: HashMap<TexKey, (egui::TextureHandle, u64)>,
    failed: HashSet<TexKey>,
    /// El último cuadro que se vio de cada capa: se deja puesto mientras llega el nuevo.
    shown: HashMap<usize, TexKey>,
    preload: Option<mpsc::Sender<(SmCache, Vec<Upcoming>)>>,
    preloaded: Vec<Upcoming>,
}

impl State {
    /// ¿Hay una importación abierta? (Mientras, el proyecto no se toca.)
    pub(super) fn importing(&self) -> bool {
        self.import.is_some()
    }

    pub(super) fn preparing(&self) -> Option<String> {
        self.preparing.clone()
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
        return say(Checked::Problem(format!("Video no encontrado en la capa «{name}»: elige la capa y usa «Localizar video…» en el panel")));
    };
    let Some((ffmpeg, ffprobe)) = tools else {
        return say(Checked::Problem(format!("Falta ffmpeg para volver a preparar el video de «{name}»: instálalo con «{INSTALL}» y abre otra vez el proyecto")));
    };
    // El archivo tiene que ser el mismo: si cambió, sus cuadros ya no serían los de la capa.
    if media::fingerprint(&src, v.per_frame, v.rate, v.base_fps).as_deref() != Ok(v.key.as_str()) {
        return say(Checked::Problem(format!("El video de «{name}» cambió desde que se importó: elige la capa y usa «Localizar video…» para volver a prepararlo")));
    }
    let cancelled = format!("Se canceló la preparación del video de «{name}»: se hará al volver a abrir el proyecto");
    if progress.cancelled() {
        return say(Checked::Problem(cancelled));
    }
    say(Checked::Working(name.to_string()));
    let opt = Options { per_frame: v.per_frame, base_fps: v.base_fps };
    progress.set(0.0);
    let done = media::probe(ffprobe, &src).and_then(|info| media::extract(ffmpeg, root, &src, &info, opt, progress));
    say(match done {
        Ok(_) => Checked::Rebuilt(format!("El video de «{name}» está listo")),
        Err(_) if progress.cancelled() => Checked::Problem(cancelled),
        Err(e) => Checked::Problem(format!("No se pudo preparar el video de «{name}»: {e}")),
    });
}

impl LeonApp {
    /// ffmpeg y ffprobe, si están.
    fn video_tools(&mut self) -> Option<(PathBuf, PathBuf)> {
        if self.ffmpeg.as_ref().map_or(true, |p| !p.is_file()) {
            self.ffmpeg = render::find_ffmpeg();
        }
        let ffmpeg = self.ffmpeg.clone()?;
        let ffprobe = render::find_ffprobe(&ffmpeg)?;
        Some((ffmpeg, ffprobe))
    }

    /// Elige un video y lo pone como capa de video (con su capa de audio) en la composición actual, desde el cabezal.
    pub(super) fn import_video(&mut self) {
        if self.video.import.is_some() {
            self.say("Ya se está importando un video");
            return;
        }
        // Primero el programa que hace falta: no tiene sentido elegir un archivo para luego no poder leerlo.
        let Some((ffmpeg, ffprobe)) = self.video_tools() else {
            self.video.missing_tool = Some(String::new());
            return;
        };
        let Some(path) = rfd::FileDialog::new().set_title("Importar video").add_filter("Video MP4 o MOV", &media::EXTENSIONS).pick_file() else { return };
        let opt = Options { per_frame: false, base_fps: self.project.fps.max(1) };
        self.start_import(ffmpeg, ffprobe, path, opt, None);
    }

    /// Lee el video en otro hilo y abre la ventana de importación.
    fn start_import(&mut self, ffmpeg: PathBuf, ffprobe: PathBuf, path: PathBuf, opt: Options, replace: Option<String>) {
        if let Err(e) = media::check_source(&path) {
            self.say(e);
            return;
        }
        let Some(root) = media::cache_root() else {
            self.say("No encuentro la carpeta local para la caché de video");
            return;
        };
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        progress.set_phase("Leyendo el video");
        let base_fps = opt.base_fps;
        let (tx2, src) = (tx.clone(), path.clone());
        std::thread::spawn(move || {
            let read = media::probe(&ffprobe, &src).map(|info| (info, media::check_import(&info, base_fps, &root)));
            let _ = tx2.send(Msg::Probed(read));
        });
        let name = file_name(&path);
        self.video.import = Some(Import { src: path, name, at: self.head_frame(), ffmpeg, opt, replace, info: None, ask: false, blocked: Default::default(), progress, tx, rx, worker: None });
    }

    fn start_extract(&mut self, per_frame: bool) {
        let Some(job) = self.video.import.as_mut() else { return };
        let Some(info) = job.info else { return };
        job.ask = false;
        job.opt.per_frame = per_frame;
        let Some(root) = media::cache_root() else {
            self.video.import = None;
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
        if let Some(old) = &job.replace {
            self.checkpoint();
            // Las capas de sonido nuevas empujan a las de debajo.
            for at in self.project.relink_video(old, &v) {
                if at <= self.cl {
                    self.cl += 1;
                }
                self.mt.open.insert(at.min(self.mt.open.len()), false);
            }
            self.video.problems.clear();
            self.video.failed.clear();
            self.say(format!("Video cambiado por «{}»", v.name));
            return;
        }
        // Nada pudo cambiar mientras tanto (la ventana de importar es modal): la composición y la capa son las del principio.
        self.checkpoint();
        self.lsel.clear();
        self.sel = None;
        self.cl = self.project.insert_video(self.cl, job.at, v);
        self.video.failed.clear();
        let name = &job.name;
        self.say(if done.audio { format!("Video «{name}» importado, con su capa de audio") } else { format!("Video «{name}» importado. El video no tiene sonido") });
    }

    // ---------- Enlace, localizar y vaciar la caché ----------

    pub(super) fn separate_linked(&mut self, li: usize) {
        if self.project.linked(li).is_none() {
            self.say("Esta capa no está enlazada");
            return;
        }
        self.checkpoint();
        self.project.unlink(li);
        self.say("Video y audio separados: cada capa se edita por su cuenta");
    }

    /// El video del que sale la capa `li`: el suyo o, en un sonido, el de la capa de video que use la misma caché o, si ya no
    /// está, lo que el propio sonido recuerda de él.
    fn video_ref_of(&self, li: usize) -> Option<VideoRef> {
        let l = self.project.layers.get(li)?;
        let wanted = l.video.as_ref().map(|v| &v.key).or_else(|| l.audio.as_ref().and_then(|a| a.video_key.as_ref()))?;
        self.project.video_sources().into_iter().find(|x| &x.1 == wanted)?.2
    }

    /// Los botones de una capa de video o de su sonido en el panel «Capa».
    pub(super) fn video_actions(&mut self, ui: &mut egui::Ui) {
        let linked = self.project.linked(self.cl).is_some();
        let locatable = self.video_ref_of(self.cl).is_some();
        if !linked && !locatable {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if linked && pill(ui, "Separar video y audio", false).on_hover_text("Las dos capas dejan de moverse y recortarse juntas").clicked() {
                self.separate_linked(self.cl);
            }
            if locatable && pill(ui, "Localizar video…", false).on_hover_text("Indica dónde está ahora el archivo de este video").clicked() {
                self.locate_video();
            }
        });
    }

    pub(super) fn locate_video(&mut self) {
        if self.video.import.is_some() || self.video.regen.is_some() {
            self.say("Espera a que termine la preparación del video");
            return;
        }
        let Some(old) = self.video_ref_of(self.cl) else {
            self.say("Elige antes una capa de video");
            return;
        };
        let title = format!("Localizar el video «{}»", old.name);
        let Some(path) = rfd::FileDialog::new().set_title(title).add_filter("Video MP4 o MOV", &media::EXTENSIONS).pick_file() else { return };
        self.locate_at(old, path);
    }

    /// Vuelve a enlazar el video con `path`. Si no es el mismo archivo, se pregunta antes de cambiarlo.
    fn locate_at(&mut self, old: VideoRef, path: PathBuf) {
        let found = media::check_source(&path).and_then(|()| media::fingerprint(&path, old.per_frame, old.rate, old.base_fps));
        match found {
            Err(e) => self.say(e),
            Ok(print) if print == old.key => {
                let rel = self.project.base_dir.as_ref().and_then(|b| path.strip_prefix(b).ok()).map(|r| r.to_string_lossy().to_string());
                let new = VideoRef { path: path.to_string_lossy().to_string(), rel, name: file_name(&path), ..old.clone() };
                self.checkpoint();
                self.project.relink_video(&old.key, &new);
                self.video.problems.clear();
                self.video.failed.clear();
                if media::cache_root().map_or(false, |root| media::cached(&root, &new.key).is_none()) {
                    self.start_regen(vec![(new.name.clone(), new.key.clone(), Some(new))]);
                }
                self.say("Video localizado");
            }
            Ok(_) => self.video.other = Some((old, path)),
        }
    }

    /// La ventana que pregunta antes de poner otro archivo en lugar del video.
    fn other_video_window(&mut self, ctx: &egui::Context) {
        let Some((old, path)) = &self.video.other else { return };
        let (mut yes, mut no) = (false, false);
        egui::Window::new("Es otro video").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(format!("«{}» no es el mismo archivo que el video «{}» de la capa.", file_name(path), old.name));
            ui.label("Si lo usas, se prepara de nuevo y las capas pasan a mostrarlo (Deshacer vuelve atrás). Si no tiene sonido, la capa de audio queda vacía; si lo tiene y este no, se añade su capa.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                yes = ui.button("Usar este video").clicked();
                no = ui.button("Cancelar").clicked();
            });
        });
        if no {
            self.video.other = None;
        }
        if yes {
            self.replace_video();
        }
    }

    fn replace_video(&mut self) {
        let Some((old, path)) = self.video.other.take() else { return };
        let Some((ffmpeg, ffprobe)) = self.video_tools() else {
            self.video.missing_tool = Some(String::new());
            return;
        };
        let opt = Options { per_frame: old.per_frame, base_fps: old.base_fps };
        self.start_import(ffmpeg, ffprobe, path, opt, Some(old.key));
    }

    /// Las huellas que no se pueden vaciar: las del proyecto abierto y las que Deshacer o Rehacer pueden devolver.
    fn cache_keep(&self) -> HashSet<String> {
        std::iter::once(&self.project).chain(&self.undo).chain(&self.redo).flat_map(|p| p.video_keys()).collect()
    }

    pub(super) fn open_empty_cache(&mut self) {
        if self.video.import.is_some() || self.video.regen.is_some() {
            self.say("Espera a que termine la preparación del video");
            return;
        }
        let Some(root) = media::cache_root() else {
            self.say("No encuentro la carpeta local para la caché de video");
            return;
        };
        let list = media::unused(&root, &self.cache_keep());
        let (used, trash) = media::cache_size(&root);
        self.video.emptying = Some(Emptying { root, list, used, trash });
    }

    fn empty_cache_window(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.video.emptying else { return };
        let (mut yes, mut no) = (false, false);
        egui::Window::new("Vaciar caché de video").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(format!("La caché ocupa {}.", size_text(e.used)));
            if e.trash > 0 {
                muted(ui, format!("Además hay {} en su papelera, que se borran solos a los 7 días.", size_text(e.trash)));
            }
            ui.add_space(6.0);
            if e.list.is_empty() {
                ui.label("No hay nada que vaciar: todo lo que hay lo usa este proyecto.");
            } else {
                ui.label(format!("Se pueden vaciar {} que este proyecto no usa:", size_text(e.list.iter().map(|u| u.bytes).sum())));
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    for u in &e.list {
                        muted(ui, format!("• {} ({})", u.label, size_text(u.bytes)));
                    }
                });
                ui.add_space(4.0);
                ui.label("Pasan a la papelera de la caché y se borran a los 7 días. Otro proyecto que los use los preparará de nuevo al abrirlo, si conserva el video original.");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                yes = ui.add_enabled(!e.list.is_empty(), egui::Button::new("Vaciar")).clicked();
                if ui.button("Abrir carpeta").clicked() {
                    super::exportjob::open_path(&e.root, true);
                }
                no = ui.button("Cancelar").clicked();
            });
        });
        if yes {
            self.empty_cache();
        } else if no {
            self.video.emptying = None;
        }
    }

    fn empty_cache(&mut self) {
        let Some(e) = self.video.emptying.take() else { return };
        match media::move_to_trash(&e.root, &e.list, &self.cache_keep(), std::time::SystemTime::now()) {
            Ok((n, bytes)) => self.say(format!("Caché vaciada: {n} a la papelera ({})", size_text(bytes))),
            Err(e) => self.say(e),
        }
    }

    /// Recoge lo que hayan terminado los hilos de video y dibuja sus ventanas (avance, pregunta de fps y avisos).
    pub(super) fn video_poll(&mut self, ctx: &egui::Context) {
        self.regen_poll(ctx);
        // Cerrar el programa a media importación la cancela (así se puede preguntar por los cambios sin guardar).
        if ctx.input(|i| i.viewport().close_requested()) {
            self.video.import = None;
        }
        if let Some(msg) = self.video.import.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            let Some(mut job) = self.video.import.take() else { return };
            match msg {
                Msg::Probed(Ok((info, blocked))) if !job.progress.cancelled() => {
                    // 29,97 y 30 (o 23,976 y 24) son lo mismo a efectos prácticos: no se pregunta.
                    // Al sustituir un video ya se sabe cómo se quiere: como el anterior.
                    let per_frame = job.opt.per_frame;
                    let ask = job.replace.is_none() && (info.fps / job.opt.base_fps as f64 - 1.0).abs() > 0.002;
                    // Sin pregunta solo cuenta conservar la duración; con ella, se avisa si no cabe de ninguna forma.
                    let stop = match &blocked {
                        _ if job.replace.is_some() => blocked[per_frame as usize].as_ref().map(Notice::blocked),
                        [Some(keep), per] if !ask || per.is_some() => Some(Notice::blocked(keep)),
                        _ => None,
                    };
                    if let Some(n) = stop {
                        self.video.notice = Some(n);
                    } else {
                        (job.info, job.ask, job.blocked) = (Some(info), ask, blocked);
                        self.video.import = Some(job);
                        if !ask {
                            self.start_extract(per_frame);
                        }
                    }
                }
                Msg::Done(Ok((done, wav))) if !job.progress.cancelled() => self.finish_import(job, done, wav),
                Msg::Probed(Err(e)) | Msg::Done(Err(e)) if !job.progress.cancelled() => self.video.notice = Some(Notice { text: e, folder: None }),
                _ => self.say("Importación cancelada: no se agregó nada"),
            }
        }
        self.import_window(ctx);
        self.other_video_window(ctx);
        self.empty_cache_window(ctx);
        self.missing_tool_window(ctx);
        self.video_notices(ctx);
    }

    fn import_window(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.video.import else { return };
        let (mut choice, mut cancel) = (None, ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)));
        egui::Modal::new(egui::Id::new("importar_video")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new("Importar video").size(15.0).strong().color(TX));
            ui.label(RichText::new(&job.name).color(TX));
            ui.add_space(6.0);
            match job.info.filter(|_| job.ask) {
                Some(info) => {
                    let fps = job.opt.base_fps;
                    ui.label(format!("El video va a {} cuadros por segundo y tu proyecto a {fps}. ¿Cómo lo quieres?", decimal(info.fps, 2)));
                    let (keep, per) = fps_choices(&info, fps);
                    for (per_frame, (label, help), blocked) in [(false, keep, &job.blocked[0]), (true, per, &job.blocked[1])] {
                        ui.add_space(8.0);
                        if ui.add_enabled(blocked.is_none(), egui::Button::new(RichText::new(label).strong())).clicked() {
                            choice = Some(per_frame);
                        }
                        muted(ui, blocked.as_ref().map_or(help, |b| b.text()));
                    }
                    ui.add_space(10.0);
                    cancel |= ui.button("Cancelar").clicked();
                }
                None => {
                    ui.add(egui::ProgressBar::new(job.progress.get()).show_percentage().animate(true).desired_height(16.0));
                    ui.horizontal(|ui| {
                        muted(ui, if job.progress.cancelled() { "Cancelando…".to_string() } else { job.progress.phase() });
                        cancel |= pill(ui, "Cancelar", false).clicked();
                    });
                }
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

    fn missing_tool_window(&mut self, ctx: &egui::Context) {
        let Some(why) = self.video.missing_tool.clone() else { return };
        let (mut search, mut close) = (false, false);
        egui::Window::new("Falta un programa gratuito").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label("Para importar video hace falta ffmpeg. Instálalo escribiendo esto en una terminal de Windows:");
            ui.add_space(4.0);
            ui.label(RichText::new(INSTALL).monospace().size(14.0).color(TX));
            muted(ui, "Después vuelve a elegir «Importar video…». El proyecto no se ha cambiado.");
            if !why.is_empty() {
                ui.label(RichText::new(&why).color(ACCENT));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Copiar comando").clicked() {
                    ui.ctx().copy_text(INSTALL.to_string());
                }
                search = ui.button("Ya lo tengo, buscarlo…").clicked();
                close = ui.button("Cancelar").clicked();
            });
        });
        if close {
            self.video.missing_tool = None;
        }
        if search {
            let Some(picked) = rfd::FileDialog::new().set_title("Indica dónde está ffmpeg.exe").add_filter("ffmpeg", &["exe"]).pick_file() else { return };
            if render::find_ffprobe(&picked).is_none() {
                self.video.missing_tool = Some("Junto a ese programa no está ffprobe.exe: elige el ffmpeg.exe de la carpeta «bin».".into());
                return;
            }
            media::remember_ffmpeg(&picked);
            self.ffmpeg = Some(picked);
            self.video.missing_tool = None;
            self.import_video();
        }
    }

    /// Los avisos de importación, los problemas de los videos del proyecto y el avance de su preparación.
    fn video_notices(&mut self, ctx: &egui::Context) {
        if let Some(n) = &self.video.notice {
            let mut close = false;
            egui::Window::new("Video").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(&n.text);
                ui.horizontal(|ui| {
                    if let Some(f) = &n.folder {
                        if ui.button("Abrir carpeta").clicked() {
                            super::exportjob::open_path(f, true);
                        }
                    }
                    close = ui.button("Entendido").clicked();
                });
            });
            if close {
                self.video.notice = None;
            }
        }
        if !self.video.problems.is_empty() {
            let mut close = false;
            egui::Window::new("Videos del proyecto").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -60.0]).show(ctx, |ui| {
                ui.set_max_width(440.0);
                for p in &self.video.problems {
                    ui.label(format!("• {p}"));
                }
                ui.add_space(6.0);
                close = ui.button("Entendido").clicked();
            });
            if close {
                self.video.problems.clear();
            }
        }
        if let (Some(name), Some(regen)) = (&self.video.preparing, &self.video.regen) {
            egui::Window::new("Preparando video").collapsible(false).resizable(false).anchor(Align2::RIGHT_BOTTOM, [-12.0, -34.0]).show(ctx, |ui| {
                ui.set_width(280.0);
                ui.label(format!("«{name}»"));
                ui.add(egui::ProgressBar::new(regen.progress.get()).show_percentage().animate(true).desired_height(14.0));
                if pill(ui, "Cancelar", false).clicked() {
                    regen.progress.cancel();
                }
            });
        }
    }

    /// Al abrir un proyecto: se suelta lo del anterior y se revisa en otro hilo la caché de sus videos.
    pub(super) fn video_after_load(&mut self) {
        self.video = State::default();
        self.project.fill_sound_sources();
        let videos = self.project.video_sources();
        self.start_regen(videos);
    }

    /// Revisa en otro hilo la caché de esos videos (los de `Project::video_sources`) y rehace la que falte.
    fn start_regen(&mut self, videos: Vec<(String, String, Option<VideoRef>)>) {
        let (false, Some(root)) = (videos.is_empty(), media::cache_root()) else { return };
        let base = self.project.base_dir.clone();
        let known = self.ffmpeg.clone().filter(|p| p.is_file());
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        let worker = std::thread::spawn(move || {
            let tools = known.or_else(render::find_ffmpeg).and_then(|f| render::find_ffprobe(&f).map(|fp| (f, fp)));
            // Cancelado, los que faltan también se anotan (ya no se extrae nada).
            for (name, wanted, v) in videos {
                let say = |m| {
                    let _ = tx.send(m);
                };
                match v {
                    Some(v) => check_video(&name, &v, base.as_deref(), &root, tools.as_ref(), &p, &say),
                    // Un sonido sin su video ni los datos para rehacerlo: solo cabe avisar.
                    None if media::cached(&root, &wanted).is_none() => say(Checked::Problem(format!("Falta el sonido de «{name}»: importa el video otra vez"))),
                    None => {}
                }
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
            match m {
                Checked::Working(name) => self.video.preparing = Some(name),
                Checked::Rebuilt(t) => {
                    // Ya hay cuadros y sonido: se vuelve a intentar lo que antes faltaba.
                    self.video.preparing = None;
                    self.video.failed.clear();
                    self.audio.failed.clear();
                    // El sonido leído antes puede ser el de la extracción vieja.
                    if let Some(root) = media::cache_root() {
                        self.audio.cache.forget_under(&root);
                    }
                    self.audio.mix = None;
                    self.say(t);
                }
                Checked::Moved(t) | Checked::Problem(t) => {
                    self.video.preparing = None;
                    self.video.problems.push(t);
                }
            }
        }
        if end {
            self.video.regen = None;
            self.video.preparing = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    /// Antes de dibujar el visor: recoge los cuadros que terminaron de decodificarse y pide el actual y los siguientes. Con la
    /// escena compuesta entera (que no usa texturas), solo lee por delante para la composición.
    pub(super) fn video_prepare(&mut self, ctx: &egui::Context) {
        let (f, fps) = (self.frame, self.project.fps.max(1));
        let composed = self.project.has_blend_at(f) || self.project.has_tilt_at(f);
        let any_solo = self.project.layers.iter().any(|l| l.solo);
        let layers: Vec<usize> = (0..self.project.layers.len()).filter(|&i| !composed && self.project.layers[i].video.is_some() && self.project.shows(i, f, any_solo)).collect();
        for (key, res) in self.video.loader.poll() {
            let Ok(d) = res else {
                self.video.failed.insert(key);
                continue;
            };
            let img = egui::ColorImage::from_rgba_unmultiplied([d.w as usize, d.h as usize], &d.rgba);
            let tex = ctx.load_texture(format!("video_{}_{}", key.0, key.1), img, egui::TextureOptions::LINEAR);
            self.video.tex.insert(key.clone(), (tex, self.frame_no));
            // Si el que toca aún no está, se enseña el que llegó (cuando decodificar no alcanza, la imagen sigue avanzando).
            let Ok(arrived) = key.1.parse::<u32>() else { continue };
            for &li in &layers {
                let layer = &self.project.layers[li];
                let (Some(v), Some(want)) = (&layer.video, layer.video_frame(f, fps)) else { continue };
                let shown = self.video.shown.get(&li).filter(|k| k.0 == v.key).and_then(|k| k.1.parse().ok());
                if v.key == key.0 && closer(shown, arrived, want) {
                    self.video.shown.insert(li, key.clone());
                }
            }
        }
        let Some(root) = media::cache_root() else { return };
        if composed {
            let mut next = Vec::new();
            upcoming(&self.project, &self.project.layers, &root, f, 0, &mut next);
            if !next.is_empty() && next != self.video.preloaded {
                self.video.preloaded = next.clone();
                let _ = self.video.preload.get_or_insert_with(preloader).send((self.project.sm.clone(), next));
            }
            return;
        }
        if layers.is_empty() {
            return;
        }
        // Primero los cuadros actuales de todas las capas; después, los que vienen.
        for d in 0..=AHEAD {
            for &li in &layers {
                let layer = &self.project.layers[li];
                let (Some(v), Some(n)) = (&layer.video, layer.video_frame(f + d, fps)) else { continue };
                if d > 0 && !layer.active_at(f + d) {
                    continue;
                }
                let key: TexKey = (v.key.clone(), n.to_string());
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
                if !self.video.failed.contains(&key) && self.video.loader.pending() < PENDING_PER_LAYER * layers.len() {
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
        let key: TexKey = (v.key.clone(), n.to_string());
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

/// Un número con coma decimal y sin ceros de más.
fn decimal(n: f64, places: usize) -> String {
    let s = format!("{n:.places$}");
    s.trim_end_matches('0').trim_end_matches('.').replace('.', ",")
}

/// Los dos botones de la pregunta de los fps: su texto (con cuánto durará) y la explicación de debajo.
fn fps_choices(info: &Info, fps: u32) -> ((String, String), (String, String)) {
    let secs = |s: f64| format!("{s:.1} s").replace('.', ",");
    let per = info.duration * info.fps / fps as f64;
    let speed = if info.fps > fps as f64 { "más lento" } else { "más rápido" };
    let (keep_sound, per_sound) = if info.has_audio { (" El sonido no cambia.", " El sonido se estira con la imagen, sin cambiar el tono.") } else { ("", "") };
    (
        (format!("Conservar duración ({})", secs(info.duration)), format!("Va a la misma velocidad: se saltan o repiten cuadros.{keep_sound}")),
        (format!("Cuadro por cuadro ({})", secs(per)), format!("Se ven todos los cuadros y el video va {speed}.{per_sound}")),
    )
}

/// ¿La importación no tiene ningún hilo extrayendo (está leyendo el video o esperando la respuesta)?
fn job_is_idle(job: &Option<Import>) -> bool {
    job.as_ref().map_or(true, |j| j.worker.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_late_frame_is_shown_only_if_it_gets_closer_to_the_one_due() {
        // Reproduciendo con retraso: avanza con lo que llega y no vuelve atrás.
        assert!(closer(None, 3, 10) && closer(Some(3), 5, 10) && !closer(Some(5), 4, 10) && !closer(Some(5), 5, 10));
        // Arrastrando hacia atrás o al volver al principio del bucle, también se acerca.
        assert!(closer(Some(47), 2, 0) && closer(Some(20), 12, 10));
    }

    #[test]
    fn the_fps_question_tells_how_long_each_way_lasts_and_what_happens_to_the_sound() {
        let info = Info { duration: 2.0, fps: 30.0, width: 320, height: 180, has_audio: true, video_start: 0.0 };
        let (keep, per) = fps_choices(&info, 24);
        assert_eq!((keep.0.as_str(), per.0.as_str()), ("Conservar duración (2,0 s)", "Cuadro por cuadro (2,5 s)"));
        assert!(keep.1.contains("El sonido no cambia") && per.1.contains("más lento") && per.1.contains("sin cambiar el tono"));
        let (keep, per) = fps_choices(&Info { fps: 12.0, has_audio: false, ..info }, 24);
        assert!(!keep.1.contains("sonido") && !per.1.contains("sonido") && per.1.contains("más rápido"));
        assert_eq!((decimal(29.97, 2), decimal(30.0, 2)), ("29,97".to_string(), "30".to_string()));
    }

    #[test]
    fn frames_are_read_ahead_also_inside_precompositions() {
        let mut p = Project::blank(64, 36, 24, 48);
        p.insert_video(0, 0, VideoRef { name: "a".into(), rate: 24.0, base_fps: 24, frames: 48, ..Default::default() });
        let files = |p: &Project, f| {
            let mut out = Vec::new();
            upcoming(p, &p.layers, Path::new("C:/c"), f, 0, &mut out);
            out.into_iter().map(|i| i.2).collect::<Vec<_>>()
        };
        assert_eq!(files(&p, 10), ["f_000012.jpg", "f_000013.jpg", "f_000014.jpg", "f_000015.jpg"]);
        let inner = std::mem::take(&mut p.layers);
        p.comps.push(crate::model::Composition { id: 7, layers: inner, length: 48, ..Default::default() });
        let mut pre = Layer::new("pre");
        pre.kind = LayerKind::Precomp;
        pre.precomp = Some(7);
        pre.in_f = 4;
        p.layers.push(pre);
        assert_eq!(files(&p, 10).first().map(String::as_str), Some("f_000008.jpg"), "en el tiempo de la precomposición");
    }

    /// La aplicación sin ventana, con una pareja de video y sonido desde el cuadro 0 como primeras capas.
    fn app_with_pair(v: VideoRef) -> LeonApp {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        // Con «captura» no hay copias de seguridad ni archivos de sesión.
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.project = Project::blank(640, 360, 24, 48);
        app.project.insert_video(0, 0, v);
        app.cl = 0;
        app
    }

    fn some_video(path: &Path, key: String) -> VideoRef {
        VideoRef { path: path.to_string_lossy().into_owned(), name: "toma".into(), key, rate: 24.0, base_fps: 24, frames: 48, audio: true, ..Default::default() }
    }

    #[test]
    fn separating_duplicating_and_deleting_leave_no_link_behind() {
        let v = some_video(Path::new("C:/no/existe.mp4"), "1".repeat(32));
        let mut app = app_with_pair(v.clone());
        app.separate_linked(1);
        assert!(app.project.layers[..2].iter().all(|l| l.link.is_none()));
        app.do_undo();
        assert_eq!(app.project.linked(0), Some(1));

        app.duplicate_layer();
        assert!(app.project.layers[0].link.is_none(), "la copia no está enlazada");
        assert_eq!(app.project.linked(1), Some(2), "la original sigue con su pareja");
        app.do_undo();

        app.delete_layer();
        assert_eq!(app.project.layers[0].kind, LayerKind::Audio, "la otra se queda");
        assert!(app.project.layers[0].link.is_none());
        app.do_undo();
        assert_eq!(app.project.linked(0), Some(1));
    }

    #[test]
    fn cutting_from_the_timeline_keeps_the_layer_marks_and_undoes_in_one_step() {
        let mut app = app_with_pair(some_video(Path::new("C:/no/existe.mp4"), "2".repeat(32)));
        let layers = app.project.layers.len();
        app.mt.open = vec![false; layers];
        app.mt.open[1] = true;
        app.cl = 1; // con el sonido elegido
        app.mt_split(24, Some(1));
        assert_eq!(app.project.layers.len(), layers + 2);
        assert_eq!((app.project.linked(0), app.project.linked(1)), (Some(2), Some(3)));
        assert_eq!(app.cl, 2, "queda elegida la segunda parte del sonido");
        assert_eq!(app.mt.open.iter().position(|o| *o), Some(3), "la fila desplegada sigue a su capa");
        app.do_undo();
        assert_eq!(app.project.layers.len(), layers);
    }

    #[test]
    fn locating_a_moved_video_relinks_it_and_a_different_one_asks_first() {
        let d = media::tests::temp("localizar");
        let (old_place, new_place) = (d.join("v.mp4"), d.join("otro sitio.mp4"));
        std::fs::write(&new_place, b"contenido del video").unwrap();
        let v = some_video(&old_place, media::fingerprint(&new_place, false, 24.0, 24).unwrap());
        // Su caché está: localizarlo no necesita ffmpeg.
        let root = media::cache_root().unwrap();
        let folder = root.join(&v.key);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("meta.json"), br#"{"version":2,"frames":1,"width":2,"height":2,"audio":false,"files":[]}"#).unwrap();
        let mut app = app_with_pair(v.clone());
        app.locate_at(v.clone(), new_place.clone());
        assert!(app.video.other.is_none() && app.video.regen.is_none());
        assert_eq!(app.project.layers[0].video.as_ref().unwrap().path, new_place.to_string_lossy());
        assert_eq!(app.project.layers[1].audio.as_ref().unwrap().path, new_place.to_string_lossy());
        app.do_undo();
        assert_eq!(app.project.layers[0].video.as_ref().unwrap().path, old_place.to_string_lossy());

        let different = d.join("distinto.mp4");
        std::fs::write(&different, b"otra cosa").unwrap();
        app.locate_at(v.clone(), different.clone());
        assert_eq!(app.video.other.as_ref().map(|o| o.1.clone()), Some(different));
        assert_eq!(app.project.layers[0].video.as_ref().unwrap().path, v.path, "sin confirmar no cambia nada");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_cache_in_use_includes_what_undo_can_bring_back() {
        let mut app = app_with_pair(some_video(Path::new("C:/no/existe.mp4"), "3".repeat(32)));
        app.delete_layer();
        app.delete_layer();
        assert!(app.project.video_keys().is_empty());
        assert!(app.cache_keep().contains(&"3".repeat(32)));
    }

    /// Revisa la caché como al abrir el proyecto y espera a que termine.
    fn reopen(app: &mut LeonApp) {
        app.video_after_load();
        let ctx = egui::Context::default();
        let started = std::time::Instant::now();
        while app.video.regen.is_some() {
            assert!(started.elapsed() < Duration::from_secs(60), "la preparación no termina");
            std::thread::sleep(Duration::from_millis(20));
            app.regen_poll(&ctx);
        }
    }

    #[test]
    fn the_sound_of_a_deleted_video_layer_is_still_rebuilt_or_reported() {
        let Some(tools) = media::tests::tools() else { return };
        let d = media::tests::temp("sonido solo");
        let src = d.join("v.mp4");
        media::tests::make_video(&tools.0, &src, 29, true);
        let info = media::probe(&tools.1, &src).unwrap();
        let root = media::cache_root().unwrap();
        let opt = Options { per_frame: true, base_fps: 24 };
        let done = media::extract(&tools.0, &root, &src, &info, opt, &Progress::default()).unwrap();
        let v = VideoRef { rate: opt.rate(&info), per_frame: true, frames: done.frames, ..some_video(&src, done.key.clone()) };
        let mut app = app_with_pair(v);
        app.ffmpeg = Some(tools.0.clone());
        app.delete_layer();
        // Como al abrir un proyecto guardado.
        app.project = serde_json::from_str(&serde_json::to_string(&app.project).unwrap()).unwrap();
        std::fs::remove_dir_all(root.join(&done.key)).unwrap();
        reopen(&mut app);
        assert!(media::audio_path(&root, &done.key).is_file(), "el sonido se vuelve a sacar");

        // Un proyecto sin los datos para rehacerlo: se avisa de que falta.
        std::fs::remove_dir_all(root.join(&done.key)).unwrap();
        let mut json = serde_json::to_value(&app.project).unwrap();
        json["layers"][0]["audio"].as_object_mut().unwrap().remove("source");
        app.project = serde_json::from_value(json).unwrap();
        reopen(&mut app);
        assert!(matches!(&app.video.problems[..], [t] if t.contains("sonido") && t.contains("toma")), "{:?}", app.video.problems);
        let _ = std::fs::remove_dir_all(d);
    }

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
        let done = media::extract(&tools.0, &root, &src, &info, opt, &Progress::default()).unwrap();
        let huella = done.key.clone();
        let v = VideoRef { path: src.to_string_lossy().into_owned(), key: huella.clone(), per_frame: true, rate: opt.rate(&info), base_fps: 24, frames: done.frames, audio: true, ..Default::default() };
        assert!(run(&v, &root, Some(&tools)).is_empty(), "completa: no se hace nada");

        // Sin caché, con el original: se rehace igual.
        std::fs::remove_dir_all(root.join(&huella)).unwrap();
        assert!(matches!(run(&v, &root, Some(&tools))[..], [Checked::Working(_), Checked::Rebuilt(_)]));
        assert_eq!(media::cached(&root, &huella).unwrap().frames, 60);

        // Original movido, con caché: se ve igual y se avisa.
        let moved = d.join("otro.mp4");
        std::fs::rename(&src, &moved).unwrap();
        assert!(matches!(run(&v, &root, Some(&tools))[..], [Checked::Moved(_)]));
        // Faltan los dos.
        std::fs::remove_dir_all(root.join(&huella)).unwrap();
        assert!(matches!(&run(&v, &root, Some(&tools))[..], [Checked::Problem(t)] if t.contains("no encontrado") && t.contains("toma")));
        // Otro video en la ruta original: no se usa.
        media::tests::make_video(&tools.0, &src, 24, false);
        assert!(matches!(&run(&v, &root, Some(&tools))[..], [Checked::Problem(t)] if t.contains("cambió")));
        assert!(media::cached(&root, &huella).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
}
