//! Las copias automáticas en disco. Cada ventana escribe la suya (`autosave_<id>.ltoon`) y mantiene bloqueado su
//! `sesion_<id>.lock`: el sistema suelta el bloqueo cuando el proceso termina, y así se distingue una ventana abierta de
//! una que se cerró. Las copias de sesiones anteriores no se pisan: pasan a `copias/` con su fecha. Se guardan las
//! últimas [`KEEP`]; las demás van a `copias/_papelera/<fecha>/` y se borran [`TRASH_DAYS`] días después. Solo se toca
//! lo anotado en `copias/registro.json` y que siga igual que cuando se anotó.

use super::safety::{log_line, stamp_of};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Cuántas copias de sesiones anteriores se conservan.
pub(super) const KEEP: usize = 10;
/// Si de golpe hay más candidatas que esto, no se toca ninguna.
const MAX_MOVES: usize = 10;
const MAX_PURGES: usize = 100;
const TRASH_DAYS: u64 = 30;

const COPIES: &str = "copias";
const TRASH: &str = "_papelera";
const REGISTER: &str = "registro.json";

/// La copia y el bloqueo de esta ventana.
pub(super) struct Session {
    pub autosave: PathBuf,
    lock: PathBuf,
    held: File,
}

impl Session {
    /// Crea el bloqueo de una ventana nueva, con un nombre que no use nadie más.
    pub fn open(dir: &Path) -> Option<Session> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(dir).ok()?;
        for _ in 0..1000 {
            let id = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let autosave = dir.join(format!("autosave_{id}.ltoon"));
            if autosave.exists() {
                continue;
            }
            let lock = dir.join(format!("sesion_{id}.lock"));
            match File::options().write(true).create_new(true).open(&lock) {
                Ok(mut held) => {
                    if let Err(e) = held.try_lock() {
                        log_line(&format!("No se pudo bloquear {}: {e}", lock.display()));
                    }
                    let _ = write!(held, "{}", std::process::id());
                    return Some(Session { autosave, lock, held });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            }
        }
        None
    }

