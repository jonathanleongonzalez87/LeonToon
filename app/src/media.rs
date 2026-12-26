//! Video importado (capas de video): lo que se sabe del archivo, su caché de cuadros y sonido, y las órdenes de ffmpeg.
//! No tiene interfaz. ffmpeg y ffprobe se lanzan siempre con los argumentos en una lista (nunca por una consola), solo pueden
//! leer archivos locales y la ruta va con el prefijo `file:`.

use crate::model::{Layer, LayerKind, Project};
use crate::render::Progress;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Extensiones que se importan (todas son el mismo contenedor, el que lee `-f mov`).
pub const EXTENSIONS: [&str; 3] = ["mp4", "mov", "m4v"];
/// Límites por video (cinco minutos o 9000 cuadros) y de toda la caché.
pub const MAX_SECS: f64 = 300.0;
pub const MAX_FRAMES: u32 = 9000;
pub const MAX_CACHE_BYTES: u64 = 5 << 30;
/// Lado mayor de los cuadros de la caché: sirven para ver y para exportar.
const MAX_SIDE: u32 = 1920;
/// Versión del formato de la caché: cambiarla obliga a extraer de nuevo.
const FORMAT: u32 = 1;
const META: &str = "meta.json";
const AUDIO: &str = "audio.wav";

/// La carpeta de la caché: local de este equipo (ni se sincroniza ni viaja con el proyecto).
#[cfg(not(test))]
pub fn cache_root() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("LeonToon").join("video"))
}

/// En las pruebas, una carpeta temporal: nunca se toca la caché real.
#[cfg(test)]
pub fn cache_root() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("leontoon_cache_video_{}", std::process::id())))
}

/// ¿Es una huella válida (32 caracteres hexadecimales)? Es el nombre de una carpeta de la caché: nada más puede colarse.
pub fn valid_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

/// El archivo del cuadro `n` (desde 0) de la caché.
pub fn frame_file(n: u32) -> String {
    format!("f_{:06}.jpg", n + 1)
}

pub fn audio_path(root: &Path, key: &str) -> PathBuf {
    root.join(key).join(AUDIO)
}

// ---------- Rutas ----------

/// Comprueba la ruta de un video antes de tocarla: un archivo local (ni red ni direcciones), completo y de una extensión admitida.
/// No mira si existe: así una ruta de red en un proyecto ajeno no llega a provocar una conexión.
pub fn check_source(path: &Path) -> Result<(), String> {
    let s = path.to_string_lossy();
    if s.starts_with(r"\\") || s.starts_with("//") || s.contains("://") {
        return Err("Solo se importan videos guardados en este equipo (no en la red)".into());
    }
    if !path.is_absolute() {
        return Err("La ruta del video no es completa".into());
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err("Solo se importan videos MP4 o MOV".into());
    }
    Ok(())
}

/// Dónde está el video original: la ruta completa o la relativa a la carpeta del proyecto, ya comprobada.
pub fn resolve_source(path: &str, rel: Option<&str>, base: Option<&Path>) -> Option<PathBuf> {
    let ok = |p: &PathBuf| check_source(p).is_ok() && p.is_file();
    let abs = PathBuf::from(path);
    if ok(&abs) {
        return Some(abs);
    }
    let rel = Path::new(rel?);
    if !rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    let joined = base?.join(rel);
    ok(&joined).then_some(joined)
}

// ---------- ffprobe ----------

/// Lo que hace falta saber de un video antes de importarlo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub duration: f64,
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

fn ratio(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let v = n.parse::<f64>().ok()? / d.parse::<f64>().ok()?;
    (v.is_finite() && v > 0.0).then_some(v)
}

