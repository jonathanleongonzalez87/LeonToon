//! Pruebas del flujo completo (Issue #20): guardar y abrir un `.ltoon`, abrir proyectos de versiones anteriores,
//! archivos dañados, escrituras que fallan y exportaciones. Son más cercanas a lo que hace la persona que las pruebas
//! del modelo: pasan por `write_project` y `read_project` (los mismos de Guardar y Abrir) y por el exportador real.
//!
//! `app/testdata/` guarda proyectos **reales de la versión 0.1.0**, generados con aquel programa, para comprobar que
//! los proyectos viejos siguen abriendo sin perder nada.

use super::safety::{read_project, write_project};
use crate::model::{Drawing, Layer, LayerKind, Panel, Project, ShapeKind, Stroke, XKey};
use crate::paper;
use crate::raster::Raster;
use crate::render;
use crate::stopmotion::{Located, SeqFolder, SmRef};
use crate::vector::bezier::Node;
use crate::vector::edit::{self, Prop};
use crate::vector::{default_shape, Cap, Join, Profile, VStyle};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const V010_DEMO: &[u8] = include_bytes!("../../testdata/proyecto_v0.1.0_demo.ltoon");
const V010_COMPLETO: &[u8] = include_bytes!("../../testdata/proyecto_v0.1.0_completo.ltoon");

/// Carpeta temporal propia de cada prueba (se borra al terminar con `finish`).
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("leontoon_flujo_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn finish(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

fn stroke(points: Vec<[f32; 2]>, pressure: Vec<f32>, style: Option<VStyle>, color: [u8; 4], width: f32) -> Stroke {
    Stroke { kind: ShapeKind::Free, points, color, width, closed: false, fill: None, pressure, style, original: None, nodes: None }
}

fn curve(nodes: Vec<Node>, closed: bool, style: VStyle) -> Stroke {
    let mut s = stroke(Vec::new(), Vec::new(), Some(style), [30, 30, 120, 255], 14.0);
    s.closed = closed;
    s.nodes = Some(nodes);
    s.regen();
    s
}

/// Un proyecto con de todo: una capa de cada tipo, 3D, claves de animación, trazos con presión, estilo personalizado,
/// aspecto original, curvas Bézier abiertas y cerradas, mapa de bits, storyboard, rango y papel de estudio.
fn rich_project() -> Project {
    let mut p = Project::demo();
    p.background = [paper::PAPERS[8].rgb[0], paper::PAPERS[8].rgb[1], paper::PAPERS[8].rgb[2], 255];

    let custom = VStyle { profile: Profile::Custom, shape: default_shape(), cap: Cap::Square, join: Join::Bevel, ..VStyle::default() };
    let mut pressured = stroke(vec![[100.0, 300.0], [250.0, 260.0], [400.0, 330.0]], vec![0.2, 0.9, 0.5], Some(custom.clone()), [10, 20, 30, 255], 12.0);
    edit::set_prop(&mut pressured, &Prop::Width(22.0)); // guarda su aspecto original
    let open = curve(
        vec![
            Node { p: [500.0, 300.0], hin: [500.0, 300.0], hout: [540.0, 240.0], pr: 1.0, smooth: true },
            Node { p: [700.0, 320.0], hin: [660.0, 380.0], hout: [740.0, 260.0], pr: 0.6, smooth: true },
            Node::corner([850.0, 300.0]),
        ],
        false,
        custom.clone(),
    );
    let closed = curve(
        vec![Node::corner([200.0, 450.0]), Node::corner([420.0, 450.0]), Node::corner([420.0, 600.0]), Node::corner([200.0, 600.0])],
        true,
        VStyle { profile: Profile::TaperBoth, ..VStyle::default() },
    );
    let mut vec_layer = Layer::new("Vectorial");
    let d = Arc::new(Drawing { share: 0, strokes: vec![pressured, open, closed], raster: None });
    vec_layer.keys.insert(0, d.clone());
    vec_layer.keys.insert(6, d);
    vec_layer.tracks.set_all(0, &XKey::default());
    vec_layer.tracks.set_all(8, &XKey { x: 30.0, r: 12.0, s: 1.1, ..XKey::default() });
    p.layers.push(vec_layer);

    let mut bitmap = Layer::new("Píxeles");
    bitmap.kind = LayerKind::Bitmap;
    let mut r = Raster::new(p.width, p.height);
    render::stamp_stroke(&mut r, &Stroke::shape(ShapeKind::Line, [100.0, 120.0], [500.0, 120.0], [30, 90, 220, 255], 24.0, None));
    bitmap.keys.insert(0, Arc::new(Drawing { share: 0, strokes: Vec::new(), raster: Some(Arc::new(r)) }));
    p.layers.push(bitmap);

    for (i, k) in [LayerKind::Solid, LayerKind::Null, LayerKind::Text, LayerKind::Light, LayerKind::Camera, LayerKind::StopMotion, LayerKind::Collection, LayerKind::Precomp, LayerKind::Audio, LayerKind::TimeCode, LayerKind::Video].into_iter().enumerate() {
        let mut l = Layer::new(format!("Capa {k:?}"));
        l.kind = k;
        if k == LayerKind::Audio {
            l.audio = Some(crate::model::AudioRef { path: "C:/no/existe/voz.wav".into(), rel: Some("audio/voz.wav".into()), name: "voz".into(), offset: 0.75, params: crate::model::AudioParams { gain_db: -4.5, pan: 0.3, eq_lo: 2.0, reverb: 0.2, ..Default::default() }, video_key: None, picked: false, source: None });
            l.tracks.set(crate::tracks::Prop::Gain, 5, [-10.0, 0.0], crate::model::Interp::Linear);
            l.tracks.set(crate::tracks::Prop::Mute, 9, [1.0, 0.0], crate::model::Interp::Step);
        }
        if k == LayerKind::Video {
            l.video = Some(crate::model::VideoRef { path: "C:/no/existe/toma.mp4".into(), name: "toma".into(), key: "0123456789abcdef0123456789abcdef".into(), rate: 24.0, base_fps: 24, frames: 12, start: 2, ..Default::default() });
        }
        if k == LayerKind::TimeCode {
            l.tc = Some(crate::model::TimeCodeParams { show_total: true, offset_frames: 86400, ..Default::default() });
        }
        if k == LayerKind::StopMotion {
            l.stopmotion = Some(SmRef { id: "0123456789abcdef".into(), name: "Escena 1".into(), rel: Some("fotos/escena1".into()), abs: "C:/no/existe/escena1".into(), photos: 12, frames: 30, fps: 12, start: 0 });
        }
        l.solid = [40, 90, 60, 255];
        l.is3d = i % 2 == 0;
        l.plane = (i % 3) as u8;
        l.depth = i as f32 * 40.0 - 80.0;
        l.opacity = 0.8;
        p.layers.push(l);
    }
    p.storyboard.push(Panel { title: "Plano 1".into(), dur: 2.5, action: "Entra el personaje".into(), ..Default::default() });
    p.range = Some((1, 10));
    p.sanitize();
    p
}

fn value(p: &Project) -> serde_json::Value {
    serde_json::to_value(p).unwrap()
}

fn save_and_open(p: &Project, dir: &Path, name: &str) -> Project {
    let path = dir.join(name);
    write_project(p, &path, false).unwrap();
    read_project(&path).unwrap()
}

// ---------- Guardar y abrir ----------

#[test]
fn rich_project_survives_save_and_open_identically() {
    let dir = temp_dir("rico");
    let p = rich_project();
    let back = save_and_open(&p, &dir, "rico.ltoon");
    assert_eq!(value(&p), value(&back), "el proyecto cambió al guardar y abrir");

    // Los campos nuevos de cada fase siguen ahí, no solo «lo mismo en JSON».
    let v = &back.layers.iter().find(|l| l.name == "Vectorial").unwrap().keys[&0].strokes;
    assert_eq!(v[0].pressure, vec![0.2, 0.9, 0.5]);
    assert_eq!(v[0].style.as_ref().unwrap().profile, Profile::Custom);
    assert_eq!(v[0].style.as_ref().unwrap().shape, default_shape());
    assert_eq!(v[0].original.as_ref().map(|o| o.width), Some(12.0), "se conserva el aspecto original");
    assert!(v[1].nodes.as_ref().map_or(false, |n| n.len() == 3) && !v[1].points.is_empty(), "la curva abierta conserva sus nodos");
    assert!(v[2].closed && v[2].nodes.is_some());
    let kinds: Vec<LayerKind> = back.layers.iter().map(|l| l.kind).collect();
    for k in LayerKind::ALL {
        assert!(kinds.contains(&k), "falta una capa {k:?}");
    }
    let au = back.layers.iter().find(|l| l.kind == LayerKind::Audio).unwrap().audio.clone().unwrap();
    assert_eq!((au.name.as_str(), au.rel.as_deref(), au.offset), ("voz", Some("audio/voz.wav"), 0.75), "la referencia del audio se conserva");
    assert_eq!((au.params.gain_db, au.params.pan, au.params.eq_lo, au.params.reverb), (-4.5, 0.3, 2.0, 0.2), "los valores de audio se conservan");
    let al = back.layers.iter().find(|l| l.kind == LayerKind::Audio).unwrap();
    assert!(al.tracks.has(crate::tracks::Prop::Gain) && al.tracks.has(crate::tracks::Prop::Mute), "las claves de audio se conservan");
    let sm = back.layers.iter().find(|l| l.kind == LayerKind::StopMotion).unwrap().stopmotion.clone().unwrap();
    assert_eq!((sm.name.as_str(), sm.rel.as_deref(), sm.photos, sm.frames, sm.fps), ("Escena 1", Some("fotos/escena1"), 12, 30, 12), "la referencia de Stop Motion se conserva");
    let cam = back.layers.iter().find(|l| l.kind == LayerKind::Camera).unwrap();
    assert!((cam.depth - (4.0 * 40.0 - 80.0)).abs() < 1e-4 && cam.is3d);
    assert_eq!(back.range, Some((1, 10)));
    assert_eq!(back.storyboard.len(), p.storyboard.len());
    assert_eq!(back.storyboard.last().map(|s| s.title.as_str()), Some("Plano 1"));
    assert_eq!(paper::for_background(back.background).map(|p| p.id), Some("tmk"), "el papel de estudio se reconoce al abrir");
    let px = back.layers.iter().find(|l| l.kind == LayerKind::Bitmap).unwrap().keys[&0].pick([300.0, 120.0]);
    assert_eq!(px, Some([30, 90, 220, 255]), "el mapa de bits conserva sus píxeles");
    finish(&dir);
}

#[test]
fn saving_is_stable_and_keeps_a_previous_version() {
    let dir = temp_dir("estable");
    let p = rich_project();
    let path = dir.join("estable.ltoon");
    write_project(&p, &path, true).unwrap();
    let first = std::fs::read(&path).unwrap();
    // Abrir y volver a guardar no cambia ni un byte ni hace crecer el archivo.
    let again = read_project(&path).unwrap();
    write_project(&again, &path, true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first, "guardar de nuevo cambió el archivo");
    assert_eq!(std::fs::read(path.with_extension("ltoon.bak")).unwrap(), first, "la copia anterior no coincide");
    assert!(!path.with_extension("ltoon.tmp").exists());
    finish(&dir);
}

#[test]
fn the_image_is_the_same_after_saving_and_opening() {
    let dir = temp_dir("imagen");
    let p = rich_project();
    let back = save_and_open(&p, &dir, "imagen.ltoon");
    for f in [0, 3, 6, 9] {
        let (a, b) = (render::render_frame(&p, f, 0.25).unwrap(), render::render_frame(&back, f, 0.25).unwrap());
        assert_eq!(a.data(), b.data(), "el fotograma {f} se ve distinto al abrir el proyecto");
    }
    finish(&dir);
}

// ---------- Proyectos de versiones anteriores ----------

fn raw(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}

fn count_strokes(v: &serde_json::Value) -> usize {
    v["layers"].as_array().unwrap().iter().flat_map(|l| l["keys"].as_object().unwrap().values()).map(|d| d["strokes"].as_array().map_or(0, |s| s.len())).sum()
}

fn open_bytes(bytes: &[u8], name: &str) -> Project {
    let dir = temp_dir(name);
    let path = dir.join("viejo.ltoon");
    std::fs::write(&path, bytes).unwrap();
    let p = read_project(&path).unwrap();
    finish(&dir);
    p
}

#[test]
fn projects_saved_by_v0_1_0_open_without_losing_anything() {
    for (name, bytes) in [("demo", V010_DEMO), ("completo", V010_COMPLETO)] {
        let old = raw(bytes);
        let p = open_bytes(bytes, name);
        assert_eq!(p.layers.len(), old["layers"].as_array().unwrap().len(), "{name}: capas");
        assert_eq!(count_strokes(&serde_json::to_value(&p).unwrap()), count_strokes(&old), "{name}: trazos");
        assert_eq!((p.width, p.height, p.fps, p.length), (old["width"].as_u64().unwrap() as u32, old["height"].as_u64().unwrap() as u32, old["fps"].as_u64().unwrap() as u32, old["length"].as_u64().unwrap() as u32));
        for (new, old) in p.layers.iter().zip(old["layers"].as_array().unwrap()) {
            assert_eq!(new.name, old["name"].as_str().unwrap());
            assert_eq!(new.keys.len(), old["keys"].as_object().unwrap().len(), "{name}: claves de {}", new.name);
            assert_eq!(new.tracks.count(), old["xform"].as_object().map_or(0, |o| o.len()), "{name}: claves de animación de {}", new.name);
            // Los datos de 3D y el tipo de capa guardados en 0.1.0 se conservan tal cual.
            assert_eq!(new.is3d, old["is3d"].as_bool().unwrap_or(false));
            assert_eq!(new.depth, old["depth"].as_f64().unwrap_or(0.0) as f32);
            assert_eq!(serde_json::to_value(new.kind).unwrap(), old.get("kind").cloned().unwrap_or(serde_json::json!("Vector")));
        }
        // Los trazos viejos no ganan campos nuevos: se ven y se editan como siempre.
        for l in &p.layers {
            for d in l.keys.values() {
                for s in &d.strokes {
                    assert!(s.style.is_none() && s.pressure.is_empty() && s.nodes.is_none() && s.original.is_none(), "{name}: un trazo viejo cambió");
                }
            }
        }
        assert!(!p.palettes.is_empty(), "{name}: un proyecto viejo recibe sus paletas");
    }
}

#[test]
fn old_projects_keep_their_details_and_render() {
    let old = raw(V010_COMPLETO);
    let p = open_bytes(V010_COMPLETO, "detalles");
    assert_eq!(p.range, Some((2, 18)));
    let kinds: Vec<LayerKind> = p.layers.iter().map(|l| l.kind).collect();
    // Las capas Stop Motion, las colecciones y las precomposiciones no existían en 0.1.0: el resto de clases sí están.
    for k in LayerKind::ALL.into_iter().filter(|k| !matches!(k, LayerKind::StopMotion | LayerKind::Collection | LayerKind::Precomp | LayerKind::Audio | LayerKind::Video | LayerKind::TimeCode)) {
        assert!(kinds.contains(&k), "falta una capa {k:?} del proyecto viejo");
    }
    assert!(p.layers.iter().all(|l| l.stopmotion.is_none()), "un proyecto viejo no trae secuencias Stop Motion");
    assert_eq!(old["range"], serde_json::json!([2, 18]));
    let pm = render::render_frame(&p, 0, 0.25).unwrap();
    assert!(pm.pixels().iter().any(|px| px.alpha() > 0));
    // Un proyecto viejo, al guardarse con la versión nueva, no escribe campos que no usa y se vuelve a abrir igual.
    let dir = temp_dir("viejo_guardado");
    let path = dir.join("v.ltoon");
    write_project(&p, &path, false).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    for field in ["\"nodes\"", "\"original\"", "\"shape\"", "\"pressure\"", "\"style\""] {
        assert!(!text.contains(field), "el proyecto viejo ganó el campo {field}");
    }
    assert_eq!(value(&read_project(&path).unwrap()), value(&p));
    finish(&dir);
}

#[test]
fn files_with_missing_or_unknown_fields_still_open() {
    // Mínimo imprescindible: solo lo que tenía la primera versión.
    let minimal = br#"{"width":640,"height":360,"fps":12,"length":24,"background":[255,255,255,255],
        "layers":[{"name":"A","visible":true,"locked":false,"opacity":1.0,"keys":{}}],"palette":[]}"#;
    let p = open_bytes(minimal, "minimo");
    assert_eq!((p.width, p.fps), (640, 12));
    assert!(!p.palettes.is_empty() && p.layers[0].kind == LayerKind::Vector);
    // Un archivo de una versión futura puede traer campos desconocidos: se ignoran sin fallar.
    let mut v = raw(V010_DEMO);
    v["campo_del_futuro"] = serde_json::json!({"a": 1});
    v["layers"][0]["otro_campo"] = serde_json::json!([1, 2, 3]);
    let p = open_bytes(&serde_json::to_vec(&v).unwrap(), "futuro");
    assert_eq!(p.layers.len(), raw(V010_DEMO)["layers"].as_array().unwrap().len());
}

