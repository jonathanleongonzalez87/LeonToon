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
pub const MAX_SIDE: u32 = 1920;
/// Lo que se espera a ffprobe antes de darlo por colgado.
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// Parte de la huella: cambiarla deja sin caché a los proyectos guardados.
const FORMAT: u32 = 1;
/// Versión de lo que se saca del video (2: el sonido conserva su desfase con la imagen). Va en la caché y no en la huella, así
/// los proyectos guardados encuentran su carpeta y la vuelven a preparar.
const EXTRACTION: u32 = 2;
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

/// El detalle técnico de un fallo va al registro de errores; a la persona se le dice en llano qué hacer.
fn log(detail: &str) {
    #[cfg(not(test))]
    crate::app::log_line(detail);
    #[cfg(test)]
    eprintln!("{detail}");
}

// ---------- El ffmpeg que indicó la persona ----------

#[cfg(not(test))]
fn chosen_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?).join("LeonToon").join("ffmpeg.txt"))
}

#[cfg(test)]
fn chosen_file() -> Option<PathBuf> {
    None
}

/// ¿Es un ffmpeg de este equipo? (El nombre empieza por «ffmpeg» y no está en la red.)
fn plausible_ffmpeg(p: &Path) -> bool {
    on_local_disk(p) && p.file_name().map_or(false, |n| n.to_string_lossy().to_ascii_lowercase().starts_with("ffmpeg")) && p.is_file()
}

/// El ffmpeg que la persona señaló a mano alguna vez.
pub fn chosen_ffmpeg() -> Option<PathBuf> {
    let text = std::fs::read_to_string(chosen_file()?).ok()?;
    Some(PathBuf::from(text.trim())).filter(|p| plausible_ffmpeg(p))
}

pub fn remember_ffmpeg(ffmpeg: &Path) {
    if let (true, Some(file)) = (plausible_ffmpeg(ffmpeg), chosen_file()) {
        let done = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, ffmpeg.to_string_lossy().as_bytes()));
        if let Err(e) = done {
            log(&format!("No se pudo recordar dónde está ffmpeg: {e}"));
        }
    }
}

// ---------- Rutas ----------

/// ¿La ruta es de una unidad de este equipo? Se mira por componentes: `//servidor`, `\\servidor` y sus mezclas (`\/`, `/\`) son
/// la misma ruta de red para Windows.
pub fn on_local_disk(path: &Path) -> bool {
    if path.to_string_lossy().contains("://") {
        return false;
    }
    #[cfg(windows)]
    {
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_))) && path.has_root()
    }
    #[cfg(not(windows))]
    {
        path.is_absolute() && !path.to_string_lossy().starts_with("//")
    }
}

/// ¿Se puede mirar esa ruta escrita en un proyecto sin conectar con un equipo ajeno? Las locales siempre; las de red, solo
/// si están en el mismo recurso que el propio proyecto (abrirlo ya conectó con él).
pub fn safe_to_probe(path: &Path, base: Option<&Path>) -> bool {
    let prefix = |p: &Path| match p.components().next() {
        Some(Component::Prefix(x)) => Some(x.as_os_str().to_ascii_lowercase()),
        _ => None,
    };
    on_local_disk(path) || (!path.to_string_lossy().contains("://") && path.is_absolute() && base.map_or(false, |b| prefix(path).is_some() && prefix(path) == prefix(b)))
}

/// Comprueba la ruta de un video antes de tocarla: un archivo local (ni red ni direcciones), completo y de una extensión admitida.
/// No mira si existe: así una ruta de red en un proyecto ajeno no llega a provocar una conexión.
pub fn check_source(path: &Path) -> Result<(), String> {
    if !on_local_disk(path) {
        return Err("Solo se importan videos guardados en una unidad de este equipo (no en la red)".into());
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
    /// Segundos desde el comienzo del archivo hasta el primer cuadro (la imagen puede empezar después que el sonido).
    pub video_start: f64,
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
    let start = |x: &serde_json::Value| x["start_time"].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|t| t.is_finite());
    let video_start = (start(video).unwrap_or(0.0) - start(&v["format"]).unwrap_or(0.0)).clamp(0.0, MAX_SECS);
    Ok(Info { duration, fps, width: side("width"), height: side("height"), has_audio: streams.iter().any(|s| s["codec_type"] == "audio"), video_start })
}