/// Lee la respuesta JSON de ffprobe.
pub fn parse_probe(json: &[u8]) -> Result<Info, String> {
    let bad = || "No se pudo leer el video (¿está completo?)".to_string();
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|_| bad())?;
    let streams = v["streams"].as_array().ok_or_else(bad)?;
    let video = streams.iter().find(|s| s["codec_type"] == "video").ok_or("El archivo no tiene imagen de video")?;
    let fps = video["avg_frame_rate"].as_str().and_then(ratio).or_else(|| video["r_frame_rate"].as_str().and_then(ratio)).ok_or_else(bad)?;
    let duration = v["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|d| d.is_finite() && *d > 0.0).ok_or_else(bad)?;
    let side = |k: &str| video[k].as_u64().unwrap_or(0).min(16_384) as u32;
    Ok(Info { duration, fps, width: side("width"), height: side("height"), has_audio: streams.iter().any(|s| s["codec_type"] == "audio") })
}

fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sin ventana de consola
    }
    c.stdin(Stdio::null());
    c
}

fn file_url(path: &Path) -> OsString {
    let mut s = OsString::from("file:");
    s.push(path);
    s
}

/// Los argumentos de entrada comunes: solo archivos locales y el contenedor MP4/MOV (un archivo disfrazado de lista de
/// reproducción no puede abrir otras rutas ni la red).
fn input_args(src: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-protocol_whitelist", "file", "-f", "mov", "-i"].map(OsString::from).to_vec();
    a.push(file_url(src));
    a
}

pub fn probe(ffprobe: &Path, src: &Path) -> Result<Info, String> {
    check_source(src)?;
    let out = command(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_entries", "format=duration:stream=codec_type,avg_frame_rate,r_frame_rate,width,height"])
        .args(input_args(src))
        .output()
        .map_err(|e| format!("No se pudo iniciar ffprobe: {e}"))?;
    if !out.status.success() {
        return Err("No se pudo leer el video (¿es un MP4 o MOV de verdad?)".into());
    }
    parse_probe(&out.stdout)
}

// ---------- ffmpeg ----------

/// El filtro que cambia la velocidad del sonido sin cambiar el tono. Cada paso de `atempo` admite de 0,5 a 2 sin saltarse muestras.
pub fn atempo_chain(mut tempo: f64) -> String {
    let mut parts = Vec::new();
    while tempo < 0.5 {
        parts.push("atempo=0.5".to_string());
        tempo /= 0.5;
    }
    while tempo > 2.0 {
        parts.push("atempo=2.0".to_string());
        tempo /= 2.0;
    }
    parts.push(format!("atempo={tempo:.6}"));
    parts.join(",")
}

/// Los cuadros como JPEG. Sin `fps` (cuadro por cuadro) salen tal cual están en el video.
pub fn frames_args(src: &Path, dir: &Path, fps: Option<u32>) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-nostdin", "-v", "error"].map(OsString::from).to_vec();
    a.extend(input_args(src));
    a.extend(["-map", "0:v:0", "-an"].map(OsString::from));
    // Los JPEG usan el rango completo y la matriz BT.601: sin convertir, los videos HD saldrían con otros colores.
    let size = format!("scale='min({MAX_SIDE},iw)':'min({MAX_SIDE},ih)':force_original_aspect_ratio=decrease:out_color_matrix=bt601:out_range=full,format=yuvj420p");
    match fps {
        Some(f) => a.extend([OsString::from("-vf"), format!("fps={f},{size}").into()]),
        None => a.extend([OsString::from("-fps_mode"), "passthrough".into(), "-vf".into(), size.into()]),
    }
    a.extend(["-frames:v", &(MAX_FRAMES + 1).to_string(), "-q:v", "3", "-progress", "pipe:1"].map(OsString::from));
    // `%` en el nombre de una carpeta se confundiría con el número del cuadro.
    let mut pattern = PathBuf::from(dir.to_string_lossy().replace('%', "%%"));
    pattern.push("f_%06d.jpg");
    a.push(pattern.into());
    a
}

/// El sonido como WAV estéreo de 48 kHz, estirado o encogido si `tempo` no es 1.
pub fn audio_args(src: &Path, out: &Path, tempo: f64) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-nostdin", "-v", "error"].map(OsString::from).to_vec();
    a.extend(input_args(src));
    a.extend(["-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"].map(OsString::from));
    if (tempo - 1.0).abs() > 1e-6 {
        a.extend([OsString::from("-af"), atempo_chain(tempo).into()]);
    }
    a.extend(["-t", &(MAX_SECS / tempo.min(1.0)).ceil().to_string(), "-progress", "pipe:1"].map(OsString::from));
    a.push(out.into());
    a
}