// ---------- Archivos dañados ----------

#[test]
fn damaged_files_give_a_clear_error_and_never_panic() {
    let dir = temp_dir("danados");
    let half = V010_DEMO[..V010_DEMO.len() / 2].to_vec();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("vacío", Vec::new()),
        ("texto", b"esto no es un proyecto".to_vec()),
        ("recortado a la mitad", half),
        ("otro JSON", b"[1, 2, 3]".to_vec()),
        ("sin lo imprescindible", br#"{"width": 0}"#.to_vec()),
        ("bytes sueltos", vec![0xff, 0xfe, 0x00, 0x13, 0x37]),
    ];
    for (name, bytes) in cases {
        let path = dir.join("danado.ltoon");
        std::fs::write(&path, &bytes).unwrap();
        let err = read_project(&path).expect_err(name);
        assert!(err.contains("no es un proyecto válido"), "{name}: mensaje poco claro: {err}");
    }
    // Un archivo que no existe también da un error, no un fallo.
    assert!(read_project(&dir.join("no_existe.ltoon")).is_err());
    finish(&dir);
}

#[test]
fn absurd_values_in_a_valid_file_are_repaired() {
    let mut v = raw(V010_DEMO);
    v["width"] = serde_json::json!(0);
    v["height"] = serde_json::json!(99999);
    v["fps"] = serde_json::json!(0);
    v["length"] = serde_json::json!(0);
    v["layers"][0]["opacity"] = serde_json::json!(7.5);
    let p = open_bytes(&serde_json::to_vec(&v).unwrap(), "absurdo");
    assert!(p.width >= 16 && p.height <= 8192 && p.fps >= 1 && p.length >= 1);
    assert!((0.0..=1.0).contains(&p.layers[0].opacity));
    // Y se puede dibujar y exportar con él sin fallar.
    assert!(render::render_frame(&p, 0, 0.1).is_some());
}