    /// Cierre normal: se quita el bloqueo (la copia se queda).
    pub fn close(self) {
        drop(self.held);
        let _ = fs::remove_file(self.lock);
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Guarda con su fecha las copias de las ventanas que ya no están (también la de la versión 0.8.0, que se llamaba
/// `autosave.ltoon`). Devuelve la más reciente de una sesión que no se cerró bien.
pub(super) fn collect(dir: &Path) -> Option<PathBuf> {
    let mut pairs = BTreeSet::from([("sesion.lock".to_string(), "autosave.ltoon".to_string())]);
    for e in fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let id = name
            .strip_prefix("autosave_")
            .and_then(|n| n.strip_suffix(".ltoon"))
            .or_else(|| name.strip_prefix("sesion_").and_then(|n| n.strip_suffix(".lock")));
        if let Some(id) = id {
            pairs.insert((format!("sesion_{id}.lock"), format!("autosave_{id}.ltoon")));
        }
    }
    let mut crashed: Option<(SystemTime, PathBuf)> = None;
    for (lock, auto) in pairs {
        let (lock, auto) = (dir.join(lock), dir.join(auto));
        let locked_at = mtime(&lock);
        // Con el bloqueo cogido por otro proceso, esa ventana sigue abierta: no se toca nada suyo.
        let held = match locked_at {
            Some(_) => match File::options().write(true).open(&lock) {
                Ok(f) if f.try_lock().is_ok() => Some(f),
                _ => continue,
            },
            None => None,
        };
        if let Some(saved_at) = mtime(&auto) {
            let kept = keep(dir, &auto, saved_at);
            // La copia se hizo durante una sesión que no llegó a cerrarse bien.
            if locked_at.is_some_and(|l| saved_at >= l) {
                log_line("La sesión anterior no se cerró correctamente");
                let path = kept.clone().unwrap_or_else(|| auto.clone());
                if path.exists() && crashed.as_ref().map_or(true, |c| saved_at > c.0) {
                    crashed = Some((saved_at, path));
                }
            }
            if kept.is_none() {
                continue;
            }
        }
        drop(held);
        if locked_at.is_some() {
            let _ = fs::remove_file(&lock);
        }
    }
    crashed.map(|c| c.1)
}

/// Pasa una copia a `copias/` con la fecha en que se hizo, sin pisar ninguna.
fn keep(dir: &Path, auto: &Path, saved_at: SystemTime) -> Option<PathBuf> {
    let copies = dir.join(COPIES);
    fs::create_dir_all(&copies).ok()?;
    let date = stamp_of(secs(saved_at));
    let name = std::iter::once(format!("copia_{date}.ltoon"))
        .chain((2..1000).map(|n| format!("copia_{date}_{n}.ltoon")))
        .find(|n| !copies.join(n).exists())?;
    let dest = copies.join(&name);
    fs::rename(auto, &dest).ok()?;
    if let Some(mut reg) = Register::load(&copies) {
        let len = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        reg.copies.retain(|e| e.name != name);
        reg.copies.push(Entry { name, len });
        reg.save(&copies);
    }
    Some(dest)
}

/// La copia más reciente de una sesión anterior.
pub(super) fn latest(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir.join(COPIES))
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()) && is_copy_name(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .max()
}

fn is_copy_name(n: &str) -> bool {
    n.starts_with("copia_") && n.ends_with(".ltoon") && !n.contains(['/', '\\'])
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    name: String,
    len: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Trashed {
    /// Carpeta de la papelera (la fecha en que se movió).
    folder: String,
    name: String,
    len: u64,
    /// Día (desde 1970) en que se movió.
    day: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Register {
    copies: Vec<Entry>,
    trash: Vec<Trashed>,
}

impl Register {
    /// `None` si el registro existe pero no se puede leer: entonces no se toca ni se reescribe nada.
    fn load(copies: &Path) -> Option<Register> {
        match fs::read(copies.join(REGISTER)) {
            Ok(b) => serde_json::from_slice(&b).ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Register::default()),
            Err(_) => None,
        }
    }

    fn save(&self, copies: &Path) {
        let tmp = copies.join("registro.tmp");
        let done = serde_json::to_vec(self).map_err(std::io::Error::other).and_then(|b| fs::write(&tmp, b)).and_then(|_| fs::rename(&tmp, copies.join(REGISTER)));
        if let Err(e) = done {
            log_line(&format!("No se pudo anotar el registro de copias: {e}"));
        }
    }
}

/// ¿Sigue siendo la copia que se anotó? Archivo común (no enlace ni carpeta), dentro de `copias/` y del mismo tamaño.
fn untouched(copies: &Path, path: &Path, name: &str, len: u64) -> bool {
    is_copy_name(name)
        && len > 0
        && fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == len)
        && fs::canonicalize(path).ok().zip(fs::canonicalize(copies).ok()).is_some_and(|(p, d)| p.starts_with(d))
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Trim {
    /// Copias que pasan a la papelera.
    pub moved: Vec<String>,
    /// Copias que se borran de la papelera.
    pub purged: Vec<String>,
    /// Había demasiadas candidatas y no se tocó nada.
    pub stopped: bool,
}

/// Aplica el tope de copias. `spare` no se toca (la que se está ofreciendo). Con `dry_run` solo dice lo que haría.
pub(super) fn trim(dir: &Path, now: u64, spare: Option<&Path>, dry_run: bool) -> Trim {
    let mut done = Trim::default();
    let copies = dir.join(COPIES);
    let Some(mut reg) = Register::load(&copies) else { return done };
    if reg.copies.is_empty() && reg.trash.is_empty() {
        return done;
    }
    let today = now / 86_400;

    // De la papelera: lo que el usuario sacó o cambió deja de ser asunto de la app.
    reg.trash.retain(|t| !t.folder.contains(['/', '\\', '.']) && untouched(&copies, &copies.join(TRASH).join(&t.folder).join(&t.name), &t.name, t.len));
    let old: Vec<Trashed> = reg.trash.iter().filter(|t| t.day + TRASH_DAYS <= today).cloned().collect();
    if old.len() > MAX_PURGES {
        done.stopped = true;
    } else {
        for t in old {
            let path = copies.join(TRASH).join(&t.folder).join(&t.name);
            if !dry_run {
                if let Err(e) = fs::remove_file(&path) {
                    log_line(&format!("No se pudo borrar {}: {e}", path.display()));
                    continue;
                }
                log_line(&format!("Copia antigua borrada de la papelera: {}", path.display()));
                reg.trash.retain(|x| !(x.folder == t.folder && x.name == t.name));
            }
            done.purged.push(t.name);
        }
    }

    reg.copies.retain(|e| untouched(&copies, &copies.join(&e.name), &e.name, e.len));
    reg.copies.sort_by(|a, b| a.name.cmp(&b.name));
    let excess = reg.copies.len().saturating_sub(KEEP);
    if excess > MAX_MOVES {
        done.stopped = true;
    } else {
        let folder = stamp_of(now)[..10].to_string();
        let trash = copies.join(TRASH).join(&folder);
        for e in reg.copies[..excess].to_vec() {
            let from = copies.join(&e.name);
            if spare == Some(from.as_path()) || trash.join(&e.name).exists() {
                continue;
            }
            if !dry_run {
                if let Err(err) = fs::create_dir_all(&trash).and_then(|_| fs::rename(&from, trash.join(&e.name))) {
                    log_line(&format!("No se pudo mover {} a la papelera: {err}", from.display()));
                    continue;
                }
                log_line(&format!("Copia antigua movida a la papelera: {}", trash.join(&e.name).display()));
                reg.copies.retain(|x| x.name != e.name);
                reg.trash.push(Trashed { folder: folder.clone(), name: e.name.clone(), len: e.len, day: today });
            }
            done.moved.push(e.name);
        }
    }
    if done.stopped {
        log_line("Hay demasiadas copias antiguas de golpe: no se ha movido ni borrado esa tanda");
    }
    if !dry_run {
        reg.save(&copies);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("leontoon_copias_{}_{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(COPIES)).unwrap();
        dir
    }

    /// `n` copias anotadas, de la más antigua a la más nueva.
    fn filled(name: &str, n: usize) -> PathBuf {
        let dir = temp(name);
        let mut reg = Register::default();
        for i in 0..n {
            let name = format!("copia_2026-01-{:02}_00-00-00.ltoon", i + 1);
            fs::write(dir.join(COPIES).join(&name), b"datos").unwrap();
            reg.copies.push(Entry { name, len: 5 });
        }
        reg.save(&dir.join(COPIES));
        dir
    }

    fn count(dir: &Path) -> usize {
        fs::read_dir(dir.join(COPIES)).unwrap().flatten().filter(|e| is_copy_name(&e.file_name().to_string_lossy())).count()
    }

    #[test]
    fn only_the_oldest_go_to_the_trash_and_are_deleted_a_month_later() {
        let dir = filled("tope", KEEP + 2);
        fs::write(dir.join(COPIES).join("mi_copia.ltoon"), b"no anotada").unwrap();
        let now = 1000 * DAY;
        let plan = trim(&dir, now, None, true);
        assert_eq!(plan.moved, ["copia_2026-01-01_00-00-00.ltoon", "copia_2026-01-02_00-00-00.ltoon"]);
        assert_eq!(count(&dir), KEEP + 2, "el simulacro no toca nada");
        assert_eq!(trim(&dir, now, None, false), plan);
        assert_eq!(count(&dir), KEEP);
        let trashed = dir.join(COPIES).join(TRASH).join(&stamp_of(now)[..10]);
        assert!(trashed.join(&plan.moved[0]).exists() && trashed.join(&plan.moved[1]).exists());

        // Lo que se saca de la papelera ya no se toca.
        fs::rename(trashed.join(&plan.moved[1]), dir.join("rescatada.ltoon")).unwrap();
        assert!(trim(&dir, now + 29 * DAY, None, false).purged.is_empty());
        assert_eq!(trim(&dir, now + 30 * DAY, None, false).purged, [plan.moved[0].clone()]);
        assert!(!trashed.join(&plan.moved[0]).exists() && dir.join("rescatada.ltoon").exists());
        assert!(dir.join(COPIES).join("mi_copia.ltoon").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_that_changed_is_left_alone() {
        let dir = filled("cambiada", KEEP + 1);
        let oldest = dir.join(COPIES).join("copia_2026-01-01_00-00-00.ltoon");
        fs::write(&oldest, b"la persona guardo encima").unwrap();
        assert!(trim(&dir, 1000 * DAY, None, false).moved.is_empty());
        assert!(oldest.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn too_many_candidates_at_once_stop_the_cleanup() {
        let dir = filled("freno", KEEP + MAX_MOVES + 1);
        let done = trim(&dir, 1000 * DAY, None, false);
        assert!(done.stopped && done.moved.is_empty());
        assert_eq!(count(&dir), KEEP + MAX_MOVES + 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreadable_register_means_nothing_is_touched() {
        let dir = filled("registro", KEEP + 2);
        fs::write(dir.join(COPIES).join(REGISTER), b"{ roto").unwrap();
        assert_eq!(trim(&dir, 1000 * DAY, None, false), Trim::default());
        assert_eq!(count(&dir), KEEP + 2);
        assert_eq!(fs::read(dir.join(COPIES).join(REGISTER)).unwrap(), b"{ roto");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_window_that_died_is_offered_and_one_that_is_open_is_not() {
        let dir = temp("sesiones");
        let alive = Session::open(&dir).unwrap();
        fs::write(&alive.autosave, b"ventana abierta").unwrap();
        fs::write(dir.join("sesion_1-0.lock"), b"1").unwrap();
        fs::write(dir.join("autosave_1-0.ltoon"), b"ventana caida").unwrap();
        let offered = collect(&dir).expect("la caída se ofrece");
        assert_eq!(fs::read(&offered).unwrap(), b"ventana caida");
        assert_eq!(latest(&dir), Some(offered));
        assert_eq!(fs::read(&alive.autosave).unwrap(), b"ventana abierta");
        assert!(alive.lock.exists() && !dir.join("sesion_1-0.lock").exists());
        assert_eq!(collect(&dir), None, "se ofrece una sola vez al arrancar");
        alive.close();
        let _ = fs::remove_dir_all(dir);
    }
}