/// Lanza ffmpeg, informa del avance (`frame=N` de `-progress`) y lo mata si se cancela.
fn run_ffmpeg(ffmpeg: &Path, args: Vec<OsString>, progress: &Progress, on_frame: impl Fn(u32) + Send) -> Result<(), String> {
    let mut child = command(ffmpeg).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("No se pudo iniciar ffmpeg: {e}"))?;
    let (out, mut err) = (child.stdout.take(), child.stderr.take());
    // Lo último que escribió como error (se vacía en otro hilo: una tubería llena dejaría a ffmpeg esperando).
    let tail = Arc::new(Mutex::new(String::new()));
    let status = std::thread::scope(|s| {
        if let Some(out) = out {
            s.spawn(move || {
                for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    if let Some(n) = line.strip_prefix("frame=").and_then(|n| n.trim().parse().ok()) {
                        on_frame(n);
                    }
                }
            });
        }
        if let Some(err) = err.as_mut() {
            let tail = tail.clone();
            s.spawn(move || {
                let mut buf = [0u8; 1024];
                while let Ok(n @ 1..) = err.read(&mut buf) {
                    if let Ok(mut t) = tail.lock() {
                        t.push_str(&String::from_utf8_lossy(&buf[..n]));
                        let cut = (t.len().saturating_sub(2048)..=t.len()).find(|&i| t.is_char_boundary(i)).unwrap_or(0);
                        t.drain(..cut);
                    }
                }
            });
        }
        loop {
            if progress.cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Importación cancelada".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => return Ok(st),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Falló ffmpeg: {e}"));
                }
            }
        }
    })?;
    if !status.success() {
        let t = tail.lock().map(|t| t.clone()).unwrap_or_default();
        return Err(format!("ffmpeg no pudo leer el video: {}", t.lines().last().unwrap_or("error desconocido")));
    }
    Ok(())
}

// ---------- Caché ----------

/// Lo que queda anotado en `meta.json`: es el registro de que la carpeta la creó la app, con lo que hay dentro.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Meta {
    pub version: u32,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
    /// Archivos de la carpeta y su tamaño.
    pub files: Vec<(String, u64)>,
}

/// La entrada de la caché, si está completa.
pub fn cached(root: &Path, key: &str) -> Option<Meta> {
    if !valid_key(key) {
        return None;
    }
    let dir = root.join(key);
    let meta: Meta = serde_json::from_slice(&std::fs::read(dir.join(META)).ok()?).ok()?;
    let complete = meta.version == FORMAT && meta.frames > 0 && meta.files.iter().all(|(n, size)| std::fs::metadata(dir.join(n)).map_or(false, |m| m.len() == *size));
    complete.then_some(meta)
}

/// Cómo importar un video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Cada cuadro del video es un cuadro del proyecto (la imagen cambia de duración y el sonido la sigue).
    pub per_frame: bool,
    /// Cuadros por segundo del proyecto al importar.
    pub base_fps: u32,
}

impl Options {
    /// Cuadros de la caché por segundo de video.
    pub fn rate(&self, info: &Info) -> f32 {
        if self.per_frame {
            info.fps as f32
        } else {
            self.base_fps as f32
        }
    }
}