#[test]
fn a_failed_save_leaves_the_previous_file_intact() {
    let dir = temp_dir("escritura_fallida");
    let path = dir.join("p.ltoon");
    let p = rich_project();
    write_project(&p, &path, false).unwrap();
    let before = std::fs::read(&path).unwrap();
    // El archivo temporal no se puede crear (hay una carpeta con ese nombre): el guardado falla sin tocar nada.
    std::fs::create_dir_all(path.with_extension("ltoon.tmp")).unwrap();
    let mut q = p.clone();
    q.fps = 7;
    let err = write_project(&q, &path, true).expect_err("debería fallar");
    assert!(!err.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), before, "el archivo anterior cambió");
    assert_eq!(read_project(&path).unwrap().fps, p.fps);
    // Una carpeta que no existe y no se puede crear (el padre es un archivo) también da error.
    let blocker = dir.join("bloqueo");
    std::fs::write(&blocker, b"x").unwrap();
    assert!(write_project(&p, &blocker.join("dentro").join("p.ltoon"), false).is_err());
    finish(&dir);
}

// ---------- Exportación ----------

/// Proyecto con la hoja vacía del color de un papel de estudio, una línea vectorial roja y una línea de píxeles azul.
fn export_project() -> Project {
    let mut p = Project::demo();
    let tmk = &paper::PAPERS[8];
    p.background = [tmk.rgb[0], tmk.rgb[1], tmk.rgb[2], 255];
    p.layers.clear();
    let mut v = Layer::new("Vectorial");
    let red = Stroke::shape(ShapeKind::Line, [300.0, 200.0], [900.0, 200.0], [220, 30, 30, 255], 40.0, None);
    v.keys.insert(0, Arc::new(Drawing { share: 0, strokes: vec![red], raster: None }));
    let mut b = Layer::new("Píxeles");
    b.kind = LayerKind::Bitmap;
    let mut r = Raster::new(p.width, p.height);
    render::stamp_stroke(&mut r, &Stroke::shape(ShapeKind::Line, [300.0, 500.0], [900.0, 500.0], [30, 90, 220, 255], 40.0, None));
    b.keys.insert(0, Arc::new(Drawing { share: 0, strokes: Vec::new(), raster: Some(Arc::new(r)) }));
    p.layers = vec![v, b];
    p.length = 12;
    p
}

fn px(pm: &tiny_skia::Pixmap, x: f32, y: f32, scale: f32) -> [u8; 4] {
    let c = pm.pixel((x * scale) as u32, (y * scale) as u32).unwrap().demultiply();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

#[test]
fn png_export_has_the_right_size_content_and_no_paper_grain() {
    let dir = temp_dir("png");
    let p = export_project();
    let path = dir.join("f.png");
    render::export_png_opts(&p, 0, 0.5, false, &path).unwrap();
    let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
    assert_eq!((pm.width(), pm.height()), ((p.width as f32 * 0.5).round() as u32, (p.height as f32 * 0.5).round() as u32));
    let tmk = &paper::PAPERS[8];
    // La hoja vacía es del color exacto del papel: sin pedir el look de la mesa, el grano no se exporta.
    assert_eq!(px(&pm, 20.0, 20.0, 0.5), [tmk.rgb[0], tmk.rgb[1], tmk.rgb[2], 255]);
    let red = px(&pm, 600.0, 200.0, 0.5);
    assert!(red[0] > 200 && red[1] < 60 && red[2] < 60, "la línea vectorial no salió roja: {red:?}");
    let blue = px(&pm, 600.0, 500.0, 0.5);
    assert!(blue[2] > 180 && blue[0] < 70, "la línea de píxeles no salió azul: {blue:?}");
    // Con fondo transparente, lo vacío queda transparente y el trazo se conserva.
    let tp = dir.join("t.png");
    render::export_png_opts(&p, 0, 0.5, true, &tp).unwrap();
    let t = tiny_skia::Pixmap::load_png(&tp).unwrap();
    assert_eq!(px(&t, 20.0, 20.0, 0.5)[3], 0);
    assert!(px(&t, 600.0, 200.0, 0.5)[3] > 200);
    finish(&dir);
}

#[test]
fn image_sequence_export_writes_one_valid_png_per_frame() {
    let dir = temp_dir("secuencia");
    let p = export_project();
    let n = render::export_sequence_range(&p, &dir, 2, 5, 0.25, false, None).unwrap();
    assert_eq!(n, 4);
    for f in 3..=6 {
        let path = dir.join(format!("fotograma_{f:04}.png"));
        let pm = tiny_skia::Pixmap::load_png(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!((pm.width(), pm.height()), ((p.width as f32 * 0.25).round() as u32, (p.height as f32 * 0.25).round() as u32));
    }
    assert!(!dir.join("fotograma_0007.png").exists() && !dir.join("fotograma_0002.png").exists());
    finish(&dir);
}

#[test]
fn gif_export_has_one_frame_per_step_and_respects_the_max_width() {
    let dir = temp_dir("gif");
    let p = export_project();
    let path = dir.join("a.gif");
    render::export_gif_range(&p, &path, 0, 4, 320, None).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a"), "no empieza como un GIF");
    let mut dec = gif::DecodeOptions::new();
    dec.set_color_output(gif::ColorOutput::RGBA);
    let mut r = dec.read_info(std::fs::File::open(&path).unwrap()).unwrap();
    let (w, h) = (r.width() as u32, r.height() as u32);
    assert!(w <= 320 && w >= 300, "ancho del GIF: {w}");
    assert!((w as f32 / h as f32 - p.width as f32 / p.height as f32).abs() < 0.02, "se deformó el GIF: {w}×{h}");
    let mut frames = 0;
    let mut red_seen = false;
    while let Some(f) = r.read_next_frame().unwrap() {
        frames += 1;
        let (fw, i) = (f.width as usize, (((200.0 * w as f32 / p.width as f32) as usize) * f.width as usize + (600.0 * w as f32 / p.width as f32) as usize) * 4);
        let _ = fw;
        red_seen |= f.buffer[i] > 180 && f.buffer[i + 1] < 90;
    }
    assert_eq!(frames, 5);
    assert!(red_seen, "la línea roja no aparece en el GIF");
    finish(&dir);
}

#[test]
fn sprite_sheet_export_lays_out_every_frame_and_describes_them() {
    let dir = temp_dir("hoja");
    let p = export_project();
    let path = dir.join("hoja.png");
    let n = render::export_sprite_sheet(&p, &path, 0, 3, 0.25, 2, false, None).unwrap();
    assert_eq!(n, 4);
    let pm = tiny_skia::Pixmap::load_png(&path).unwrap();
    let (cw, ch) = ((p.width as f32 * 0.25).round() as u32, (p.height as f32 * 0.25).round() as u32);
    assert_eq!((pm.width(), pm.height()), (cw * 2, ch * 2));
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(path.with_extension("json")).unwrap()).unwrap();
    assert_eq!(meta["frames"].as_array().unwrap().len(), 4);
    assert_eq!(meta["columns"], 2);
    finish(&dir);
}

#[test]
fn export_after_save_and_open_matches_the_original() {
    let dir = temp_dir("exportar_abierto");
    let p = rich_project();
    let back = save_and_open(&p, &dir, "p.ltoon");
    let (a, b) = (dir.join("a.png"), dir.join("b.png"));
    render::export_png_opts(&p, 0, 0.5, false, &a).unwrap();
    render::export_png_opts(&back, 0, 0.5, false, &b).unwrap();
    assert_eq!(tiny_skia::Pixmap::load_png(&a).unwrap().data(), tiny_skia::Pixmap::load_png(&b).unwrap().data());
    finish(&dir);
}

#[test]
fn mp4_export_works_when_ffmpeg_is_installed() {
    let Some(ffmpeg) = render::find_ffmpeg() else {
        eprintln!("ffmpeg no está instalado en este equipo: se omite la prueba de MP4");
        return;
    };
    let dir = temp_dir("mp4");
    let p = export_project();
    let path = dir.join("v.mp4");
    let n = render::export_video(&p, &ffmpeg, &path, 0, 5, 0.25, None, None).unwrap();
    assert_eq!(n, 6);
    assert!(std::fs::metadata(&path).map_or(false, |m| m.len() > 500), "el MP4 está vacío");
    // Los colores llegan en su orden: se saca el primer cuadro y la línea roja sigue roja (y la azul, azul).
    let png = dir.join("cuadro.png");
    assert!(std::process::Command::new(&ffmpeg).arg("-i").arg(&path).args(["-frames:v", "1"]).arg(&png).output().unwrap().status.success());
    let pm = tiny_skia::Pixmap::load_png(&png).unwrap();
    let (red, blue) = (px(&pm, 600.0, 200.0, 0.25), px(&pm, 600.0, 500.0, 0.25));
    assert!(red[0] > 180 && red[2] < 90 && blue[2] > 150 && blue[0] < 90, "{red:?} {blue:?}");
    finish(&dir);
}

#[test]
fn a_failed_or_cancelled_mp4_leaves_nothing_behind_and_keeps_the_previous_file() {
    let Some(ffmpeg) = render::find_ffmpeg() else {
        eprintln!("ffmpeg no está instalado en este equipo: se omite la prueba de fallo y cancelación del MP4");
        return;
    };
    let dir = temp_dir("mp4falla");
    let p = export_project();
    // ffmpeg muere al empezar (no puede crear la salida) mientras se le siguen mandando fotogramas grandes: no se traba.
    let bad = dir.join("no_existe").join("v.mp4");
    let e = render::export_video(&p, &ffmpeg, &bad, 0, 11, 1.0, None, None).unwrap_err();
    assert!(e.starts_with("ffmpeg falló"), "{e}");
    // Cancelar a mitad: se detiene ffmpeg, no queda nada a medias y el vídeo anterior sigue igual.
    let path = dir.join("v.mp4");
    std::fs::write(&path, b"el de antes").unwrap();
    let mut long = export_project();
    long.length = 2000;
    let progress = std::sync::Arc::new(render::Progress::default());
    let pr = progress.clone();
    let watcher = std::thread::spawn(move || {
        while pr.get() == 0.0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        pr.cancel();
    });
    let r = render::export_video(&long, &ffmpeg, &path, 0, 1999, 0.5, None, Some(&progress));
    watcher.join().unwrap();
    assert_eq!(r.unwrap_err(), "Exportación cancelada");
    assert_eq!(std::fs::read(&path).unwrap(), b"el de antes");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "sin archivos parciales");
    // Y si sale bien, sustituye al anterior.
    render::export_video(&p, &ffmpeg, &path, 0, 2, 0.25, None, None).unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() > 500);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    finish(&dir);
}

