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