/// La huella de una extracción: el contenido (tamaño, principio y final del archivo) y cómo se extrae. No depende de la ruta.
pub fn fingerprint(src: &Path, per_frame: bool, rate: f32, base_fps: u32) -> Result<String, String> {
    const CHUNK: u64 = 1 << 20;
    let io = |e: std::io::Error| format!("No se pudo leer el video: {e}");
    let mut f = std::fs::File::open(src).map_err(io)?;
    let len = f.metadata().map_err(io)?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    let mut buf = Vec::new();
    (&mut f).take(CHUNK).read_to_end(&mut buf).map_err(io)?;
    h.update(&buf);
    if len > CHUNK {
        buf.clear();
        f.seek(SeekFrom::Start(len - CHUNK)).map_err(io)?;
        f.read_to_end(&mut buf).map_err(io)?;
        h.update(&buf);
    }
    h.update([per_frame as u8]);
    h.update(rate.to_le_bytes());
    // Solo cuadro por cuadro depende de los fps del proyecto: el sonido se estira con ellos.
    h.update(if per_frame { base_fps } else { 0 }.to_le_bytes());
    h.update(FORMAT.to_le_bytes());
    Ok(h.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// Bytes que ocupa toda la caché.
fn used_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => used_bytes(&e.path()),
            _ => e.metadata().map_or(0, |m| m.len()),
        })
        .sum()
}

/// Cuadros que saldrán y lo que ocuparán, más o menos (un cuadro real de 1080p pesa hasta unos 350 KB).
fn estimate(info: &Info, rate: f32) -> (u32, u64) {
    let frames = (info.duration * rate as f64).ceil().min(u32::MAX as f64) as u32;
    let k = (MAX_SIDE as f64 / info.width.max(info.height).max(1) as f64).min(1.0);
    let pixels = if info.width == 0 { 1920.0 * 1080.0 } else { info.width as f64 * info.height as f64 * k * k };
    (frames, (frames as f64 * pixels * 0.17 + if info.has_audio { info.duration * 192_000.0 } else { 0.0 }) as u64)
}

fn check_limits(info: &Info, rate: f32, used: u64, root: &Path) -> Result<u32, String> {
    if !(1.0..=120.0).contains(&rate) {
        return Err(format!("El video va a {rate:.0} cuadros por segundo: impórtalo conservando la duración"));
    }
    let (frames, bytes) = estimate(info, rate);
    if info.duration > MAX_SECS || frames > MAX_FRAMES {
        return Err(format!("El video es demasiado largo ({:.0} s, {frames} cuadros): el máximo es 5 minutos o {MAX_FRAMES} cuadros. Recórtalo antes de importarlo", info.duration));
    }
    if used + bytes > MAX_CACHE_BYTES {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        return Err(format!("No cabe en la caché de video: ocupa {:.1} GB de 5 GB y este video necesita unos {:.1} GB. Está en {}: libera espacio ahí y vuelve a importar", gb(used), gb(bytes), root.display()));
    }
    Ok(frames)
}

/// Lo que salió de una importación.
#[derive(Clone, Debug, PartialEq)]
pub struct Extracted {
    pub key: String,
    pub frames: u32,
    pub audio: bool,
    /// Ya estaba en la caché: no se lanzó ffmpeg.
    pub from_cache: bool,
}

/// Deja los cuadros y el sonido del video en la caché. Se extrae en una carpeta `.parcial` que solo pasa a ser la buena al
/// terminar: cancelar o fallar no deja nada a medias.
pub fn extract(ffmpeg: &Path, root: &Path, src: &Path, info: &Info, opt: Options, progress: &Progress) -> Result<Extracted, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    check_source(src)?;
    let rate = opt.rate(info);
    let key = fingerprint(src, opt.per_frame, rate, opt.base_fps)?;
    if let Some(m) = cached(root, &key) {
        progress.set(1.0);
        return Ok(Extracted { key, frames: m.frames, audio: m.audio, from_cache: true });
    }
    let expected = check_limits(info, rate, used_bytes(root), root)?;
    let part = root.join(format!("{key}.{}-{}.parcial", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root).map_err(|e| format!("No se pudo crear la caché de video: {e}"))?;
    std::fs::create_dir(&part).map_err(|e| format!("No se pudo crear la caché de video: {e}"))?;
    let result = fill(ffmpeg, &part, src, info, opt, expected, progress).and_then(|meta| publish(root, &part, &key).map(|()| meta));
    match result {
        Ok(m) => {
            progress.set(1.0);
            Ok(Extracted { key, frames: m.frames, audio: m.audio, from_cache: false })
        }
        Err(e) => {
            discard(&part);
            Err(e)
        }
    }
}