#[test]
fn the_ffmpeg_command_adds_the_audio_input_and_codec_only_when_there_is_audio() {
    let args = |audio: Option<&Path>| -> Vec<String> {
        render::video_command(Path::new("ffmpeg"), 24, (64, 36), audio, Path::new("out.mp4")).get_args().map(|a| a.to_string_lossy().to_string()).collect()
    };
    let sin = args(None);
    assert!(!sin.iter().any(|a| a == "aac") && sin.iter().filter(|a| *a == "-i").count() == 1);
    let con = args(Some(Path::new("mezcla.wav")));
    assert_eq!(con.iter().filter(|a| *a == "-i").count(), 2, "imagen y audio como entradas");
    assert!(sin.windows(2).any(|w| w == ["-f", "rawvideo"]) && sin.windows(2).any(|w| w == ["-s", "64x36"]) && sin.windows(2).any(|w| w == ["-i", "-"]), "los fotogramas entran por la tubería");
    assert!(con.iter().any(|a| a.ends_with("mezcla.wav")));
    assert!(con.windows(2).any(|w| w == ["-c:a", "aac"]) && !con.iter().any(|a| a == "-shortest"), "un audio más corto no recorta el video");
    assert_eq!(con.last().map(String::as_str), Some("out.mp4"), "el archivo de salida va al final");
    assert!(con.windows(2).any(|w| w == ["-threads", "4"]), "ffmpeg no usa todos los hilos");
}

#[test]
fn mp4_export_carries_the_mixed_audio_when_ffmpeg_is_installed() {
    let Some(ffmpeg) = render::find_ffmpeg() else {
        eprintln!("ffmpeg no está instalado en este equipo: se omite la prueba de MP4 con audio");
        return;
    };
    let dir = temp_dir("mp4audio");
    let p = export_project();
    // Medio segundo de tono, mezclado como lo hace la exportación.
    let tone: Vec<f32> = (0..24_000).flat_map(|i| {
        let v = (i as f32 * 0.1).sin() * 0.5;
        [v, v]
    }).collect();
    let wav = dir.join("mezcla.wav");
    crate::audio::write_wav(&wav, 48_000, &tone).unwrap();
    let path = dir.join("v.mp4");
    let n = render::export_video(&p, &ffmpeg, &path, 0, 11, 0.25, Some(&wav), None).unwrap();
    assert_eq!(n, 12);
    // ffmpeg, sin salida, cuenta lo que trae el archivo: debe haber un flujo de audio.
    let out = std::process::Command::new(&ffmpeg).arg("-i").arg(&path).output().unwrap();
    let info = String::from_utf8_lossy(&out.stderr);
    assert!(info.contains("Audio:") && info.contains("Video:"), "el MP4 debe traer imagen y sonido: {info}");
    finish(&dir);
}

/// Las capas de color sólido se exportan igual que se ven en el visor (Issue #65).
#[test]
fn solid_color_layers_are_exported_like_in_the_viewer() {
    let mut p = Project::demo();
    p.layers.clear();
    let mut s = Layer::new("Color");
    s.kind = LayerKind::Solid;
    s.solid = [10, 200, 10, 255];
    p.layers.push(s);
    let pm = render::render_frame(&p, 0, 0.1).unwrap();
    assert_eq!(px(&pm, 100.0, 100.0, 0.1), [10, 200, 10, 255]);
}

/// Mover el punto de anclaje (Issue #11) no cambia ni un píxel de lo que se exporta.
#[test]
fn moving_the_anchor_point_does_not_change_the_exported_image() {
    let mut p = Project::demo();
    let li = p.layers.iter().position(|l| l.kind == LayerKind::Vector).unwrap();
    p.layers[li].tracks.set_all(0, &XKey { x: 60.0, y: -40.0, r: 20.0, s: 1.25, ..XKey::default() });
    let before = render::render_frame(&p, 0, 0.5).unwrap();
    p.move_pivot(li, 0, [240.0, 500.0]);
    assert!(p.layers[li].transform_at(0).ax != 0.0);
    let after = render::render_frame(&p, 0, 0.5).unwrap();
    // El borde suavizado puede variar un nivel por redondeo.
    let worst = before.data().iter().zip(after.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(worst <= 2, "diferencia máxima {worst}");
}

/// Las capas de Texto y Time Code (v0.5.0) también se quedan en su sitio al mover el anclaje.
#[test]
fn moving_the_anchor_point_keeps_text_and_time_code_layers_in_place() {
    for kind in [LayerKind::Text, LayerKind::TimeCode] {
        let mut p = Project::demo();
        p.layers.clear();
        let mut l = Layer::new("Rótulo");
        l.kind = kind;
        if kind == LayerKind::Text {
            l.text = Some(crate::model::TextParams { text: "Hola".into(), anchor: 4, ..Default::default() });
        } else {
            // En el centro: en su esquina por defecto, el giro y la escala de abajo lo sacarían del cuadro.
            l.tc = Some(crate::model::TimeCodeParams { anchor: 4, ..Default::default() });
        }
        l.tracks.set_all(0, &XKey { x: 30.0, y: -20.0, r: 15.0, s: 1.3, ..XKey::default() });
        p.layers.push(l);
        let before = render::render_frame(&p, 0, 0.5).unwrap();
        p.move_pivot(0, 0, [200.0, 450.0]);
        let after = render::render_frame(&p, 0, 0.5).unwrap();
        // La caja de texto se compone como imagen: el suavizado de los bordes admite una variación pequeña.
        let worst = before.data().iter().zip(after.data()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 3, "{kind:?}: diferencia máxima {worst}");
        let mut empty = p.clone();
        empty.layers.clear();
        let blank = render::render_frame(&empty, 0, 0.5).unwrap();
        assert!(blank.data() != after.data(), "{kind:?}: la capa debe verse");
    }
}

/// El papel cebolla de cada capa (Issue #10) viene activado, solo se guarda cuando se desactiva y los proyectos
/// anteriores se abren con él activado.
#[test]
fn per_layer_onion_skin_is_saved_only_when_turned_off_and_old_projects_open_with_it_on() {
    for old in [V010_DEMO, V010_COMPLETO] {
        let p: Project = serde_json::from_slice(old).unwrap();
        assert!(p.layers.iter().all(|l| l.onion));
    }
    let mut p = Project::demo();
    assert!(p.layers.iter().all(|l| l.onion));
    assert!(!serde_json::to_string(&p).unwrap().contains("\"onion\""), "activado no ocupa nada en el archivo");
    p.layers[1].onion = false;
    let text = serde_json::to_string(&p).unwrap();
    assert_eq!(text.matches("\"onion\":false").count(), 1);
    let back: Project = serde_json::from_str(&text).unwrap();
    assert!(back.layers[0].onion && !back.layers[1].onion);
}

/// Varias capas de dibujos pueden mostrar papel cebolla a la vez; las demás siguen como antes (solo la actual).
#[test]
fn onion_skin_shows_on_every_drawing_layer_that_has_it_on() {
    let mut p = Project::demo();
    p.layers.clear();
    for kind in [LayerKind::Vector, LayerKind::Bitmap, LayerKind::StopMotion] {
        let mut l = Layer::new("Capa");
        l.kind = kind;
        p.layers.push(l);
    }
    assert!(p.shows_onion(0, 0) && p.shows_onion(1, 0), "las de dibujos, aunque no sean la actual");
    assert!(!p.shows_onion(2, 0) && p.shows_onion(2, 2), "Stop Motion, solo si es la actual");
    p.layers[0].onion = false;
    assert!(!p.shows_onion(0, 0), "apagado, ni siquiera en la actual");
}

// ---------- Stop Motion (Issue #59) ----------

#[test]
fn a_stop_motion_layer_with_a_real_folder_survives_saving_and_moving_the_project() {
    let root = temp_dir("stopmotion");
    let project_dir = root.join("proyecto");
    let jpeg = |seed: u8| {
        let mut out = Vec::new();
        let img = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x as u8).wrapping_add(seed), y as u8, seed]));
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img).unwrap();
        out
    };
    let mut folder = SeqFolder::create(&project_dir.join("fotos").join("escena1"), "Escena 1", 12).unwrap();
    folder.add_photo_bytes(&jpeg(1), None, None).unwrap();
    folder.add_photo_bytes(&jpeg(2), None, None).unwrap();
    folder.seq.push_item("s000001", 2).unwrap();
    folder.seq.push_item("s000002", 1).unwrap();
    folder.seq.push_item("s000001", 3).unwrap();
    folder.save().unwrap();

    let mut p = Project::demo();
    let mut layer = Layer::new("Stop Motion 1");
    layer.kind = LayerKind::StopMotion;
    layer.stopmotion = Some(SmRef::new(&folder, Some(&project_dir)));
    p.layers.insert(0, layer);
    let file = project_dir.join("peli.ltoon");
    write_project(&p, &file, false).unwrap();

    // El proyecto solo guarda la referencia, no las fotos: el archivo sigue siendo pequeño.
    let size = std::fs::metadata(&file).unwrap().len();
    assert!(size < 600_000, "el proyecto con fotos pesa {size} bytes: las fotos no deben ir dentro");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("sha256:"), "los hashes de las fotos no van en el proyecto");

    // Se mueve el proyecto entero con su carpeta de fotos: se vuelve a encontrar.
    let moved = root.join("proyecto_movido");
    std::fs::rename(&project_dir, &moved).unwrap();
    let back = read_project(&moved.join("peli.ltoon")).unwrap();
    let r = back.layers[0].stopmotion.clone().expect("la capa conserva su referencia");
    assert_eq!(back.layers[0].kind, LayerKind::StopMotion);
    let Located::Found(dir) = r.locate(Some(&moved)) else { panic!("no se encontró la carpeta tras mover el proyecto") };
    let (opened, _) = SeqFolder::open(&dir).unwrap();
    assert_eq!((opened.seq.sources.len(), opened.seq.items.len(), opened.seq.total_frames()), (2, 3, 6));
    assert!(opened.verify(true).is_empty(), "las fotos están intactas tras mover el proyecto");
    assert!(render::render_frame(&back, 0, 0.1).is_some());
    finish(&root);
}

