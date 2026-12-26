//! Pruebas de las formas de perder trabajo: cada una reproduce un caso en el que algo se pisaba o se daba por guardado.
//! Los datos son inventados y la carpeta de datos es temporal (ver `safety::data_dir`).

use super::*;

/// La aplicación sin ventana.
fn app() -> LeonApp {
    let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    // Con «captura» no hay copias de seguridad ni archivos de sesión.
    LeonApp::new(&cc, Some("captura.png".into()), None)
}

/// Un proyecto reconocible por sus cuadros por segundo.
fn marked(fps: u32) -> Project {
    let mut p = Project::blank(64, 36, fps, 8);
    p.room_set = "trad".into();
    p.rooms = start::tabs_for_set("trad");
    p
}

// ---------- 1. Ejemplos ----------

#[test]
fn opening_an_example_with_unsaved_changes_asks_first() {
    let ctx = egui::Context::default();
    for ex in [Example::Ball, Example::StopMotion, Example::Animatic] {
        let mut app = app();
        app.project = marked(7);
        app.dirty = true;
        app.pick_example(&ctx, ex);
        assert_eq!(app.project.fps, 7, "el proyecto sin guardar no se reemplaza");
        assert!(app.dirty && app.pending.is_some(), "se pregunta qué hacer con los cambios");
    }
}

#[test]
fn an_example_opens_directly_when_there_is_nothing_to_lose() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.project = marked(7);
    app.pick_example(&ctx, Example::Ball);
    assert!(app.pending.is_none() && app.project.fps != 7);
}

// ---------- 2. «No guardar» ----------

#[test]
fn discarding_keeps_the_project_unsaved_until_something_replaces_it() {
    let ctx = egui::Context::default();
    // «Nuevo» y después «Cancelar» en el diálogo; o un archivo que no se puede abrir: el proyecto sigue ahí, sin guardar.
    let missing = std::env::temp_dir().join("leontoon_no_existe").join("nada.ltoon");
    for action in [Pending::New, Pending::OpenPath(missing)] {
        let mut app = app();
        app.project = marked(7);
        app.dirty = true;
        app.discard_and_continue(&ctx, action);
        assert_eq!(app.project.fps, 7);
        assert!(app.dirty, "lo que sigue sin guardar no puede darse por limpio");
    }
}

#[test]
fn discarding_and_completing_the_action_leaves_a_clean_project() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.project = marked(7);
    app.dirty = true;
    app.discard_and_continue(&ctx, Pending::Example(Example::Ball));
    assert!(!app.dirty && app.pending.is_none() && app.project.fps != 7);
    app.dirty = true;
    app.discard_and_continue(&ctx, Pending::Quit);
    assert!(app.allow_close, "salir sin guardar cierra la ventana");
}

// ---------- 3. Copia automática ----------

/// La carpeta de datos de esta prueba, vacía.
fn fresh_data() -> PathBuf {
    let dir = safety::data_dir().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// La aplicación con la red de seguridad puesta, como en una ventana real.
fn window_app() -> LeonApp {
    let mut app = app();
    app.shot = None;
    app.safety = safety::Safety::start(true);
    app
}

/// Hace la copia automática de un proyecto reconocible y espera a que termine.
fn autosave_marked(app: &mut LeonApp, fps: u32) {
    app.project = marked(fps);
    app.dirty = true;
    app.now += 1000.0;
    app.autosave();
    while app.safety.busy() {
        std::thread::yield_now();
    }
}

#[test]
fn declining_recovery_does_not_lose_the_previous_copy() {
    let ctx = egui::Context::default();
    let data = fresh_data();
    // Como la deja la versión 0.8.0 tras un cierre inesperado: bloqueo y, después, la copia.
    std::fs::write(data.join("sesion.lock"), "1234").unwrap();
    safety::write_project(&marked(7), &data.join("autosave.ltoon"), false).unwrap();
    let mut app = window_app();
    assert!(app.safety.offer_recovery, "la copia de 0.8.0 se sigue ofreciendo");
    app.safety.offer_recovery = false; // «Empezar sin recuperar»
    autosave_marked(&mut app, 13);
    app.perform(&ctx, Pending::Recover);
    assert_eq!(app.project.fps, 7, "Archivo > Recuperar trae la copia que se dejó para más tarde");
    assert!(app.path.is_none() && app.dirty);
}

#[test]
fn two_windows_do_not_share_the_copy_or_the_lock() {
    let ctx = egui::Context::default();
    fresh_data();
    let mut a = window_app();
    autosave_marked(&mut a, 7);
    let mut b = window_app();
    assert!(!b.safety.offer_recovery, "la otra ventana sigue abierta: no hubo cierre inesperado");
    autosave_marked(&mut b, 13);
    a.perform(&ctx, Pending::Recover);
    assert_eq!(a.project.fps, 7, "cada ventana conserva su copia");
    drop(a);
    let c = window_app();
    assert!(!c.safety.offer_recovery, "cerrar una ventana no deja rastro de fallo en las demás");
}

// ---------- 4. Proyecto dañado con versión anterior ----------

const BROKEN: &[u8] = b"{ \"layers\": [ cortado a medias";

/// Un proyecto guardado dos veces (queda el `.bak` con 7 fps) y después dañado.
fn damaged_project() -> PathBuf {
    let path = fresh_data().join("trabajo.ltoon");
    safety::write_project(&marked(7), &path, true).unwrap();
    safety::write_project(&marked(13), &path, true).unwrap();
    std::fs::write(&path, BROKEN).unwrap();
    path
}

#[test]
fn a_damaged_project_offers_its_previous_version_without_touching_it() {
    let ctx = egui::Context::default();
    let path = damaged_project();
    let mut app = app();
    app.project = marked(30);
    assert!(!app.load_from(&path));
    assert_eq!(app.project.fps, 30, "nada se reemplaza sin que la persona lo pida");
    assert_eq!(app.safety.damaged.as_deref(), Some(path.as_path()), "se ofrece la versión anterior");
    app.perform(&ctx, Pending::OpenBackup(path.clone()));
    assert_eq!(app.project.fps, 7);
    assert!(app.path.is_none() && app.dirty, "se guarda con «Guardar como», no encima del dañado");
    assert_eq!(std::fs::read(&path).unwrap(), BROKEN);
}

#[test]
fn nothing_is_offered_without_a_readable_previous_version() {
    let path = damaged_project();
    std::fs::write(path.with_extension("ltoon.bak"), BROKEN).unwrap();
    let mut app = app();
    assert!(!app.load_from(&path));
    assert!(app.safety.damaged.is_none());
}

#[test]
fn saving_over_a_damaged_file_keeps_the_good_backup_and_the_damaged_one() {
    let path = damaged_project();
    safety::write_project(&marked(24), &path, true).unwrap();
    assert_eq!(safety::read_project(&path.with_extension("ltoon.bak")).unwrap().fps, 7, "el .bak bueno no se pisa");
    let aside = std::fs::read_dir(path.parent().unwrap()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("danado"));
    assert_eq!(std::fs::read(aside.expect("el archivo dañado se aparta").path()).unwrap(), BROKEN);
}