fn fill(ffmpeg: &Path, dir: &Path, src: &Path, info: &Info, opt: Options, expected: u32, progress: &Progress) -> Result<Meta, String> {
    progress.set_phase("Sacando los cuadros del video");
    let share = if info.has_audio { 0.9 } else { 1.0 };
    run_ffmpeg(ffmpeg, frames_args(src, dir, (!opt.per_frame).then_some(opt.base_fps)), progress, |n| {
        progress.set(n as f32 / expected.max(1) as f32 * share);
    })?;
    let mut files = Vec::new();
    let mut frames = 0;
    while let Ok(m) = std::fs::metadata(dir.join(frame_file(frames))) {
        files.push((frame_file(frames), m.len()));
        frames += 1;
    }
    if frames == 0 {
        return Err("El video no tiene cuadros que se puedan leer".into());
    }
    if frames > MAX_FRAMES {
        return Err(format!("El video es demasiado largo: el máximo es {MAX_FRAMES} cuadros. Recórtalo antes de importarlo"));
    }
    if info.has_audio {
        progress.set_phase("Sacando el sonido");
        progress.set(share);
        let tempo = if opt.per_frame { opt.base_fps as f64 / opt.rate(info) as f64 } else { 1.0 };
        run_ffmpeg(ffmpeg, audio_args(src, &dir.join(AUDIO), tempo), progress, |_| {})?;
        files.push((AUDIO.into(), std::fs::metadata(dir.join(AUDIO)).map_err(|_| "No se pudo sacar el sonido del video")?.len()));
    }
    let (width, height) = image::image_dimensions(dir.join(frame_file(0))).map_err(|e| format!("No se pudo leer un cuadro: {e}"))?;
    let meta = Meta { version: FORMAT, frames, width, height, audio: info.has_audio, files };
    std::fs::write(dir.join(META), serde_json::to_vec(&meta).map_err(|e| e.to_string())?).map_err(|e| format!("No se pudo guardar la caché: {e}"))?;
    Ok(meta)
}

/// La carpeta terminada pasa a ser la de la huella. Si había una incompleta, se aparta a `_papelera` (no se borra).
fn publish(root: &Path, part: &Path, key: &str) -> Result<(), String> {
    let dest = root.join(key);
    if std::fs::symlink_metadata(&dest).is_ok() {
        // Otra importación del mismo video terminó antes: vale la suya.
        if cached(root, key).is_some() {
            discard(part);
            return Ok(());
        }
        let bin = root.join("_papelera");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        std::fs::create_dir_all(&bin).and_then(|()| std::fs::rename(&dest, bin.join(format!("{key}-{stamp}")))).map_err(|e| format!("No se pudo apartar una caché incompleta: {e}"))?;
    }
    std::fs::rename(part, &dest).map_err(|e| format!("No se pudo guardar la caché: {e}"))
}