#[test]
fn drawing_on_a_stop_motion_layer_is_refused_and_the_layer_is_marked_as_pending() {
    use super::Tool;
    for t in [Tool::Brush, Tool::Vector, Tool::Pen, Tool::Eraser, Tool::Shape, Tool::Fill] {
        assert!(t.layer_block(LayerKind::StopMotion).is_some(), "{t:?} no debe dibujar en una capa Stop Motion");
    }
    assert!(!LayerKind::StopMotion.pending(), "desde #60 la capa se ve en la escena y se exporta");
    assert_eq!(LayerKind::StopMotion.label(), "Stop Motion");
    assert!(LayerKind::ALL.contains(&LayerKind::StopMotion));
}

// ---------- Fase 2 (#60): composición y exportación ----------

fn solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbImage::from_pixel(w, h, image::Rgb(rgb)).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// Proyecto de 100×50 a 12 fps con una capa Stop Motion de tres fotos de color (rojo ×2, verde ×1, azul ×3 cuadros).
fn stop_motion_project(root: &std::path::Path, photo: (u32, u32)) -> (Project, SeqFolder) {
    let mut folder = SeqFolder::create(&root.join("fotos"), "Colores", 12).unwrap();
    for (rgb, n) in [([255u8, 0, 0], 2u32), ([0, 255, 0], 1), ([0, 0, 255], 3)] {
        let id = folder.add_photo_bytes(&solid_png(photo.0, photo.1, rgb), None, None).unwrap().id;
        folder.seq.push_item(&id, n).unwrap();
    }
    folder.save().unwrap();
    let mut p = Project::blank(100, 50, 12, 6);
    p.background = [0, 0, 0, 255];
    p.layers.clear();
    let mut layer = Layer::new("Stop Motion 1");
    layer.kind = LayerKind::StopMotion;
    layer.stopmotion = Some(SmRef::new(&folder, None));
    p.layers.push(layer);
    (p, folder)
}

fn spx(pm: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = pm.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (*x as i32 - *y as i32).abs() <= 3)
}

#[test]
fn each_project_frame_shows_the_photo_that_belongs_to_it() {
    let root = temp_dir("sm_frames");
    let (p, _f) = stop_motion_project(&root, (100, 50));
    let want = [[255, 0, 0, 255], [255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255], [0, 0, 255, 255]];
    for (f, w) in want.iter().enumerate() {
        let pm = render::render_frame(&p, f as u32, 1.0).unwrap();
        assert!(near(spx(&pm, 50, 25), *w), "cuadro {f}: {:?}, se esperaba {w:?}", spx(&pm, 50, 25));
    }
    finish(&root);
}

#[test]
fn sequence_frames_are_mapped_with_the_project_speed_and_start() {
    let mut s = crate::stopmotion::Sequence::new("t", 12);
    s.sources.push(crate::stopmotion::SourceFrame { id: "a".into(), file: "x".into(), width: 1, height: 1, format: "png".into(), bytes: 1, hash: "h".into(), captured_at: None, device: None, exif: None });
    s.push_item("a", 2).unwrap();
    s.push_item("a", 1).unwrap();
    // Secuencia a 12 fps en un proyecto a 24: cada cuadro de la secuencia dura dos del proyecto.
    assert_eq!(s.item_for_project_frame(0, 24, 0), Some(0));
    assert_eq!(s.item_for_project_frame(0, 24, 3), Some(0));
    assert_eq!(s.item_for_project_frame(0, 24, 4), Some(1));
    assert_eq!(s.item_for_project_frame(0, 24, 6), None);
    // Misma velocidad y con desplazamiento: antes del inicio no hay foto.
    assert_eq!(s.item_for_project_frame(5, 12, 4), None);
    assert_eq!(s.item_for_project_frame(5, 12, 5), Some(0));
    assert_eq!(s.item_for_project_frame(5, 12, 7), Some(1));
    assert_eq!(s.item_for_project_frame(5, 12, 8), None);
    assert_eq!(s.item_for_project_frame(0, 0, 0), None);
}

#[test]
fn a_big_photo_is_fitted_without_distortion_and_leaves_bars() {
    let root = temp_dir("sm_fit");
    // Foto cuadrada en un cuadro 2:1: ocupa el centro (50×50) y deja barras negras a los lados.
    let (p, _f) = stop_motion_project(&root, (200, 200));
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [255, 0, 0, 255]));
    assert!(near(spx(&pm, 5, 25), [0, 0, 0, 255]), "barra izquierda: {:?}", spx(&pm, 5, 25));
    assert!(near(spx(&pm, 95, 25), [0, 0, 0, 255]));
    finish(&root);
}

#[test]
fn layer_opacity_and_visibility_apply_to_the_photo() {
    let root = temp_dir("sm_opacity");
    let (mut p, _f) = stop_motion_project(&root, (100, 50));
    p.layers[0].opacity = 0.5;
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    let c = spx(&pm, 50, 25);
    assert!((c[0] as i32 - 128).abs() <= 4 && c[1] == 0, "media opacidad sobre negro: {c:?}");
    p.layers[0].visible = false;
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [0, 0, 0, 255]));
    finish(&root);
}

#[test]
fn a_hidden_item_and_frames_outside_the_sequence_show_nothing() {
    let root = temp_dir("sm_hidden");
    let (mut p, mut f) = stop_motion_project(&root, (100, 50));
    f.seq.items[1].visible = false;
    f.save().unwrap();
    let pm = render::render_frame(&p, 2, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [0, 0, 0, 255]), "una posición oculta no se ve");
    p.layers[0].stopmotion.as_mut().unwrap().start = 4;
    let pm = render::render_frame(&p, 1, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [0, 0, 0, 255]), "antes de que empiece la secuencia");
    finish(&root);
}

#[test]
fn a_missing_folder_does_not_break_the_export() {
    let root = temp_dir("sm_missing");
    let (p, _f) = stop_motion_project(&root, (100, 50));
    std::fs::remove_dir_all(root.join("fotos")).unwrap();
    let pm = render::render_frame(&p, 0, 1.0).expect("la exportación no falla si falta la carpeta");
    assert!(near(spx(&pm, 50, 25), [0, 0, 0, 255]));
    finish(&root);
}

#[test]
fn rendering_never_modifies_the_originals_and_big_photos_are_read_reduced() {
    let root = temp_dir("sm_untouched");
    let (p, f) = stop_motion_project(&root, (3000, 1500));
    let before = f.verify(true);
    assert!(before.is_empty());
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [255, 0, 0, 255]));
    let (again, _) = SeqFolder::open(&f.dir).unwrap();
    assert!(again.verify(true).is_empty(), "los originales siguen intactos tras exportar");
    finish(&root);
}

#[test]
fn the_viewer_proxy_is_created_for_big_photos_and_the_original_is_untouched() {
    let root = temp_dir("sm_proxy");
    let (_p, f) = stop_motion_project(&root, (3000, 1500));
    let s = f.seq.sources[0].clone();
    let original = std::fs::read(f.dir.join(&s.file)).unwrap();
    let d = crate::stopmotion::load_proxy(&f.dir, &s, crate::stopmotion::PROXY_SIDE).unwrap();
    assert_eq!((d.w, d.h), (1280, 640));
    assert!(crate::stopmotion::proxy_path(&f.dir, &s.id).is_file(), "se creó el proxy");
    assert_eq!(std::fs::read(f.dir.join(&s.file)).unwrap(), original, "el original no cambió");
    finish(&root);
}