/// Sin ventana de consola (0x0800_0000) y con prioridad por debajo de lo normal (0x4000), para que los demás programas
/// sigan respondiendo mientras ffmpeg trabaja.
#[cfg(windows)]
pub const FFMPEG_FLAGS: u32 = 0x0800_0000 | 0x0000_4000;

fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(FFMPEG_FLAGS);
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
    let mut cmd = command(ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_entries", "format=duration,start_time:stream=codec_type,start_time,avg_frame_rate,r_frame_rate,width,height"]).args(input_args(src));
    let (ok, out) = output_within(cmd, PROBE_TIMEOUT).map_err(|e| {
        log(&format!("ffprobe {}: {e}", src.display()));
        "No se pudo leer el video: comprueba que ffmpeg está bien instalado («winget install Gyan.FFmpeg») y que el archivo se abre".to_string()
    })?;
    if !ok {
        log(&format!("ffprobe no pudo con {}", src.display()));
        return Err("No se pudo leer el video. ¿Es un MP4 o MOV de verdad y está completo?".into());
    }
    parse_probe(&out)
}

/// La salida de un programa corto; si no termina a tiempo, se mata.
fn output_within(mut cmd: Command, limit: std::time::Duration) -> Result<(bool, Vec<u8>), String> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().ok_or("sin salida")?;
    std::thread::scope(|s| {
        let reader = s.spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut out).take(1 << 20).read_to_end(&mut buf);
            buf
        });
        let started = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st.success()),
                Ok(None) if started.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(10)),
                other => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(match other {
                        Err(e) => e.to_string(),
                        _ => "tardó demasiado".to_string(),
                    });
                }
            }
        };
        let buf = reader.join().unwrap_or_default();
        status.map(|ok| (ok, buf))
    })
}

// ---------- ffmpeg ----------

/// El filtro que cambia la velocidad del sonido sin cambiar el tono. Cada paso de `atempo` admite de 0,5 a 2 sin saltarse muestras.
pub fn atempo_chain(mut tempo: f64) -> Option<String> {
    // Un valor imposible (un proyecto dañado) no llega al bucle: con 0 no terminaría nunca.
    if !tempo.is_finite() || tempo <= 0.0 {
        return None;
    }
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
    Some(parts.join(","))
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

/// El sonido como WAV estéreo de 48 kHz, estirado o encogido si `tempo` no es 1. El WAV empieza en el segundo `from` del archivo:
/// lo que suene antes se recorta y, si el sonido empieza después, se rellena con silencio.
pub fn audio_args(src: &Path, out: &Path, tempo: f64, from: f64) -> Option<Vec<OsString>> {
    let mut filter = format!("aresample=48000:async=1:first_pts={}", (from * 48_000.0).round() as i64);
    let stretch = atempo_chain(tempo)?;
    if (tempo - 1.0).abs() > 1e-6 {
        filter = format!("{filter},{stretch}");
    }
    let mut a: Vec<OsString> = ["-nostdin", "-v", "error"].map(OsString::from).to_vec();
    a.extend(input_args(src));
    a.extend(["-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le"].map(OsString::from));
    a.extend([OsString::from("-af"), filter.into()]);
    a.extend(["-t", &(MAX_SECS / tempo.min(1.0)).ceil().to_string(), "-progress", "pipe:1"].map(OsString::from));
    a.push(out.into());
    Some(a)
}

/// Lanza ffmpeg, informa del avance (`frame=N` de `-progress`) y lo mata si se cancela.
fn run_ffmpeg(ffmpeg: &Path, args: Vec<OsString>, progress: &Progress, on_frame: impl Fn(u32) + Send) -> Result<(), String> {
    let mut child = command(ffmpeg).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| {
        log(&format!("ffmpeg no arrancó: {e}"));
        "No se pudo abrir ffmpeg. Reinstálalo con «winget install Gyan.FFmpeg»".to_string()
    })?;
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
                    log(&format!("Se perdió ffmpeg: {e}"));
                    return Err("ffmpeg dejó de responder: vuelve a intentarlo".to_string());
                }
            }
        }
    })?;
    if !status.success() {
        let t = tail.lock().map(|t| t.clone()).unwrap_or_default();
        log(&format!("ffmpeg falló: {}", t.trim()));
        return Err("No se pudo sacar el video: puede estar dañado o usar un formato que no se admite. Prueba a guardarlo otra vez como MP4 (H.264)".into());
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
    let complete = meta.version == EXTRACTION && meta.frames > 0 && meta.files.iter().all(|(n, size)| std::fs::metadata(dir.join(n)).map_or(false, |m| m.len() == *size));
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
    let io = |e: std::io::Error| {
        log(&format!("No se pudo leer el video: {e}"));
        "No se pudo leer el archivo del video: comprueba que sigue ahí y que no lo está usando otro programa".to_string()
    };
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

/// Por qué no se puede importar un video de una forma.
#[derive(Clone, Debug, PartialEq)]
pub enum Blocked {
    Video(String),
    Full { used: u64, need: u64 },
}

impl Blocked {
    pub fn text(&self) -> String {
        match self {
            Blocked::Video(t) => t.clone(),
            Blocked::Full { used, need } => {
                let gb = |b: u64| format!("{:.1}", b as f64 / (1u64 << 30) as f64).replace('.', ",");
                format!("No cabe en la caché de video: ocupa {} GB de 5 GB y este video necesita unos {} GB. Libera espacio con «Vaciar caché de video…» (menú Archivo) y vuelve a importar", gb(*used), gb(*need))
            }
        }
    }
}

fn minutes(secs: f64) -> String {
    let s = secs.round() as u64;
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min {:02} s", s / 60, s % 60)
    }
}