/// Limpia una extracción sin terminar: solo los archivos que esta escribe y, si queda vacía, la carpeta.
fn discard(part: &Path) {
    let Ok(rd) = std::fs::read_dir(part) else { return };
    for e in rd.flatten() {
        let n = e.file_name();
        let n = n.to_string_lossy();
        if n == AUDIO || n == META || (n.starts_with("f_") && n.ends_with(".jpg")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::remove_dir(part);
}

// ---------- En el proyecto ----------

/// La primera capa (de cualquier composición) a la que le faltan cuadros en la caché para los cuadros `a..=b` de la principal,
/// o, con `sound`, el sonido. Sirve para no exportar en silencio algo incompleto.
pub fn missing_in_export(p: &Project, a: u32, b: u32, sound: bool) -> Option<String> {
    let root = cache_root()?;
    let fps = p.fps.max(1);
    missing_layers(p, &p.layers, &root, fps, (a, b), p.length, sound, 0)
}

#[allow(clippy::too_many_arguments)]
fn missing_layers(p: &Project, layers: &[Layer], root: &Path, fps: u32, (a, b): (u32, u32), len: u32, sound: bool, depth: u8) -> Option<String> {
    for l in layers.iter().filter(|l| l.visible) {
        let (first, last) = (l.in_f.max(a), l.out_frame(len).min(b));
        if first > last {
            continue;
        }
        let missing = match l.kind {
            LayerKind::Video => l.video.as_ref().map_or(true, |_| (first..=last).any(|f| l.video_frame(f, fps).zip(l.video.as_ref()).map_or(true, |(n, v)| !root.join(&v.key).join(frame_file(n)).is_file()))),
            LayerKind::Audio if sound => l.audio.as_ref().and_then(|au| au.video_key.as_ref()).map_or(false, |k| !audio_path(root, k).is_file()),
            LayerKind::Precomp if depth < 8 => {
                if let Some(c) = l.precomp.and_then(|id| p.comp(id)) {
                    let inner = (first - l.in_f, last - l.in_f);
                    if let Some(name) = missing_layers(p, &c.layers, root, fps, inner, c.length, sound, depth + 1) {
                        return Some(name);
                    }
                }
                false
            }
            _ => false,
        };
        if missing {
            return Some(l.name.clone());
        }
    }
    None
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("leontoon_media_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// ffmpeg y ffprobe de este equipo, o `None` (la prueba se omite).
    pub fn tools() -> Option<(PathBuf, PathBuf)> {
        let found = crate::render::find_ffmpeg().and_then(|f| crate::render::find_ffprobe(&f).map(|p| (f, p)));
        if found.is_none() {
            eprintln!("ffmpeg no está instalado en este equipo: se omite la prueba de video");
        }
        found
    }

    /// Video sintético: un segundo rojo y otro azul a `fps`, con un tono si `sound`.
    pub fn make_video(ffmpeg: &Path, out: &Path, fps: u32, sound: bool) {
        let mut c = command(ffmpeg);
        c.args(["-y", "-v", "error"]);
        for color in ["red", "blue"] {
            c.args(["-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r={fps}:d=1")]);
        }
        if sound {
            c.args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2", "-map", "2:a", "-c:a", "aac"]);
        }
        c.args(["-filter_complex", "[0:v][1:v]concat=n=2:v=1[v]", "-map", "[v]", "-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(out);
        assert!(c.status().unwrap().success(), "no se pudo crear el video de prueba");
    }

    fn keep(fps: u32) -> Options {
        Options { per_frame: false, base_fps: fps }
    }

    /// Respuesta de ffprobe 9.1 para un 1080p30 con sonido (grabada).
    const PROBE: &[u8] = br#"{"programs":[],"stream_groups":[],"streams":[{"codec_type":"video","width":1920,"height":1080,"r_frame_rate":"30/1","avg_frame_rate":"30000/1001"},{"codec_type":"audio","r_frame_rate":"0/0","avg_frame_rate":"0/0"}],"format":{"duration":"2.000000"}}"#;

    #[test]
    fn the_probe_answer_is_read() {
        let i = parse_probe(PROBE).unwrap();
        assert!((i.fps - 29.97).abs() < 0.001 && i.duration == 2.0 && i.has_audio);
        assert_eq!((i.width, i.height), (1920, 1080));
        for bad in [&b"nada"[..], br#"{"streams":[{"codec_type":"audio"}],"format":{"duration":"1"}}"#, br#"{"streams":[{"codec_type":"video","avg_frame_rate":"0/0","r_frame_rate":"0/0"}],"format":{"duration":"1"}}"#] {
            assert!(parse_probe(bad).is_err());
        }
    }

    #[test]
    fn only_local_video_files_are_accepted() {
        let ok = temp("rutas").join("a.MP4");
        assert!(check_source(&ok).is_ok());
        for bad in [r"\\servidor\recurso\a.mp4", "//servidor/a.mp4", r"\\?\UNC\servidor\a.mp4", "http://ejemplo.com/a.mp4", "a.mp4", "C:/videos/a.mkv", "C:/videos/lista.m3u8"] {
            assert!(check_source(Path::new(bad)).is_err(), "{bad}");
        }
        std::fs::write(&ok, b"x").unwrap();
        let base = ok.parent().unwrap();
        assert_eq!(resolve_source("C:/no/existe.mp4", Some("a.MP4"), Some(base)), Some(ok.clone()));
        assert_eq!(resolve_source("C:/no/existe.mp4", Some("../a.MP4"), Some(&base.join("x"))), None);
        assert_eq!(resolve_source("C:/no/existe.mp4", ok.to_str(), Some(base)), None, "rel no puede ser absoluta");
    }

    #[test]
    fn ffmpeg_only_reads_local_files_through_argument_lists() {
        let src = Path::new("C:/mis videos/toma 1.mp4");
        for args in [frames_args(src, Path::new("C:/cache/100%"), Some(24)), audio_args(src, Path::new("C:/cache/audio.wav"), 0.8)] {
            let a: Vec<String> = args.iter().map(|s| s.to_string_lossy().into_owned()).collect();
            let i = a.iter().position(|s| s == "-i").unwrap();
            assert_eq!(a[i - 4..i], ["-protocol_whitelist", "file", "-f", "mov"]);
            assert_eq!(a[i + 1], "file:C:/mis videos/toma 1.mp4");
        }
        let v = frames_args(src, Path::new("C:/cache/100%"), None);
        assert!(v.iter().any(|a| a == "passthrough") && v.last().unwrap().to_string_lossy().contains("100%%"));
        assert!(audio_args(src, Path::new("a.wav"), 0.8).iter().any(|a| a == "atempo=0.800000"));
        assert!(!audio_args(src, Path::new("a.wav"), 1.0).iter().any(|a| a == "-af"));
        assert_eq!(atempo_chain(0.2), "atempo=0.5,atempo=0.5,atempo=0.800000");
        assert_eq!(atempo_chain(5.0), "atempo=2.0,atempo=2.0,atempo=1.250000");
    }

    #[test]
    fn the_fingerprint_follows_the_content_and_the_way_it_is_extracted() {
        let d = temp("huella");
        let (a, b) = (d.join("a.mp4"), d.join("otro nombre.mov"));
        let mut data = vec![7u8; 3 << 20];
        std::fs::write(&a, &data).unwrap();
        std::fs::write(&b, &data).unwrap();
        let k = fingerprint(&a, false, 24.0, 24).unwrap();
        assert!(valid_key(&k));
        assert_eq!(k, fingerprint(&b, false, 24.0, 24).unwrap(), "no depende de la ruta");
        assert_ne!(k, fingerprint(&a, true, 24.0, 24).unwrap());
        assert_ne!(k, fingerprint(&a, false, 30.0, 30).unwrap());
        assert_ne!(fingerprint(&a, true, 30.0, 24).unwrap(), fingerprint(&a, true, 30.0, 12).unwrap(), "el sonido estirado es otro");
        *data.last_mut().unwrap() = 8;
        std::fs::write(&a, &data).unwrap();
        assert_ne!(k, fingerprint(&a, false, 24.0, 24).unwrap(), "cambia el final");
        for bad in ["", "..", "../0123456789abcdef0123456789ab", "0123456789abcdef0123456789abcde/", "g123456789abcdef0123456789abcdef"] {
            assert!(!valid_key(bad), "{bad}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn too_long_videos_and_a_full_cache_are_rejected() {
        let info = Info { duration: 10.0, fps: 30.0, width: 1920, height: 1080, has_audio: true };
        let root = Path::new("C:/cache");
        assert_eq!(check_limits(&info, 24.0, 0, root), Ok(240));
        assert!(check_limits(&Info { duration: 301.0, ..info }, 24.0, 0, root).unwrap_err().contains("demasiado largo"));
        assert!(check_limits(&Info { duration: 160.0, ..info }, 60.0, 0, root).unwrap_err().contains("demasiado largo"));
        let full = check_limits(&info, 24.0, MAX_CACHE_BYTES - 1000, root).unwrap_err();
        assert!(full.contains("No cabe") && full.contains("cache"), "{full}");
        assert!(check_limits(&info, 240.0, 0, root).is_err());
    }

    #[test]
    fn extraction_counts_frames_keeps_the_sound_in_step_and_is_done_once() {
        let Some((ff, fp)) = tools() else { return };
        let d = temp("extraer con espacios y acentos áéí");
        let root = d.join("caché");
        let src = d.join("toma uno.mp4");
        make_video(&ff, &src, 30, true);
        let info = probe(&fp, &src).unwrap();
        assert!((info.fps - 30.0).abs() < 1e-6 && info.has_audio && (info.duration - 2.0).abs() < 0.1);

        let p = Progress::default();
        let a = extract(&ff, &root, &src, &info, keep(24), &p).unwrap();
        assert_eq!((a.frames, a.audio, a.from_cache), (48, true, false));
        let per = extract(&ff, &root, &src, &info, Options { per_frame: true, base_fps: 24 }, &p).unwrap();
        assert_eq!(per.frames, 60);
        let secs = |k: &str| crate::audio::decode(&audio_path(&root, k)).unwrap().secs();
        assert!((secs(&a.key) - 2.0).abs() < 0.08, "conservar: {}", secs(&a.key));
        assert!((secs(&per.key) - 2.5).abs() < 0.08, "cuadro por cuadro, estirado: {}", secs(&per.key));
        let m = cached(&root, &a.key).unwrap();
        assert_eq!((m.width, m.height, m.files.len()), (320, 180, 49));

        // La segunda vez no lanza ffmpeg: uno que no existe no importa.
        let again = extract(&d.join("no_hay.exe"), &root, &src, &info, keep(24), &p).unwrap();
        assert!(again.from_cache && again.key == a.key);
        // Una caché incompleta se aparta y se vuelve a sacar.
        std::fs::remove_file(root.join(&a.key).join(frame_file(3))).unwrap();
        assert!(cached(&root, &a.key).is_none());
        assert!(!extract(&ff, &root, &src, &info, keep(24), &p).unwrap().from_cache);
        assert_eq!(std::fs::read_dir(root.join("_papelera")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_silent_video_has_no_sound_file() {
        let Some((ff, fp)) = tools() else { return };
        let d = temp("mudo");
        let src = d.join("mudo.mov");
        make_video(&ff, &src, 24, false);
        let info = probe(&fp, &src).unwrap();
        let a = extract(&ff, &d.join("c"), &src, &info, keep(24), &Progress::default()).unwrap();
        assert!(!info.has_audio && !a.audio && a.frames == 48 && !audio_path(&d.join("c"), &a.key).exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cancelling_or_failing_leaves_nothing_behind() {
        let Some((ff, fp)) = tools() else { return };
        let d = temp("cancelar");
        let root = d.join("c");
        let src = d.join("v.mp4");
        make_video(&ff, &src, 30, true);
        let info = probe(&fp, &src).unwrap();
        let p = Progress::default();
        p.cancel();
        assert!(extract(&ff, &root, &src, &info, keep(24), &p).unwrap_err().contains("cancelada"));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "ni carpetas .parcial");
        // Un archivo que no es un video (aunque se llame .mp4) no se abre.
        let fake = d.join("lista.mp4");
        std::fs::write(&fake, "#EXTM3U\n#EXTINF:1,\nhttp://ejemplo.invalid/a.ts\n").unwrap();
        assert!(probe(&fp, &fake).is_err());
        assert!(extract(&ff, &root, &fake, &info, keep(24), &Progress::default()).is_err());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn discarding_only_removes_what_an_extraction_writes() {
        let d = temp("limpiar");
        for n in ["f_000001.jpg", "audio.wav", "meta.json", "ajeno.txt"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        discard(&d);
        let left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["ajeno.txt"]);
        let _ = std::fs::remove_dir_all(d);
    }
}