#[test]
fn the_project_does_not_save_the_runtime_folder_cache() {
    let root = temp_dir("sm_serde");
    let (mut p, _f) = stop_motion_project(&root, (100, 50));
    p.base_dir = Some(root.clone());
    let json = serde_json::to_string(&p).unwrap();
    assert!(!json.contains("base_dir") && !json.contains("\"sm\""), "la caché y la carpeta base no se guardan");
    finish(&root);
}

// ---------- Fase 3 (#61): la sala ----------

#[test]
fn the_stop_motion_room_is_registered_and_survives_saving() {
    use super::catalog::{room_set, RoomKind, ROOM_GROUPS};
    let k = RoomKind::from_id("stopmotion").expect("la sala existe por su id");
    assert_eq!(k, RoomKind::StopMotion);
    assert!(RoomKind::ALL.contains(&k));
    assert!(ROOM_GROUPS.iter().any(|(_, rooms)| rooms.contains(&k)), "sale en el menú «+ Nueva sala»");
    let set = room_set("stopmotion");
    assert_eq!(set.id, "stopmotion");
    assert!(set.rooms.contains(&k));
    let def = k.def();
    assert!(def.tl_horizontal && !def.story && def.tl_h >= 300.0, "la sala necesita espacio abajo para la secuencia");
    // Las salas no se repiten ni chocan por id.
    let mut ids: Vec<&str> = RoomKind::ALL.iter().map(|r| r.def().id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), RoomKind::ALL.len());
    // Un proyecto con la sala la conserva al guardar y abrir.
    let root = temp_dir("sala_sm");
    let mut p = Project::demo();
    p.rooms.push(crate::model::RoomTab { kind: "stopmotion".into(), name: Some("Mi sala".into()) });
    let file = root.join("p.ltoon");
    write_project(&p, &file, false).unwrap();
    let back = read_project(&file).unwrap();
    assert!(back.rooms.iter().any(|r| r.kind == "stopmotion" && r.name.as_deref() == Some("Mi sala")));
    finish(&root);
}

#[test]
fn editing_the_sequence_changes_the_summary_but_never_the_photos() {
    let root = temp_dir("sala_edit");
    let (p, mut f) = stop_motion_project(&root, (100, 50));
    let before: Vec<Vec<u8>> = f.seq.sources.iter().map(|s| std::fs::read(f.dir.join(&s.file)).unwrap()).collect();
    // Reordenar y quitar una posición cambia lo que se ve en cada cuadro, pero no los archivos.
    let ids: Vec<String> = f.seq.items.iter().map(|i| i.id.clone()).collect();
    f.seq.move_items(&ids[2..3], 0); // el azul pasa a ser el primero
    f.seq.remove_items(&ids[1..2]); // se quita el verde
    f.save().unwrap();
    let want = [[0, 0, 255, 255], [0, 0, 255, 255], [0, 0, 255, 255], [255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 0, 255]];
    for (fr, w) in want.iter().enumerate() {
        let pm = render::render_frame(&p, fr as u32, 1.0).unwrap();
        assert!(near(spx(&pm, 50, 25), *w), "cuadro {fr}: {:?}", spx(&pm, 50, 25));
    }
    let after: Vec<Vec<u8>> = f.seq.sources.iter().map(|s| std::fs::read(f.dir.join(&s.file)).unwrap()).collect();
    assert_eq!(before, after, "las fotos originales no cambian al editar la secuencia");
    // Un fotograma vacío no pinta nada y deshacer lo quita.
    let mut h = crate::stopmotion::History::default();
    h.record(&f.seq);
    f.seq.insert_blank(0, 2);
    f.save().unwrap();
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [0, 0, 0, 255]), "el fotograma vacío se ve vacío");
    assert!(h.undo(&mut f.seq));
    f.save().unwrap();
    let pm = render::render_frame(&p, 0, 1.0).unwrap();
    assert!(near(spx(&pm, 50, 25), [0, 0, 255, 255]), "tras deshacer vuelve la foto");
    finish(&root);
}

/// Capa con un rectángulo gris que cubre toda la cámara.
fn gray_sheet(name: &str, gray: u8) -> Layer {
    let mut l = Layer::new(name);
    let r = Stroke::shape(ShapeKind::Rect, [0.0, 0.0], [1280.0, 720.0], [0, 0, 0, 0], 1.0, Some([gray, gray, gray, 255]));
    l.keys.insert(0, Arc::new(Drawing { strokes: vec![r], ..Default::default() }));
    l
}

fn center_pixel(p: &Project) -> [u8; 3] {
    let pm = crate::render::render_frame(p, 0, 0.25).expect("se dibuja");
    let (w, h) = (pm.width(), pm.height());
    let px = pm.pixel(w / 2, h / 2).expect("hay pixel");
    [px.red(), px.green(), px.blue()]
}

#[test]
fn el_modo_de_fusion_cambia_lo_que_se_exporta() {
    let mut p = Project::blank(1280, 720, 24, 4);
    p.background = [200, 100, 50, 255];
    p.layers = vec![gray_sheet("gris", 128)];
    let normal = center_pixel(&p);
    assert_eq!(normal, [128, 128, 128], "normal: tapa el fondo");
    p.layers[0].blend = crate::model::Blend::Multiply;
    let m = center_pixel(&p);
    // Multiplicar: fondo × gris / 255 (200→100, 100→50, 50→25).
    assert!((m[0] as i32 - 100).abs() <= 2 && (m[1] as i32 - 50).abs() <= 2 && (m[2] as i32 - 25).abs() <= 2, "multiplicar dio {m:?}");
    p.layers[0].blend = crate::model::Blend::Difference;
    let d = center_pixel(&p);
    assert!((d[0] as i32 - 72).abs() <= 2 && (d[1] as i32 - 28).abs() <= 2 && (d[2] as i32 - 78).abs() <= 2, "diferencia dio {d:?}");
}

#[test]
fn modo_de_fusion_y_vinculo_se_guardan_y_las_capas_antiguas_se_abren_normales() {
    let mut p = Project::blank(1280, 720, 24, 4);
    p.layers = vec![gray_sheet("hija", 10), gray_sheet("madre", 20)];
    p.layers[0].blend = crate::model::Blend::Screen;
    assert!(p.set_parent(0, Some(1)));
    let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back.layers[0].blend, crate::model::Blend::Screen);
    let parent_uid = back.layers[0].parent.expect("conserva el vínculo");
    assert_eq!(back.layers[1].uid, parent_uid);
    // Un proyecto sin esos campos: normal y sin vínculos.
    let mut v: serde_json::Value = serde_json::to_value(&p).unwrap();
    for l in v["layers"].as_array_mut().unwrap() {
        l.as_object_mut().unwrap().remove("blend");
        l.as_object_mut().unwrap().remove("parent");
        l.as_object_mut().unwrap().remove("uid");
    }
    let old: Project = serde_json::from_value(v).unwrap();
    assert!(old.layers.iter().all(|l| l.blend == crate::model::Blend::Normal && l.parent.is_none() && l.uid == 0));
}

#[test]
fn una_coleccion_se_compone_como_unidad_con_su_opacidad_y_su_visibilidad() {
    let mut p = Project::blank(1280, 720, 24, 4);
    p.background = [200, 100, 50, 255];
    // Orden de arriba abajo: colección, y debajo sus dos capas (una gris encima de otra más clara).
    p.layers = vec![Layer::new("Colección"), gray_sheet("clara", 220), gray_sheet("gris", 100)];
    p.layers[0].kind = LayerKind::Collection;
    p.layers[0].uid = 1;
    p.layers[1].group = Some(1);
    p.layers[2].group = Some(1);
    p.normalize_groups();
    // Sin opacidad propia, la colección deja ver lo mismo que las capas sueltas: manda la de más arriba (la clara).
    assert_eq!(center_pixel(&p), [220, 220, 220]);
    // Con la mitad de opacidad, se mezcla el conjunto ya compuesto con el fondo (no cada capa por separado).
    p.layers[0].opacity = 0.5;
    let m = center_pixel(&p);
    assert!((m[0] as i32 - 210).abs() <= 2 && (m[1] as i32 - 160).abs() <= 2 && (m[2] as i32 - 135).abs() <= 2, "opacidad de la colección: {m:?}");
    // Con la colección oculta no se ve ninguna de sus capas.
    p.layers[0].visible = false;
    assert_eq!(center_pixel(&p), [200, 100, 50]);
}

#[test]
fn la_pertenencia_a_una_coleccion_se_guarda_y_se_repara() {
    let mut p = Project::blank(1280, 720, 24, 4);
    p.layers = vec![gray_sheet("a", 10), gray_sheet("b", 20)];
    let ci = p.group_layer(1).expect("se agrupa");
    assert_eq!(p.layers[ci].kind, LayerKind::Collection);
    assert_eq!(p.members_of(ci), vec![ci + 1]);
    let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    let c2 = back.layers.iter().position(|l| l.kind == LayerKind::Collection).unwrap();
    assert_eq!(back.members_of(c2).len(), 1);
    assert_eq!(back.collection_of(c2 + 1), Some(c2));
    // Un archivo cuya capa apunta a una colección que no existe la deja suelta.
    let mut q = back.clone();
    q.layers.retain(|l| l.kind != LayerKind::Collection);
    q.sanitize();
    assert!(q.layers.iter().all(|l| l.group.is_none()));
}