fn check_limits(info: &Info, rate: f32, used: u64) -> Result<u32, Blocked> {
    if !(1.0..=120.0).contains(&rate) {
        return Err(Blocked::Video(format!("El video va a {rate:.0} cuadros por segundo y cuadro por cuadro admite hasta 120")));
    }
    let (frames, bytes) = estimate(info, rate);
    if info.duration > MAX_SECS {
        return Err(Blocked::Video(format!("El video dura {} y el máximo es 5 min. Recórtalo y vuelve a importarlo", minutes(info.duration))));
    }
    if frames > MAX_FRAMES {
        return Err(Blocked::Video(format!("El video dura {}: así serían {frames} cuadros y el máximo es {MAX_FRAMES}. Recórtalo y vuelve a importarlo", minutes(info.duration))));
    }
    if used + bytes > MAX_CACHE_BYTES {
        return Err(Blocked::Full { used, need: bytes });
    }
    Ok(frames)
}

/// Qué impide importar el video de cada forma: conservando la duración y cuadro por cuadro. Se mira antes de preguntar.
pub fn check_import(info: &Info, base_fps: u32, root: &Path) -> [Option<Blocked>; 2] {
    let used = cache_size(root).0;
    [false, true].map(|per_frame| check_limits(info, Options { per_frame, base_fps }.rate(info), used).err())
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

fn cache_error(e: std::io::Error) -> String {
    log(&format!("Caché de video: {e}"));
    "No se pudo escribir en la caché de video: comprueba que hay espacio libre en el disco".to_string()
}

/// Deja los cuadros y el sonido del video en la caché. Se extrae en una carpeta `.parcial` que solo pasa a ser la buena al
/// terminar: cancelar o fallar no deja nada a medias.
pub fn extract(ffmpeg: &Path, root: &Path, src: &Path, info: &Info, opt: Options, progress: &Progress) -> Result<Extracted, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    check_source(src)?;
    if !(1..=120).contains(&opt.base_fps) {
        return Err("Los cuadros por segundo del proyecto no sirven para importar video".into());
    }
    let rate = opt.rate(info);
    let key = fingerprint(src, opt.per_frame, rate, opt.base_fps)?;
    if let Some(m) = cached(root, &key) {
        progress.set(1.0);
        return Ok(Extracted { key, frames: m.frames, audio: m.audio, from_cache: true });
    }
    let expected = check_limits(info, rate, cache_size(root).0).map_err(|b| b.text())?;
    let part = root.join(format!("{key}.{}-{}.parcial", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root).and_then(|()| std::fs::create_dir(&part)).map_err(cache_error)?;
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
        // Cuadro por cuadro, la línea de tiempo empieza en el primer cuadro; conservando la duración, en el comienzo del archivo
        // (si la imagen tarda, su primer cuadro se repite).
        let from = if opt.per_frame { info.video_start } else { 0.0 };
        let args = audio_args(src, &dir.join(AUDIO), tempo, from).ok_or("No se puede ajustar la velocidad del sonido de este video")?;
        run_ffmpeg(ffmpeg, args, progress, |_| {})?;
        files.push((AUDIO.into(), std::fs::metadata(dir.join(AUDIO)).map_err(|_| "No se pudo sacar el sonido del video")?.len()));
    }
    let (width, height) = image::image_dimensions(dir.join(frame_file(0))).map_err(|e| cache_error(std::io::Error::other(e)))?;
    let meta = Meta { version: EXTRACTION, frames, width, height, audio: info.has_audio, files };
    std::fs::write(dir.join(META), serde_json::to_vec(&meta).map_err(|e| e.to_string())?).map_err(cache_error)?;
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
        let bin = trash_day(root, std::time::SystemTime::now())?;
        log(&format!("Caché de video: {key} incompleta, a la papelera"));
        let stamp = nanos(std::time::SystemTime::now());
        std::fs::rename(&dest, bin.join(format!("{key}-{stamp}"))).map_err(cache_error)?;
    }
    std::fs::rename(part, &dest).map_err(cache_error)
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

