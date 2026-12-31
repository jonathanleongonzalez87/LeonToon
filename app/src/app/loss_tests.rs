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
    for ex in [Example::Ball, Example::StopMotion, Example::Animatic, Example::FlourSack] {
        let mut app = app();
        app.project = marked(7);
        app.dirty = true;
        app.pick_example(&ctx, ex);
        assert_eq!(app.project.fps, 7, "el proyecto sin guardar no se reemplaza");
        assert!(app.dirty && app.pending.is_some(), "se pregunta qué hacer con los cambios");
    }
}

#[test]
fn the_flour_sack_example_opens_with_its_layers_and_without_personal_brushes() {
    let mut app = app();
    app.open_example(Example::FlourSack);
    let names: Vec<&str> = app.project.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names[..2], ["Saco línea", "Saco relleno"]);
    assert_eq!(names.len(), 4);
    assert_eq!(app.project.layers[0].keys.len(), 20);
    assert!(app.project.layers[..2].iter().all(|l| !l.locked));
    assert!(app.project.brush_images.is_empty() && app.project.brush_presets.is_empty());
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

// ---------- 5. Deshacer en Stop Motion ----------

fn jpeg(gray: u8) -> Vec<u8> {
    let mut b = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut b).encode_image(&image::RgbImage::from_pixel(32, 18, image::Rgb([gray; 3]))).unwrap();
    b
}

/// La sala Stop Motion con una secuencia de tres fotos, ya cambiada (una foto duplicada). Devuelve su identificador.
fn app_with_sequence() -> (LeonApp, String) {
    let mut f = crate::stopmotion::SeqFolder::create(&fresh_data().join("toma"), "Toma", 12).unwrap();
    for gray in [10, 90, 170] {
        f.append_photo(&jpeg(gray), None).unwrap();
    }
    let mut app = app();
    app.project = marked(24);
    app.project.layers[0].kind = LayerKind::StopMotion;
    app.cl = 0;
    app.sm_adopt(f, crate::stopmotion::OpenNote::Ok);
    app.goto_room_kind(RoomKind::StopMotion);
    app.undo.clear();
    let r = app.project.layers[0].stopmotion.clone().unwrap();
    app.sm_ui.sel_one(app.sm[&r.id].folder.seq.items[0].id.clone());
    app.sm_act(&r.id, &r, smroom::Act::Duplicate);
    assert_eq!(app.sm[&r.id].folder.seq.items.len(), 4);
    (app, r.id)
}

#[test]
fn undo_after_drawing_undoes_the_drawing_not_the_sequence() {
    let (mut app, id) = app_with_sequence();
    app.pre = Some(app.project.clone());
    app.changed = true;
    app.project.background = [1, 2, 3, 255];
    app.finish_gesture();
    app.do_undo();
    assert_eq!(app.sm[&id].folder.seq.items.len(), 4, "la secuencia no se toca");
    assert_ne!(app.project.background, [1, 2, 3, 255], "se deshace lo último");
}

#[test]
fn undo_after_a_panel_change_undoes_that_change() {
    let ctx = egui::Context::default();
    let (mut app, id) = app_with_sequence();
    let before = meta_of(&app.project);
    app.meta_skip = false;
    app.project.layers[0].name = "Otro nombre".into();
    app.track_meta(&ctx, &before);
    app.do_undo();
    assert_eq!(app.sm[&id].folder.seq.items.len(), 4);
    assert_ne!(app.project.layers[0].name, "Otro nombre");
}

/// La foto nueva alarga el proyecto: eso no es un cambio aparte, Ctrl+Z quita la foto.
#[test]
fn undo_after_a_capture_that_lengthens_the_project_removes_the_photo() {
    let ctx = egui::Context::default();
    let (mut app, id) = app_with_sequence();
    app.project.length = 1;
    let cam = crate::capture::DeviceInfo { id: "prueba:1".into(), name: "Cámara de prueba".into(), provider: "prueba".into() };
    app.sm_ui.cap.chosen = Some(cam.id.clone());
    app.sm_ui.cap.devices = vec![cam];
    let before = meta_of(&app.project);
    app.meta_skip = false;
    assert!(app.sm_cap_commit(crate::capture::CapturedPhoto { bytes: jpeg(250), width: 32, height: 18, png: false }));
    assert!(app.project.length > 1);
    app.track_meta(&ctx, &before);
    app.do_undo();
    assert_eq!(app.sm[&id].folder.seq.items.len(), 4, "se quita la foto capturada");
}

// ---------- 6. Copia sin cambios ----------