#[test]
fn una_coleccion_dentro_de_otra_compone_cada_nivel_como_unidad() {
    let mut p = Project::blank(1280, 720, 24, 4);
    p.background = [200, 100, 50, 255];
    // Externa (50 %) > interna (50 %) > una capa gris 100: cada nivel mezcla lo de dentro con lo de debajo.
    p.layers = vec![Layer::new("externa"), Layer::new("interna"), gray_sheet("gris", 100)];
    p.layers[0].kind = LayerKind::Collection;
    p.layers[0].uid = 1;
    p.layers[1].kind = LayerKind::Collection;
    p.layers[1].uid = 2;
    p.layers[1].group = Some(1);
    p.layers[2].group = Some(2);
    p.layers[0].opacity = 0.5;
    p.layers[1].opacity = 0.5;
    p.normalize_groups();
    let m = center_pixel(&p);
    // Interna: 100 sobre transparente al 50 %; externa: eso al 50 % sobre el fondo (200) → 200·0,75 + 100·0,25 = 175.
    assert!((m[0] as i32 - 175).abs() <= 3, "dos niveles de opacidad: {m:?}");
    // Ocultar la externa oculta todo lo que hay dentro, a cualquier nivel.
    p.layers[0].visible = false;
    assert_eq!(center_pixel(&p), [200, 100, 50]);
}

#[test]
fn precomponer_no_cambia_lo_que_se_ve_y_la_barra_mueve_el_contenido_en_el_tiempo() {
    let mut p = Project::blank(1280, 720, 24, 8);
    p.background = [200, 100, 50, 255];
    p.layers = vec![gray_sheet("clara", 220), gray_sheet("gris", 100)];
    p.layers[0].opacity = 0.5;
    let antes = center_pixel(&p);
    let pi = p.precompose(&[0, 1]).unwrap();
    assert_eq!(center_pixel(&p), antes, "precomponer deja la imagen igual");
    // Con la opacidad de la capa de precomposición se mezcla el conjunto con el fondo.
    p.layers[pi].opacity = 0.5;
    let m = center_pixel(&p);
    assert!((m[0] as i32 - ((antes[0] as i32 + 200) / 2)).abs() <= 2, "opacidad de la precomposición: {m:?}");
    p.layers[pi].opacity = 1.0;
    // La barra decide cuándo empieza el contenido: antes del cuadro 3 no hay nada.
    p.layers[pi].in_f = 3;
    let pm = |f| {
        let img = crate::render::render_frame(&p, f, 0.25).unwrap();
        let px = img.pixel(img.width() / 2, img.height() / 2).unwrap();
        [px.red(), px.green(), px.blue()]
    };
    assert_eq!(pm(2), [200, 100, 50]);
    assert_eq!(pm(3), antes);
}

#[test]
fn guardar_dentro_de_una_precomposicion_guarda_la_composicion_principal() {
    let mut p = Project::blank(1280, 720, 24, 8);
    p.layers = vec![gray_sheet("a", 10), gray_sheet("b", 20), gray_sheet("c", 30)];
    let pi = p.precompose(&[1, 2]).unwrap();
    assert!(p.enter_comp(pi, 0, 0));
    p.layers[0].name = "editada dentro".into();
    let dir = temp_dir("precomp_guardado");
    let path = dir.join("p.ltoon");
    write_project(&p, &path, false).unwrap();
    let back = read_project(&path).unwrap();
    assert!(!back.in_comp());
    assert_eq!(back.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), vec!["a", "Precomp 1"]);
    assert_eq!(back.comps.len(), 1);
    assert_eq!(back.comps[0].layers[0].name, "editada dentro", "lo editado dentro también se guarda");
    // El proyecto en memoria sigue dentro: guardar no te saca.
    assert!(p.in_comp());
    // La exportación también es la de la composición principal.
    let root = crate::render::render_frame(&p, 0, 0.25).unwrap();
    let again = crate::render::render_frame(&back, 0, 0.25).unwrap();
    assert_eq!(root.data(), again.data());
    finish(&dir);
}

#[test]
fn el_animatic_usa_los_planos_vivos_con_sus_capas_y_se_actualiza_al_cambiarlos() {
    let sheet = |gray: u8| Arc::new(Drawing { strokes: vec![Stroke::shape(ShapeKind::Rect, [0.0, 0.0], [1280.0, 720.0], [0, 0, 0, 0], 1.0, Some([gray, gray, gray, 255]))], ..Default::default() });
    let mut p = Project::blank(1280, 720, 24, 48);
    p.background = [0, 0, 0, 255];
    p.layers = vec![Layer::new("vacía")];
    p.storyboard = vec![crate::model::Panel::new(1), crate::model::Panel::new(2)];
    for (i, g) in [100u8, 220].into_iter().enumerate() {
        p.storyboard[i].dur = 1.0;
        // Cada plano se dibuja dentro de su composición, con una capa propia.
        assert!(p.open_panel(i, 0, 0));
        p.layers[0].keys.insert(0, sheet(g));
        p.exit_comp().unwrap();
    }
    p.storyboard[1].trans = "Fundido".into();
    let built = p.build_animatic();
    assert!(built.layers.iter().all(|l| l.kind == LayerKind::Precomp), "cada clip es la composición de su plano");
    p.set_animatic(built).unwrap();
    let at = |p: &Project, f: u32| {
        let img = crate::render::render_frame(p, f, 0.25).unwrap();
        img.pixel(img.width() / 2, img.height() / 2).unwrap().red() as i32
    };
    assert_eq!(at(&p, 0), 100);
    assert_eq!(at(&p, 11), 100);
    assert!((at(&p, 18) - 160).abs() <= 2, "a mitad del fundido se mezclan: {}", at(&p, 18));
    assert_eq!(at(&p, 30), 220);
    assert_eq!(at(&p, 47), 220, "el último cuadro del plano con fundido no se corta");
    // Si se cambia el plano, el animatic lo refleja sin volver a crearlo.
    assert!(p.open_panel(0, 0, 0));
    p.layers[0].keys.insert(0, sheet(50));
    p.exit_comp().unwrap();
    assert_eq!(at(&p, 0), 50, "el animatic usa el plano vivo");
}
#[test]
fn el_animatic_muestra_cada_plano_en_su_tiempo_y_el_fundido_cruza_los_dos() {
    let sheet = |gray: u8| Arc::new(Drawing { strokes: vec![Stroke::shape(ShapeKind::Rect, [0.0, 0.0], [1280.0, 720.0], [0, 0, 0, 0], 1.0, Some([gray, gray, gray, 255]))], ..Default::default() });
    let mut sb = vec![crate::model::Panel::new(1), crate::model::Panel::new(2)];
    sb[0].dur = 1.0;
    sb[0].drawing = sheet(100);
    sb[1].dur = 1.0;
    sb[1].drawing = sheet(220);
    sb[1].trans = "Fundido".into();
    let mut p = Project::blank(1280, 720, 24, 48);
    p.background = [0, 0, 0, 255];
    p.layers = vec![Layer::new("vacía")];
    p.set_animatic(crate::animatic::build(&sb, 24)).unwrap();
    let at = |f: u32| {
        let img = crate::render::render_frame(&p, f, 0.25).unwrap();
        let px = img.pixel(img.width() / 2, img.height() / 2).unwrap();
        px.red() as i32
    };
    assert_eq!(at(0), 100, "el primer plano al empezar");
    assert_eq!(at(11), 100, "todavía no ha empezado el fundido");
    assert!((at(18) - 160).abs() <= 2, "a mitad del fundido se mezclan: {}", at(18));
    assert_eq!(at(30), 220, "después, solo el segundo plano");
    assert_eq!(at(47), 220);
}