// ---------- Vaciar la caché ----------

const TRASH: &str = "_papelera";
/// Días que pasa algo en la papelera antes de borrarse de verdad.
const TRASH_DAYS: i64 = 7;
/// Una extracción a medias más reciente que esto puede ser la de otra ventana del programa que sigue trabajando.
const PARTIAL_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// Con más carpetas por borrar que estas, algo raro pasa: no se borra nada.
const PURGE_BRAKE: usize = 500;

/// Una carpeta de la caché que se puede vaciar.
#[derive(Clone, Debug, PartialEq)]
pub struct Unused {
    pub folder: String,
    pub bytes: u64,
    /// Lo que se le puede decir a la persona de ese video.
    pub label: String,
}

/// ¿El nombre es de los que pone la app? La huella sola, `<huella>.<proceso>-<n>.parcial` (a medias) o, ya en la papelera,
/// `<huella>-<marca de tiempo>`.
fn own_folder(name: &str) -> Option<&str> {
    let (key, rest) = (name.get(..32)?, name.get(32..)?);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let partial = rest.strip_prefix('.').and_then(|r| r.strip_suffix(".parcial")).and_then(|r| r.split_once('-')).map_or(false, |(a, b)| digits(a) && digits(b));
    (valid_key(key) && (rest.is_empty() || partial || rest.strip_prefix('-').map_or(false, digits))).then_some(key)
}

fn own_file(name: &str) -> bool {
    let frame = name.strip_prefix("f_").and_then(|n| n.strip_suffix(".jpg")).map_or(false, |n| n.len() == 6 && n.bytes().all(|b| b.is_ascii_digit()));
    frame || name == AUDIO || name == META
}