#[test]
fn an_unchanged_project_is_not_copied_again() {
    fresh_data();
    let mut app = window_app();
    autosave_marked(&mut app, 7);
    let copy = app.safety.autosave_path().unwrap();
    // Una marca en el archivo: si la app lo vuelve a escribir, desaparece.
    let again = |app: &mut LeonApp| {
        std::fs::write(&copy, "marca").unwrap();
        app.now += 1000.0;
        app.autosave();
        while app.safety.busy() {
            std::thread::yield_now();
        }
        std::fs::read(&copy).unwrap() != b"marca"
    };
    assert!(!again(&mut app), "sin cambios no se vuelve a escribir");
    let mut r = crate::raster::Raster::new(64, 36);
    app.project.layers[0].keys.insert(0, std::sync::Arc::new(Drawing { share: 0, strokes: vec![], raster: Some(std::sync::Arc::new(r.clone())) }));
    assert!(again(&mut app), "un dibujo nuevo se copia");
    assert!(!again(&mut app));
    r.edit(|pm| pm.fill(tiny_skia::Color::BLACK));
    let d = std::sync::Arc::make_mut(app.project.layers[0].keys.get_mut(&0).unwrap());
    d.raster = Some(std::sync::Arc::new(r));
    assert!(again(&mut app), "un cambio solo de píxeles se copia");
    std::fs::remove_file(&copy).unwrap();
    app.now += 1000.0;
    app.autosave();
    while app.safety.busy() {
        std::thread::yield_now();
    }
    assert!(copy.exists(), "si la copia desaparece, se vuelve a hacer");
}

// ---------- Exportar con el look de la mesa ----------

/// Un proyecto pequeño sobre un papel de estudio.
fn on_paper() -> Project {
    let mut p = marked(24);
    let [r, g, b] = crate::paper::PAPERS[8].rgb;
    p.background = [r, g, b, 255];
    p
}

#[test]
fn the_table_look_is_on_by_default_only_with_a_studio_paper_and_the_project_remembers_it() {
    let mut p = marked(24);
    assert!(!p.look_on() && !p.vary_on(), "sin papel de estudio, apagadas");
    p = on_paper();
    assert!(p.look_on() && p.vary_on(), "con papel, encendidas");
    let plain = serde_json::to_string(&p).unwrap();
    assert!(!plain.contains("table_look") && !plain.contains("vary_paper"), "sin tocarlas, el archivo queda como antes");
    p.vary_paper = Some(false);
    let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(back.look_on() && !back.vary_on());
    p.table_look = Some(false);
    p.vary_paper = None;
    let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(!back.look_on() && !back.vary_on(), "la segunda depende de la primera");
}

#[test]
fn undo_does_not_change_the_export_checkboxes() {
    let mut app = app();
    app.project = on_paper();
    app.checkpoint();
    app.project.table_look = Some(false);
    app.do_undo();
    assert_eq!(app.project.table_look, Some(false));
    app.do_redo();
    assert_eq!(app.project.table_look, Some(false));
}

#[test]
fn the_exported_sheet_carries_the_grain_and_light_unless_it_is_transparent_or_unchecked() {
    let mut app = app();
    app.project = on_paper();
    let plain = crate::render::render_frame(&app.project, 0, 1.0).unwrap();
    let mut root = app.project.root_clone();
    root.table = app.table_look(&root);
    let look = crate::render::render_frame(&root, 0, 1.0).unwrap();
    assert_eq!((look.width(), look.height()), (64, 36), "recortada al tamaño del proyecto");
    assert_ne!(look.data(), plain.data());
    assert!(look.pixels().iter().all(|p| p.alpha() == 255));
    // Con fondo transparente no se aplica.
    let t = crate::render::render_frame_opts(&root, 0, 1.0, true).unwrap();
    assert!(t.pixels().iter().all(|p| p.alpha() == 0));
    app.project.table_look = Some(false);
    assert!(app.table_look(&app.project).is_none());
    // Sin papel de estudio tampoco, aunque se hubiera marcado.
    app.project = marked(24);
    app.project.table_look = Some(true);
    assert!(app.table_look(&app.project).is_none());
}

#[test]
fn the_grain_stays_visible_along_the_whole_scale_slider_and_follows_its_intensity() {
    let mut app = app();
    app.project = on_paper();
    app.project.layers[0].visible = false;
    assert_eq!(app.paper_intensity, 35.0, "empieza suave");
    // Cuánto varía la hoja exportada (la luz es la misma en todas: la diferencia es el grano).
    let shot = |app: &LeonApp| {
        let mut root = app.project.root_clone();
        root.table = app.table_look(&root);
        crate::render::render_frame(&root, 0, 1.0).unwrap()
    };
    let spread = |pm: &tiny_skia::Pixmap| {
        let n = pm.pixels().len() as f32;
        let mean = pm.pixels().iter().map(|p| p.green() as f32).sum::<f32>() / n;
        (pm.pixels().iter().map(|p| (p.green() as f32 - mean).powi(2)).sum::<f32>() / n).sqrt()
    };
    app.light_amt = 0.0;
    app.paper_intensity = 100.0;
    let at: Vec<tiny_skia::Pixmap> = [40.0, 70.0, 100.0]
        .into_iter()
        .map(|s| {
            app.paper_scale = s;
            shot(&app)
        })
        .collect();
    let full = spread(&at[2]);
    assert!(at.iter().all(|pm| spread(pm) > full * 0.7), "{:?}", at.iter().map(spread).collect::<Vec<_>>());
    assert!(at[0].data() != at[1].data() && at[1].data() != at[2].data(), "el deslizador se nota");
    app.paper_intensity = 35.0;
    let soft = spread(&shot(&app));
    assert!(soft > 0.0 && soft < full * 0.6, "{soft} frente a {full}");
    app.paper_intensity = 150.0;
    assert!(spread(&shot(&app)) > full * 1.2);
    app.paper_intensity = 0.0;
    assert!(spread(&shot(&app)) < 0.5);
}