/// De punta a punta con un video sintético: importar, ver los cuadros que tocan al exportar, el sonido en el MP4, guardar y
/// abrir, y negarse a exportar si falta la caché.
#[test]
fn an_imported_video_is_exported_with_its_picture_and_sound() {
    use crate::media::{self, Options};
    let Some((ffmpeg, ffprobe)) = media::tests::tools() else { return };
    let dir = temp_dir("video");
    let src = dir.join("rojo azul.mp4");
    media::tests::make_video(&ffmpeg, &src, 30, true);
    let root = media::cache_root().unwrap();
    let info = media::probe(&ffprobe, &src).unwrap();
    let opt = Options { per_frame: false, base_fps: 24 };
    let done = media::extract(&ffmpeg, &root, &src, &info, opt, &render::Progress::default()).unwrap();
    let huella = done.key.clone();
    let mut p = Project::blank(320, 180, 24, 10);
    p.insert_video(0, 0, crate::model::VideoRef { path: src.to_string_lossy().into_owned(), name: "toma".into(), key: huella.clone(), rate: opt.rate(&info), base_fps: 24, frames: done.frames, audio: done.audio, ..Default::default() });
    assert_eq!((p.length, p.layers[0].out_f), (48, Some(47)));

    let color = |p: &Project, f: u32| {
        let png = dir.join("cuadro.png");
        render::export_png_opts(p, f, 1.0, false, &png).unwrap();
        image::open(&png).unwrap().to_rgb8().get_pixel(160, 90).0
    };
    let red = |c: [u8; 3]| c[0] > 220 && c[1] < 35 && c[2] < 35;
    let blue = |c: [u8; 3]| c[2] > 220 && c[0] < 35 && c[1] < 35;
    let (a, b) = (color(&p, 0), color(&p, 30));
    assert!(red(a) && blue(b), "{a:?} {b:?}");
    // Recortar un segundo: la capa empieza mostrando lo azul.
    let mut cut = p.clone();
    cut.layers[0].trim_in(24, 48, 24.0);
    assert!(blue(color(&cut, 24)));
    // Posición: movido fuera a la derecha, en el centro queda el fondo.
    let mut moved = p.clone();
    moved.layers[0].tracks.set_all(0, &XKey { x: 400.0, ..XKey::default() });
    let c = color(&moved, 0);
    assert!(!red(c) && !blue(c), "{c:?}");

    // Guardar y abrir conserva las dos capas, y el sonido sale de la caché.
    let back = save_and_open(&p, &dir, "video.ltoon");
    assert_eq!(value(&back), value(&p));
    let items = crate::audio::collect(&back);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, media::audio_path(&root, &huella));

    let mut cache = crate::audio::Cache::default();
    cache.load(&items[0].path).unwrap();
    let wav = dir.join("mezcla.wav");
    crate::audio::write_wav(&wav, 48_000, &crate::audio::mix(&items, &cache, 48_000, 0.0, 2.0)).unwrap();
    let mp4 = dir.join("salida.mp4");
    assert_eq!(render::export_video(&back, &ffmpeg, &mp4, 0, 47, 1.0, Some(&wav), None).unwrap(), 48);
    let out = media::probe(&ffprobe, &mp4).unwrap();
    assert!(out.has_audio && (out.duration - 2.0).abs() < 0.15, "{out:?}");
    assert_eq!(media::missing_in_export(&back, 0, 47, true), None);

    // Sin caché no se exporta, y se dice qué capa es.
    std::fs::remove_file(root.join(&huella).join(media::frame_file(10))).unwrap();
    assert_eq!(media::missing_in_export(&back, 0, 47, false).as_deref(), Some("toma"));
    assert_eq!(media::missing_in_export(&back, 20, 47, false), None, "ese tramo está entero");
    std::fs::remove_file(media::audio_path(&root, &huella)).unwrap();
    assert_eq!(media::missing_in_export(&back, 20, 47, true).as_deref(), Some("toma (audio)"));
    assert!(crate::audio::collect(&back).is_empty(), "sin WAV no se usa el original en su lugar");
    finish(&dir);
}
#[test]
fn exporting_a_storyboard_without_animatic_shows_its_panels() {
    let sheet = |gray: u8| Arc::new(Drawing { strokes: vec![Stroke::shape(ShapeKind::Rect, [0.0, 0.0], [1280.0, 720.0], [0, 0, 0, 0], 1.0, Some([gray, gray, gray, 255]))], ..Default::default() });
    let mut p = Project::blank(1280, 720, 24, 8);
    p.layers = vec![Layer::new("vacía")];
    p.storyboard = vec![crate::model::Panel::new(1), crate::model::Panel::new(2)];
    for (i, g) in [100u8, 220].into_iter().enumerate() {
        p.storyboard[i].dur = 1.0;
        assert!(p.open_panel(i, 0, 0));
        p.layers[0].keys.insert(0, sheet(g));
        p.exit_comp().unwrap();
    }
    let gray = |p: &Project, f: u32| crate::render::render_frame(p, f, 0.25).unwrap().pixel(160, 90).unwrap().red();
    let mut out = p.root_clone();
    assert!(out.mount_storyboard_for_export());
    assert_eq!((gray(&out, 0), gray(&out, 30), out.length), (100, 220, 48));
    // Con algo dibujado en la línea de tiempo se exporta eso, sin taparlo con los planos.
    p.layers[0].keys.insert(0, sheet(30));
    assert!(!p.root_clone().mount_storyboard_for_export());
}

#[test]
#[ignore = "comprobación a mano: LEONTOON_PROYECTO=<ruta.ltoon> LEONTOON_SALIDA=<carpeta>"]
fn manual_check_of_a_real_storyboard_export() {
    let (Ok(src), Ok(dir)) = (std::env::var("LEONTOON_PROYECTO"), std::env::var("LEONTOON_SALIDA")) else { return };
    let mut p = read_project(Path::new(&src)).unwrap().root_clone();
    let mounted = p.mount_storyboard_for_export();
    eprintln!("montado={mounted} planos={} cuadros={}", p.storyboard.len(), p.length);
    for i in 0..6 {
        let f = p.length * (2 * i + 1) / 12;
        crate::render::render_frame(&p, f, 0.25).unwrap().save_png(Path::new(&dir).join(format!("cuadro{i}.png"))).unwrap();
    }
}

#[test]
fn several_storyboard_panels_move_duplicate_delete_and_change_together() {
    let mut p = Project::blank(64, 36, 24, 8);
    p.storyboard = (1..=6).map(crate::model::Panel::new).collect();
    for (i, pn) in p.storyboard.iter_mut().enumerate() {
        pn.title = ["a", "b", "c", "d", "e", "f"][i].into();
    }
    let names = |p: &Project| p.storyboard.iter().map(|x| x.title.replace(" copia", "'")).collect::<String>();
    // Discontinuos juntos delante del primero, y de vuelta al final.
    assert_eq!((p.move_panels(&[2, 4], 0), names(&p)), (vec![0, 1], "ceabdf".into()));
    assert_eq!((p.move_panels(&[0, 1], 6), names(&p)), (vec![4, 5], "abdfce".into()));
    assert_eq!((p.step_panels(&[0, 2], false), names(&p)), (vec![0, 1], "adbfce".into()));
    assert_eq!((p.step_panels(&[0, 1], true), names(&p)), (vec![1, 2], "badfce".into()));
    assert_eq!((p.duplicate_panels(&[1, 3]), names(&p)), (vec![2, 5], "baa'dff'ce".into()));
    assert!(p.remove_panels(&[2, 5]));
    assert_eq!(names(&p), "badfce");
    let before = p.storyboard[0].clone();
    p.storyboard[0].dur = 7.0;
    p.storyboard[0].action = "corre".into();
    p.storyboard[0].title = "z".into();
    p.spread_panel_changes(0, &before, &[0, 2]);
    assert_eq!((p.storyboard[2].dur, p.storyboard[2].action.as_str(), names(&p).as_str()), (7.0, "corre", "zadfce"));
    assert_ne!(p.storyboard[1].dur, 7.0);
}

#[test]
fn several_montage_layers_move_together_and_locked_ones_stay() {
    let mut p = Project::blank(64, 36, 24, 48);
    while p.layers.len() < 3 {
        p.layers.push(p.layers[0].clone());
    }
    for (l, f) in p.layers.iter_mut().zip([4, 10, 20]) {
        l.in_f = f;
        l.keys.clear();
        l.link = None;
    }
    let ins = |p: &Project| p.layers.iter().take(3).map(|l| l.in_f).collect::<Vec<_>>();
    assert_eq!((p.shift_layers(&[0, 2], 5), ins(&p)), ((5, false), vec![9, 10, 25]));
    // Hacia atrás frena la que primero llega al principio y las demás conservan su distancia.
    let (d, _) = p.shift_layers(&[0, 2], -1000);
    assert_eq!((ins(&p)[0] as i32, ins(&p)[2] as i32), (9 + d, 25 + d));
    let before = ins(&p);
    p.layers[1].locked = true;
    assert_eq!(p.shift_layers(&[1, 2], 3), (3, true));
    assert_eq!(ins(&p), vec![before[0], before[1], before[2] + 3]);
}

#[test]
fn a_longer_animatic_shot_keeps_its_drawing_and_its_duration_can_be_edited() {
    let mut p = Project::blank(64, 36, 24, 24);
    p.storyboard = (1..=3).map(crate::model::Panel::new).collect();
    for x in &mut p.storyboard {
        x.dur = 1.0;
    }
    let built = p.build_animatic();
    p.length = built.length;
    let at = p.set_animatic(built).unwrap();
    let id = p.layers[at].precomp.unwrap();
    assert_eq!(p.panel_clip_frames(1), Some((24, 24)));
    // Alargar desde el panel: la barra crece, lo siguiente se corre y la duración total acompaña.
    p.set_panel_duration(1, 96);
    assert_eq!(p.panel_clip_frames(1), Some((24, 96)));
    assert_eq!(p.panel_clip_frames(2), Some((120, 24)));
    assert_eq!((p.comp(id).unwrap().length, p.storyboard[1].dur), (144, 4.0));
    assert!(p.comp(p.storyboard[1].comp.unwrap()).unwrap().length >= 96);
}

#[test]
fn the_extended_part_of_a_shot_is_not_blank() {
    let mut p = Project::blank(64, 36, 24, 24);
    p.storyboard = vec![crate::model::Panel::new(1)];
    p.storyboard[0].dur = 1.0;
    let mut d = Drawing::default();
    d.strokes.push(stroke(vec![[4.0, 18.0], [60.0, 18.0]], Vec::new(), None, [0, 0, 0, 255], 10.0));
    p.set_panel_drawing(0, d);
    let built = p.build_animatic();
    p.length = built.length;
    let at = p.set_animatic(built).unwrap();
    let id = p.layers[at].precomp.unwrap();
    p.length = 200;
    p.layers[at].out_f = None;
    p.enter_comp_id(id, 0, 0);
    let clip = p.layers.iter().position(|l| l.precomp.is_some()).unwrap();
    p.layers[clip].out_f = Some(150);
    p.length = 151;
    let px = |f| crate::render::render_frame(&p, f, 1.0).unwrap().data().to_vec();
    let first = px(0);
    assert!(first.chunks(4).any(|c| c[0] < 100), "el dibujo se ve al principio");
    assert_eq!(px(140), first, "y sigue viéndose en la parte alargada");
}