/// Lo que hay en una carpeta que creó la app: sus archivos, lo que ocupan y su anotación (si terminó). `None` si es un enlace,
/// está fuera de `parent` o tiene algo que la app no escribió: entonces no se toca.
fn inspect(parent: &Path, name: &str) -> Option<(Vec<PathBuf>, u64, Option<Meta>)> {
    own_folder(name)?;
    let dir = parent.join(name);
    let kind = std::fs::symlink_metadata(&dir).ok()?.file_type();
    if !kind.is_dir() || kind.is_symlink() || std::fs::canonicalize(&dir).ok()?.parent()? != std::fs::canonicalize(parent).ok()? {
        return None;
    }
    let meta: Option<Meta> = std::fs::read(dir.join(META)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let listed: Option<std::collections::HashSet<&str>> = meta.as_ref().map(|m| m.files.iter().map(|f| f.0.as_str()).collect());
    let (mut files, mut bytes) = (Vec::new(), 0);
    for e in std::fs::read_dir(&dir).ok()? {
        let e = e.ok()?;
        let file = e.file_name().into_string().ok()?;
        let info = std::fs::symlink_metadata(e.path()).ok()?;
        let registered = listed.as_ref().map_or(true, |l| file == META || l.contains(file.as_str()));
        if !info.file_type().is_file() || !own_file(&file) || !registered {
            return None;
        }
        bytes += info.len();
        files.push(e.path());
    }
    Some((files, bytes, meta))
}

/// Lo que se puede vaciar de la caché: videos terminados que no están en `keep` y restos viejos de extracciones a medias.
fn unused_folder(root: &Path, name: &str, keep: &std::collections::HashSet<String>) -> Option<Unused> {
    let key = own_folder(name)?;
    let (_, bytes, meta) = inspect(root, name)?;
    let partial = name.ends_with(".parcial");
    let label = if partial {
        let age = std::fs::metadata(root.join(name)).ok()?.modified().ok()?.elapsed().ok()?;
        if age < PARTIAL_AGE {
            return None;
        }
        "Restos de una importación que no terminó".to_string()
    } else {
        // Sin anotación válida no consta que la carpeta sea de la app.
        let m = meta.filter(|_| name == key && !keep.contains(key))?;
        format!("Video de {}×{}, {} cuadros{}", m.width, m.height, m.frames, if m.audio { ", con sonido" } else { "" })
    };
    Some(Unused { folder: name.to_string(), bytes, label })
}

/// La lista de lo que «Vaciar caché» movería, sin mover nada.
pub fn unused(root: &Path, keep: &std::collections::HashSet<String>) -> Vec<Unused> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<Unused> = rd.flatten().filter_map(|e| unused_folder(root, e.file_name().to_str()?, keep)).collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.folder.cmp(&b.folder)));
    out
}

/// Mueve a la papelera de la caché lo que se mostró, volviendo a comprobar cada carpeta. Devuelve cuántas y cuánto ocupaban.
pub fn move_to_trash(root: &Path, shown: &[Unused], keep: &std::collections::HashSet<String>, now: std::time::SystemTime) -> Result<(usize, u64), String> {
    let bin = trash_day(root, now)?;
    let (mut count, mut bytes) = (0, 0);
    for item in shown {
        let Some(u) = unused_folder(root, &item.folder, keep) else { continue };
        let dest = bin.join(&u.folder);
        // Un resto anterior con el mismo nombre no se pisa.
        let dest = if std::fs::symlink_metadata(&dest).is_ok() { bin.join(format!("{}-{}", own_folder(&u.folder).unwrap_or_default(), nanos(now))) } else { dest };
        match std::fs::rename(root.join(&u.folder), &dest) {
            Ok(()) => {
                log(&format!("Caché de video: {} a la papelera ({} bytes)", u.folder, u.bytes));
                (count, bytes) = (count + 1, bytes + u.bytes);
            }
            Err(e) => log(&format!("Caché de video: no se pudo mover {}: {e}", u.folder)),
        }
    }
    Ok((count, bytes))
}

fn nanos(t: std::time::SystemTime) -> u128 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// La carpeta de la papelera del día, creándola. La papelera no puede ser un enlace a otro sitio.
fn trash_day(root: &Path, now: std::time::SystemTime) -> Result<PathBuf, String> {
    let bin = root.join(TRASH);
    if std::fs::symlink_metadata(&bin).map_or(false, |m| !m.file_type().is_dir()) {
        return Err("La papelera de la caché no es una carpeta: revísala y vuelve a intentarlo".into());
    }
    let day = bin.join(date_name(days(now)));
    std::fs::create_dir_all(&day).map_err(cache_error)?;
    Ok(day)
}

fn days(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

/// `AAAA-MM-DD` del día `z` contado desde 1970 (calendario gregoriano).
fn date_name(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// Borra de verdad lo que lleva una semana en la papelera, con las mismas comprobaciones. Lo que se sacó de ella o no es de la
/// app se queda.
pub fn purge_trash(root: &Path, now: std::time::SystemTime) -> usize {
    let bin = root.join(TRASH);
    if !std::fs::symlink_metadata(&bin).map_or(false, |m| m.file_type().is_dir()) {
        return 0;
    }
    let today = days(now);
    // Solo las carpetas con nombre de fecha, y de hace al menos una semana.
    let old: Vec<PathBuf> = (TRASH_DAYS..TRASH_DAYS + 730)
        .map(|ago| bin.join(date_name(today - ago)))
        .filter(|d| std::fs::symlink_metadata(d).map_or(false, |m| m.file_type().is_dir()))
        .collect();
    let found: Vec<(PathBuf, String)> = old
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(move |e| Some((d.clone(), e.file_name().into_string().ok()?))))
        .collect();
    if found.len() > PURGE_BRAKE {
        log(&format!("Caché de video: hay {} carpetas en la papelera, demasiadas; no se borra nada", found.len()));
        return 0;
    }
    let mut gone = 0;
    for (day, name) in found {
        let Some((files, bytes, _)) = inspect(&day, &name) else { continue };
        for f in files {
            let _ = std::fs::remove_file(f);
        }
        if std::fs::remove_dir(day.join(&name)).is_ok() {
            log(&format!("Caché de video: {name} borrado de la papelera ({bytes} bytes)"));
            gone += 1;
        }
    }
    for day in old {
        let _ = std::fs::remove_dir(day); // solo si quedó vacía
    }
    gone
}

/// Lo que ocupan los videos en uso o por vaciar, y lo que espera en la papelera.
pub fn cache_size(root: &Path) -> (u64, u64) {
    let trash = used_bytes(&root.join(TRASH));
    (used_bytes(root).saturating_sub(trash), trash)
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
        // Windows toma cualquier mezcla de barras como ruta de red.
        for bad in [r"\/servidor\recurso\a.mp4", r"/\servidor\recurso\a.mp4", r"\\?\C:\videos\a.mp4", r"\\.\C:\videos\a.mp4", "C:a.mp4", r"\videos\a.mp4", r"\\servidor\recurso\a.mp4", "//servidor/a.mp4", r"\\?\UNC\servidor\a.mp4", "http://ejemplo.com/a.mp4", "a.mp4", "C:/videos/a.mkv", "C:/videos/lista.m3u8"] {
            assert!(check_source(Path::new(bad)).is_err(), "{bad}");
        }
        let share = Path::new(r"\\nas\obra");
        for (p, base, safe) in [(r"\\nas\obra\v.wav", Some(share), true), (r"\\otro\obra\v.wav", Some(share), false), (r"\/nas\obra\v.wav", None, false), (r"C:\v.wav", None, true)] {
            assert_eq!(safe_to_probe(Path::new(p), base), safe || !cfg!(windows) && p.starts_with('C'), "{p}");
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
        for args in [frames_args(src, Path::new("C:/cache/100%"), Some(24)), audio_args(src, Path::new("C:/cache/audio.wav"), 0.8, 0.0).unwrap()] {
            let a: Vec<String> = args.iter().map(|s| s.to_string_lossy().into_owned()).collect();
            let i = a.iter().position(|s| s == "-i").unwrap();
            assert_eq!(a[i - 4..i], ["-protocol_whitelist", "file", "-f", "mov"]);
            assert_eq!(a[i + 1], "file:C:/mis videos/toma 1.mp4");
        }
        let v = frames_args(src, Path::new("C:/cache/100%"), None);
        assert!(v.iter().any(|a| a == "passthrough") && v.last().unwrap().to_string_lossy().contains("100%%"));
        assert!(audio_args(src, Path::new("a.wav"), 0.8, 0.5).unwrap().iter().any(|a| a == "aresample=48000:async=1:first_pts=24000,atempo=0.800000"));
        assert!(audio_args(src, Path::new("a.wav"), 1.0, 0.0).unwrap().iter().any(|a| a == "aresample=48000:async=1:first_pts=0"));
        assert_eq!(atempo_chain(0.2).unwrap(), "atempo=0.5,atempo=0.5,atempo=0.800000");
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(atempo_chain(bad).is_none() && audio_args(src, Path::new("a.wav"), bad, 0.0).is_none(), "{bad}");
        }
        assert_eq!(atempo_chain(5.0).unwrap(), "atempo=2.0,atempo=2.0,atempo=1.250000");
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
        let info = Info { duration: 10.0, fps: 30.0, width: 1920, height: 1080, has_audio: true, video_start: 0.0 };
        assert_eq!(check_limits(&info, 24.0, 0), Ok(240));
        assert!(check_limits(&Info { duration: 370.0, ..info }, 24.0, 0).unwrap_err().text().contains("dura 6 min 10 s y el máximo es 5 min"));
        assert!(check_limits(&Info { duration: 160.0, ..info }, 60.0, 0).unwrap_err().text().contains("9600 cuadros"));
        let full = check_limits(&info, 24.0, MAX_CACHE_BYTES - 1000).unwrap_err();
        assert!(matches!(full, Blocked::Full { .. }) && full.text().contains("5 GB"), "{full:?}");
        assert!(check_limits(&info, 240.0, 0).is_err());
        // Se mira cada forma por separado: aquí solo cabe conservando la duración.
        let [keep, per] = check_import(&Info { duration: 160.0, fps: 60.0, ..info }, 24, Path::new("C:/no/existe"));
        assert!(keep.is_none() && per.is_some());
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

    /// Segundo en el que empieza a sonar un WAV de 16 bits estéreo a 48 kHz.
    fn first_sound(wav: &Path) -> f64 {
        let b = std::fs::read(wav).unwrap();
        let data = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let at = b[data..].chunks_exact(4).position(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 500).expect("sin sonido");
        at as f64 / 48_000.0
    }

    /// Video de 2 s a 30 fps y tono de 2 s, con la imagen o el sonido empezando más tarde.
    fn make_offset_video(ffmpeg: &Path, out: &Path, video_at: &str, audio_at: &str) {
        let mut c = command(ffmpeg);
        c.args(["-y", "-v", "error", "-itsoffset", video_at, "-f", "lavfi", "-i", "color=c=red:s=320x180:r=30:d=2"]);
        c.args(["-itsoffset", audio_at, "-f", "lavfi", "-i", "sine=f=440:r=44100:d=2"]);
        c.args(["-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]).arg(out);
        assert!(c.status().unwrap().success(), "no se pudo crear el video de prueba");
    }

    #[test]
    fn the_sound_keeps_its_delay_from_the_picture() {
        let Some((ff, fp)) = tools() else { return };
        let d = temp("desfase");
        let root = d.join("c");
        let per = Options { per_frame: true, base_fps: 24 };
        // Devuelve cuándo empieza a sonar y cuánto dura el sonido extraído.
        let at = |name: &str, video_at: &str, audio_at: &str, opt: Options| {
            let src = d.join(name);
            if !src.exists() {
                make_offset_video(&ff, &src, video_at, audio_at);
            }
            let info = probe(&fp, &src).unwrap();
            let done = extract(&ff, &root, &src, &info, opt, &Progress::default()).unwrap();
            let wav = audio_path(&root, &done.key);
            (first_sound(&wav), crate::audio::decode(&wav).unwrap().secs() as f64)
        };
        // El sonido empieza 0,977 s después que la imagen; cuadro por cuadro (30 en 24) el desfase se estira con ella.
        let (s, _) = at("tarde.mp4", "0", "0.977", keep(24));
        assert!((s - 0.977).abs() < 0.04, "conservar: {s}");
        let (s, _) = at("tarde.mp4", "0", "0.977", per);
        assert!((s - 0.977 * 1.25).abs() < 0.06, "cuadro por cuadro: {s}");
        // La imagen empieza 0,5 s después: conservando la duración se ve desde 0 (primer cuadro quieto) y el sonido no cambia;
        // cuadro por cuadro el primer cuadro es el de 0,5 s, así que el sonido anterior se recorta.
        let (s, len) = at("imagen.mp4", "0.5", "0", keep(24));
        assert!(s < 0.05 && (len - 2.0).abs() < 0.08, "conservar: {s} {len}");
        let (s, len) = at("imagen.mp4", "0.5", "0", per);
        assert!(s < 0.05 && (len - 1.5 * 1.25).abs() < 0.08, "cuadro por cuadro: {s} {len}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_cache_from_an_older_extraction_is_done_again_under_the_same_key() {
        let Some((ff, fp)) = tools() else { return };
        let d = temp("version vieja");
        let root = d.join("c");
        let src = d.join("v.mp4");
        make_video(&ff, &src, 24, true);
        let info = probe(&fp, &src).unwrap();
        let first = extract(&ff, &root, &src, &info, keep(24), &Progress::default()).unwrap();
        let folder = root.join(&first.key);
        let meta = folder.join(META);
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&meta).unwrap()).unwrap();
        json["version"] = 1.into();
        std::fs::write(&meta, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(cached(&root, &first.key).is_none());
        let again = extract(&ff, &root, &src, &info, keep(24), &Progress::default()).unwrap();
        assert!(!again.from_cache && again.key == first.key);
        let _ = std::fs::remove_dir_all(d);
    }

    /// Una carpeta de caché como las que deja una extracción.
    fn fake_cache(root: &Path, key: &str) -> PathBuf {
        let dir = root.join(key);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(frame_file(0)), [1; 100]).unwrap();
        let meta = Meta { version: 1, frames: 1, width: 320, height: 180, audio: false, files: vec![(frame_file(0), 100)] };
        std::fs::write(dir.join(META), serde_json::to_vec(&meta).unwrap()).unwrap();
        dir
    }

    #[test]
    fn emptying_the_cache_only_moves_what_the_app_made_and_nothing_uses() {
        let d = temp("vaciar");
        let root = d.join("video");
        let key = |c: char| c.to_string().repeat(32);
        for c in ['a', 'b', 'c', 'd'] {
            fake_cache(&root, &key(c));
        }
        // La «b» la usa el proyecto; la «c» tiene un archivo ajeno; la «d», una carpeta dentro.
        std::fs::write(root.join(key('c')).join("foto de las vacaciones.jpg"), b"x").unwrap();
        std::fs::create_dir(root.join(key('d')).join("otra")).unwrap();
        // Ajenos en la raíz, una carpeta con nombre de huella sin anotación y unos restos recientes.
        std::fs::write(root.join("apuntes.txt"), b"x").unwrap();
        std::fs::create_dir_all(root.join("mis cosas")).unwrap();
        std::fs::create_dir_all(root.join(key('e'))).unwrap();
        std::fs::create_dir_all(root.join(format!("{}.12-0.parcial", key('f')))).unwrap();
        let keep = std::collections::HashSet::from([key('b')]);
        let shown = unused(&root, &keep);
        assert_eq!(shown.iter().map(|u| u.folder.clone()).collect::<Vec<_>>(), vec![key('a')]);
        assert!(shown[0].label.contains("320×180") && shown[0].bytes > 100);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 8, "mirar no mueve nada");

        let now = std::time::SystemTime::now();
        assert_eq!(move_to_trash(&root, &shown, &keep, now).unwrap(), (1, shown[0].bytes));
        let day = root.join("_papelera").join(date_name(days(now)));
        assert!(!root.join(key('a')).exists() && day.join(key('a')).join(frame_file(0)).is_file());
        assert!(root.join(key('b')).exists() && root.join(key('c')).exists() && root.join("apuntes.txt").is_file());
        assert_eq!(cache_size(&root).1, shown[0].bytes);
        // Si entre mirar y confirmar la carpeta pasó a usarse, no se mueve.
        fake_cache(&root, &key('a'));
        let shown = unused(&root, &keep);
        assert_eq!(move_to_trash(&root, &shown, &std::collections::HashSet::from([key('a'), key('b')]), now).unwrap(), (0, 0));

        // A los seis días sigue ahí; a los siete se borra, salvo lo que tenga algo ajeno.
        let later = |n: u64| now + std::time::Duration::from_secs(n * 86_400);
        assert_eq!(purge_trash(&root, later(6)), 0);
        fake_cache(&day, &key('9'));
        std::fs::write(day.join(key('9')).join("rescatado.txt"), b"x").unwrap();
        assert_eq!(purge_trash(&root, later(7)), 1);
        assert!(!day.join(key('a')).exists() && day.join(key('9')).join("rescatado.txt").is_file());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn dates_and_folder_names_of_the_bin() {
        assert_eq!((date_name(0), date_name(20_812), date_name(19_782)), ("1970-01-01".into(), "2026-12-25".into(), "2024-02-29".into()));
        let k = "a".repeat(32);
        for ok in [k.clone(), format!("{k}.4-0.parcial"), format!("{k}-123")] {
            assert_eq!(own_folder(&ok), Some(k.as_str()), "{ok}");
        }
        for bad in [format!("{k}.parcial"), format!("{k}x"), "_papelera".into(), "a".repeat(31)] {
            assert_eq!(own_folder(&bad), None, "{bad}");
        }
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
