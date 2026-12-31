//! Edición: fotogramas, capas, claves de animación, gestos sobre el lienzo, atajos y reproducción.

use super::*;
use std::sync::Arc;

impl LeonApp {
    // ---------- Fotogramas y capas ----------

    pub(super) fn locked(&mut self) -> bool {
        if self.layer().locked {
            self.say("La capa está bloqueada: desbloquéala con el candado del Xsheet");
            true
        } else {
            false
        }
    }

    pub(super) fn add_key(&mut self, copy: bool) {
        if self.locked() {
            return;
        }
        let f = self.frame;
        let layer = self.layer();
        let target = if layer.keys.contains_key(&f) { f + 1 } else { f };
        if layer.keys.contains_key(&target) {
            self.say(format!("Ya hay un dibujo en el fotograma {}", target + 1));
            self.frame = target.min(self.project.length - 1);
            return;
        }
        // «Duplicar» hace una copia suelta: editarla no toca el original.
        let d = if copy { layer.drawing_at(f).map(|d| Drawing { share: 0, ..d.clone() }).unwrap_or_default() } else { Drawing::default() };
        self.checkpoint();
        if target >= self.project.length {
            self.project.length = target + 1;
        }
        self.project.layers[self.cl].keys.insert(target, Arc::new(d));
        self.frame = target;
        self.say(if copy {
            format!("Dibujo duplicado en el fotograma {}", target + 1)
        } else {
            format!("Dibujo nuevo en el fotograma {}", target + 1)
        });
    }

    pub(super) fn delete_key(&mut self) {
        if self.locked() {
            return;
        }
        let f = self.frame;
        let sel = self.frame_sel();
        if !sel.is_empty() {
            // Con varios elegidos se quitan todos, y cada hueco lo cubre el dibujo anterior, como al borrar uno.
            self.checkpoint();
            let keys = &mut self.project.layers[self.cl].keys;
            keys.retain(|k, _| !sel.contains(k));
            self.fsel.clear();
            self.sel = None;
            self.say(format!("{} dibujo(s) eliminado(s)", sel.len()));
        } else if let Some(k) = self.layer().key_at_or_before(f) {
            // Se borra el dibujo que se ve, aunque el cabezal esté en mitad de su duración.
            self.checkpoint();
            self.project.layers[self.cl].keys.remove(&k);
            self.say(format!("Dibujo del fotograma {} eliminado", k + 1));
        } else {
            self.say("No hay ningún dibujo aquí");
        }
    }

    pub(super) fn clear_drawing(&mut self) {
        if self.locked() {
            return;
        }
        let f = self.frame;
        if self.layer().drawing_at(f).map_or(true, |d| d.is_empty()) {
            self.say("El dibujo ya está vacío");
            return;
        }
        self.checkpoint();
        if let Some(mut d) = self.project.layers[self.cl].drawing_at_mut(f) {
            d.strokes.clear();
            d.raster = None;
        }
        self.say("Dibujo vaciado");
    }

    pub(super) fn insert_frame(&mut self) {
        if self.locked() {
            return;
        }
        self.checkpoint();
        let f = self.frame;
        self.project.layers[self.cl].insert_frame(f);
        self.say("Fotograma insertado: el dibujo dura un fotograma más");
    }

    pub(super) fn remove_frame(&mut self) {
        if self.locked() {
            return;
        }
        self.checkpoint();
        let f = self.frame;
        self.project.layers[self.cl].remove_frame(f);
        self.say("Fotograma quitado");
    }

    pub(super) fn paste_drawing(&mut self) {
        let Some(d) = self.clipboard.clone() else {
            self.say("Primero copia un dibujo");
            return;
        };
        if self.locked() {
            return;
        }
        self.checkpoint();
        let f = self.frame;
        self.project.layers[self.cl].keys.insert(f, Arc::new(Drawing { share: 0, ..d }));
        self.say(format!("Dibujo pegado en el fotograma {}", f + 1));
    }

    /// En una capa de mapa de bits, pega la imagen del portapapeles centrada en la escena
    /// (reducida si no cabe). Devuelve `true` si había una imagen que pegar.
    pub(super) fn paste_image(&mut self) -> bool {
        let Ok(mut cb) = arboard::Clipboard::new() else { return false };
        let Ok(img) = cb.get_image() else { return false };
        // Una imagen que ya estaba en el portapapeles cuando se copió un dibujo dentro del programa no cuenta: manda el dibujo.
        if self.clip_stale == Some(image_hash(&img.bytes)) {
            return false;
        }
        let bitmap = self.layer().kind == LayerKind::Bitmap;
        if bitmap && self.locked() {
            return true;
        }
        let (iw, ih) = (img.width as u32, img.height as u32);
        // arboard entrega RGBA sin premultiplicar; tiny-skia lo quiere premultiplicado.
        let mut data = Vec::with_capacity(img.bytes.len());
        for p in img.bytes.chunks_exact(4) {
            let a = p[3] as u32;
            data.extend([0, 1, 2].map(|c| ((p[c] as u32 * a + 127) / 255) as u8));
            data.push(p[3]);
        }
        let Some(src) = tiny_skia::IntSize::from_wh(iw, ih).and_then(|s| tiny_skia::Pixmap::from_vec(data, s)) else {
            self.say("La imagen del portapapeles no es válida");
            return true;
        };
        let (w, h) = (self.project.width, self.project.height);
        // Sobre una capa que no es de mapa de bits, la imagen va a una capa de mapa de bits nueva sobre la actual.
        self.checkpoint();
        if !bitmap {
            self.lsel.clear();
            let name = self.unique_layer_name(LayerKind::Bitmap.label());
            let mut l = Layer::new(name);
            l.kind = LayerKind::Bitmap;
            self.project.layers.insert(self.cl, l);
            self.sel = None;
        }
        let s = (w as f32 / iw as f32).min(h as f32 / ih as f32).min(1.0);
        let (tx, ty) = ((w as f32 - iw as f32 * s) / 2.0, (h as f32 - ih as f32 * s) / 2.0);
        let f = self.frame;
        let layer = &mut self.project.layers[self.cl];
        if layer.drawing_at(f).is_none() {
            layer.keys.insert(f, Default::default());
        }
        if let Some(mut d) = layer.drawing_at_mut(f) {
            let r = d.raster.get_or_insert_with(|| Arc::new(crate::raster::Raster::new(w, h)));
            let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
            let t = tiny_skia::Transform::from_translate(tx, ty).pre_scale(s, s);
            Arc::make_mut(r).edit(|pm| pm.draw_pixmap(0, 0, src.as_ref(), &paint, t, None));
            self.changed = true;
        }
        self.rsel = Some((self.layer().name.clone(), [tx as i32, ty as i32, (tx + iw as f32 * s).ceil() as i32, (ty + ih as f32 * s).ceil() as i32]));
        self.say(format!("Imagen pegada ({iw}×{ih})"));
        true
    }

    fn unique_layer_name(&self, base: &str) -> String {
        let mut n = self.project.layers.len() + 1;
        loop {
            let name = format!("{base} {n}");
            if !self.project.layers.iter().any(|l| l.name == name) {
                return name;
            }
            n += 1;
        }
    }

    pub(super) fn add_layer(&mut self) {
        self.checkpoint();
        self.lsel.clear();
        let name = self.unique_layer_name("Capa");
        self.project.layers.insert(self.cl, Layer::new(name.clone()));
        self.say(format!("Capa «{name}» creada"));
    }

    /// Crea una capa del tipo elegido en el menú Mayús+A y la inserta sobre la actual.
    pub(super) fn add_layer_kind(&mut self, kind: LayerKind) {
        // Una capa de audio se crea eligiendo el archivo de sonido.
        if kind == LayerKind::Audio {
            self.import_audio();
            return;
        }
        // Y una de video, eligiendo el video (llega con su capa de audio).
        if kind == LayerKind::Video {
            self.import_video();
            return;
        }
        self.checkpoint();
        self.lsel.clear();
        let name = self.unique_layer_name(kind.label());
        let mut l = Layer::new(name.clone());
        l.kind = kind;
        if kind == LayerKind::Solid {
            // Fondo opaco del color activo.
            l.solid = rgba(self.color);
            l.solid[3] = 255;
            l.opacity = 1.0;
        }
        match kind {
            LayerKind::TimeCode => l.tc = Some(crate::model::TimeCodeParams::default()),
            LayerKind::Text => l.text = Some(crate::model::TextParams { text: "Texto".into(), anchor: 4, ..Default::default() }),
            LayerKind::Camera => {
                l.is3d = true;
                l.depth = -crate::model::CAM_DIST;
            }
            LayerKind::Light => {
                l.is3d = true;
                l.depth = -600.0;
                l.tracks.set(Prop::Position, 0, [0.0, -300.0], Interp::Linear);
            }
            _ => {}
        }
        if kind == LayerKind::Collection {
            l.uid = self.project.next_uid();
        }
        if kind == LayerKind::TimeCode {
            // El Time Code va arriba de todo.
            self.project.layers.insert(0, l);
            self.cl = 0;
        } else if kind == LayerKind::Solid {
            // Un fondo va debajo de todo.
            self.project.layers.push(l);
            self.cl = self.project.layers.len() - 1;
        } else {
            self.project.layers.insert(self.cl, l);
        }
        self.sel = None;
        if kind == LayerKind::Camera {
            self.say(format!("Cámara «{name}» creada: se ve y se mueve en la vista 3D (Ctrl+3)"));
        } else if kind == LayerKind::StopMotion {
            // Abre el panel N en la pestaña Ítem, donde se elige la carpeta de la secuencia.
            self.show_n = true;
            self.n_tab = 0;
            self.say(format!("Capa Stop Motion «{name}» creada: elige la carpeta de la secuencia en el panel N"));
        } else if kind.pending() {
            self.say(format!("Capa «{name}» ({}) creada. Su efecto en la escena queda pendiente.", kind.label()));
        } else {
            self.say(format!("Capa agregada: «{name}» ({})", kind.label()));
        }
    }

    /// Mete la capa actual en una colección nueva (Ctrl+G), dentro de la misma colección que ella si estaba en una.
    pub(super) fn group_current(&mut self) {
        let sel = self.selected_layers();
        self.checkpoint();
        self.lsel.clear();
        if let Some(ci) = self.project.group_layers(&sel) {
            self.cl = ci + 1;
            let name = self.project.layers[ci].name.clone();
            if sel.len() > 1 {
                self.say(format!("Colección «{name}» creada con {} capas dentro", sel.len()));
            } else {
                self.say(format!("Colección «{name}» creada con la capa dentro"));
            }
        }
    }

    /// Deshace la colección de la capa actual (o la actual, si lo es) y deja sus capas sueltas (Ctrl+Mayús+G).
    pub(super) fn ungroup_current(&mut self) {
        let ci = if self.layer().kind == LayerKind::Collection { Some(self.cl) } else { self.project.collection_of(self.cl) };
        let Some(ci) = ci else {
            self.say("La capa actual no está en ninguna colección");
            return;
        };
        self.checkpoint();
        self.lsel.clear();
        let name = self.project.layers[ci].name.clone();
        if let Some(n) = self.project.ungroup(ci) {
            self.cl = n;
            self.sel = None;
            self.say(format!("Colección «{name}» deshecha: sus capas quedan sueltas"));
        }
    }

    /// Mueve la capa li a la colección ci.
    pub(super) fn move_to_collection(&mut self, li: usize, ci: usize) {
        self.checkpoint();
        self.lsel.clear();
        if let Some(n) = self.project.move_to_collection(li, ci) {
            self.cl = n;
        }
    }

    /// Saca la capa li de su colección.
    pub(super) fn leave_collection(&mut self, li: usize) {
        self.checkpoint();
        self.lsel.clear();
        if let Some(n) = self.project.leave_collection(li) {
            self.cl = n;
        }
    }

    pub(super) fn duplicate_layer(&mut self) {
        self.checkpoint();
        self.lsel.clear();
        let mut l = self.layer().clone();
        l.name = format!("{} copia", l.name);
        l.uid = 0; // la copia es otra capa: se le dará su propio identificador si hace falta
        l.link = None;
        self.project.layers.insert(self.cl, l);
        self.say("Capa duplicada");
    }

    pub(super) fn delete_layer(&mut self) {
        if self.project.layers.len() <= 1 {
            self.say("El proyecto necesita al menos una capa");
            return;
        }
        self.checkpoint();
        self.lsel.clear();
        self.project.release_children(self.cl);
        self.project.release_members(self.cl);
        // Su pareja se queda, ya suelta.
        self.project.unlink(self.cl);
        let l = self.project.layers.remove(self.cl);
        self.cl = self.cl.min(self.project.layers.len() - 1);
        self.sel = None;
        self.say(format!("Capa «{}» eliminada", l.name));
    }

    /// Mueve la capa `from` al sitio `to` (0 = la de más arriba).
    pub(super) fn move_layer_to(&mut self, from: usize, to: usize) {
        let n = self.project.layers.len();
        if from >= n || to >= n || from == to {
            return;
        }
        self.checkpoint();
        self.lsel.clear();
        let l = self.project.layers.remove(from);
        self.project.layers.insert(to, l);
        // Las capas de una colección se quedan juntas, debajo de ella.
        let map = self.project.normalize_groups();
        self.cl = map[to];
        self.sel = None;
    }

    pub(super) fn move_layer(&mut self, up: bool) {
        let to = if up { self.cl.checked_sub(1) } else { Some(self.cl + 1) };
        if let Some(to) = to {
            self.move_layer_to(self.cl, to);
        }
    }

    // ---------- Claves de animación ----------

    /// Fija claves en el fotograma actual. Con `t`, solo en las propiedades que cambian respecto a lo que se ve ahora (así
    /// mover una capa anima solo la posición); sin él, en todas las propiedades con los valores de ahora.
    pub(super) fn set_xkey(&mut self, t: Option<XKey>) {
        if self.locked() {
            return;
        }
        let f = self.frame;
        let had = self.layer().tracks.has_key_at(f);
        let now = self.layer().transform_at(f);
        match t {
            Some(t) => self.project.layers[self.cl].tracks.set_changed(f, &t, &now),
            None => self.project.layers[self.cl].tracks.set_all(f, &now),
        }
        if !had {
            self.say(format!("Clave de animación en el fotograma {}", f + 1));
        }
    }

    /// Cronómetro de una propiedad: si está animada la deja sin animar; si no, la anima con una clave en el cuadro actual.
    pub(super) fn toggle_stopwatch(&mut self, p: Prop) {
        if self.locked() {
            return;
        }
        let f = self.frame;
        let now = self.layer().transform_at(f);
        let l = &mut self.project.layers[self.cl];
        if l.tracks.has(p) {
            l.tracks.clear_prop(p);
            self.say(format!("{}: sin animar", p.name()));
        } else {
            l.tracks.set(p, f, p.of(&now), now.i);
            self.say(format!("{}: animada desde el fotograma {}", p.name(), f + 1));
        }
    }

    pub(super) fn delete_xkey(&mut self) {
        let f = self.frame;
        if self.project.layers[self.cl].tracks.remove_at(f) {
            self.say("Clave borrada");
        } else {
            self.say("No hay clave en este fotograma");
        }
    }
    pub(super) fn jump_xkey(&mut self, next: bool) {
        let f = self.frame;
        let l = self.layer();
        let k = if next { l.tracks.next_frame(f) } else { l.tracks.prev_frame(f) };
        match k {
            Some(k) => {
                self.playing = false;
                self.frame = k.min(self.project.length - 1);
            }
            None => self.say("No hay más claves en esa dirección"),
        }
    }

    pub(super) fn mark_range(&mut self, start: bool) {
        let f = self.frame;
        let last = self.project.length - 1;
        let (a, b) = self.project.range.unwrap_or((0, last));
        self.project.range = Some(if start { (f, b.max(f)) } else { (a.min(f), f) });
        let (a, b) = self.project.range.unwrap();
        self.say(format!("Rango de reproducción: fotogramas {} a {}", a + 1, b + 1));
    }

    // ---------- Reproducción ----------

    #[allow(dead_code)]
    pub(super) fn set_frame(&mut self, f: i64) {
        let len = self.project.length as i64;
        self.frame = f.clamp(0, len - 1) as u32;
    }

    pub(super) fn step(&mut self, d: i64) {
        self.playing = false;
        let len = self.project.length as i64;
        self.frame = (self.frame as i64 + d).rem_euclid(len) as u32;
    }

    pub(super) fn play_bounds(&self) -> (u32, u32) {
        let last = self.project.length - 1;
        match self.sm_play_range.or(self.project.range) {
            Some((a, b)) => (a.min(last), b.min(last)),
            None => (0, last),
        }
    }

    pub(super) fn toggle_play(&mut self) {
        if self.story_time() {
            self.toggle_story_play();
            return;
        }
        self.playing = !self.playing;
        self.play_accum = 0.0;
        let (a, b) = self.play_bounds();
        if self.playing && (self.frame >= b || self.frame < a) {
            self.frame = a;
        }
        // Con audios en el proyecto, suenan al reproducir; al pausar, se callan.
        if self.playing {
            self.audio_start();
        } else {
            self.audio_stop();
        }
    }

    /// Un paso de la escalera de zoom, centrado en la vista.
    pub(super) fn zoom_step(&mut self, dir: i32) {
        let f = zoom_ladder_step(self.zoom, dir) / self.zoom;
        self.zoom_by(f);
    }

    pub(super) fn zoom_by(&mut self, f: f32) {
        let z = (self.zoom * f).clamp(ZOOM_LADDER[0] / 100.0, ZOOM_LADDER[ZOOM_LADDER.len() - 1] / 100.0);
        let real = z / self.zoom;
        self.zoom = z;
        self.pan *= real;
    }

    pub(super) fn advance_playback(&mut self, ctx: &egui::Context) {
        if self.story_time() {
            self.advance_story(ctx);
            return;
        }
        if !self.playing {
            // Cualquier forma de parar (pausa, cuadro a cuadro, salto) calla el audio.
            if self.audio.on {
                self.audio_stop();
            }
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        self.play_accum += dt;
        let step = 1.0 / self.project.fps.max(1) as f64;
        let (a, b) = self.play_bounds();
        while self.play_accum >= step {
            self.play_accum -= step;
            if self.frame >= b {
                if self.loop_play {
                    self.frame = a;
                } else {
                    self.playing = false;
                    break;
                }
            } else {
                self.frame += 1;
            }
        }
        if self.audio.on {
            self.audio_follow();
        }
        ctx.request_repaint();
    }

    // ---------- Gestos sobre el lienzo ----------

    /// Punto de la escena → punto dentro del dibujo de la capa actual (deshace su animación).
    pub(super) fn local(&self, p: [f32; 2]) -> [f32; 2] {
        let t = self.project.effective_at(self.cl, self.frame);
        if t.is_identity() {
            p
        } else {
            t.invert(self.project.width as f32, self.project.height as f32, p)
        }
    }

    pub(super) fn begin_gesture(&mut self, scene: [f32; 2], shift: bool, command: bool) {
        if self.tool.pending() {
            self.say(format!("{}: pendiente.", self.tool.name()));
            return;
        }
        if self.tool == Tool::Camera {
            self.camera_begin(scene, shift, command);
            return;
        }
        if self.tool == Tool::Picker {
            self.gesture = Some(Gesture::Pick);
            self.pick(scene);
            return;
        }
        if self.tool.is_view() {
            return;
        }
        if let Some(why) = self.tool.layer_block(self.layer().kind) {
            self.say(why);
            return;
        }
        let (locked, visible, base, shown) = {
            let l = self.layer();
            (l.locked, l.visible, l.transform_at(self.frame), l.key_at_or_before(self.frame))
        };
        if locked {
            self.say("La capa está bloqueada: desbloquéala con el candado del Xsheet");
            return;
        }
        if !visible {
            self.say("La capa está oculta: muéstrala con el ojo del Xsheet");
            return;
        }
        if self.tool == Tool::Anchor {
            self.pre = Some(self.project.clone());
            self.changed = false;
            let pivot = self.project.pivot_at(self.cl, self.frame);
            self.gesture = Some(Gesture::Anchor { start: scene, pivot, base: self.project.layers[self.cl].tracks.clone() });
            return;
        }
        if (self.obj_mode && self.tool == Tool::Select) || self.tool == Tool::RotateObj {
            self.pre = Some(self.project.clone());
            self.changed = false;
            let mode = if self.tool == Tool::RotateObj || shift { 1 } else if command { 2 } else { 0 };
            self.gesture = Some(Gesture::Animate { start: scene, base, mode });
            return;
        }
        if let Some(k) = shown {
            if k != self.frame && matches!(self.tool, Tool::Brush | Tool::Vector | Tool::Shape) {
                self.say(format!("Estás dibujando en el dibujo del fotograma {}. Pulsa N si quieres un dibujo nuevo aquí.", k + 1));
            }
        }
        let p = self.local(scene);
        self.pre = Some(self.project.clone());
        self.changed = false;
        let mut color = rgba(self.color);
        color[3] = (color[3] as f32 * self.stroke_opacity).round() as u8;
        let g = match self.tool {
            Tool::Brush | Tool::Vector => {
                let width = if self.tool == Tool::Brush { self.brush_size } else { self.pencil_size };
                // El Lápiz vectorial guarda la presión de cada punto y su propio estilo en el trazo (edición no destructiva).
                let pencil = self.tool == Tool::Vector;
                let (pressure, style) = if pencil { (vec![self.cur_pen().pressure], Some(self.vstyle.clone().clamped())) } else { (Vec::new(), None) };
                Gesture::Paint {
                    stroke: Stroke { kind: ShapeKind::Free, points: vec![p], color, width, closed: false, fill: None, pressure, style, original: None, nodes: None },
                    smooth: p,
                    last_raw: p,
                }
            }
            Tool::Shape => {
                let kind = self.shape_kind;
                let fill = if self.fill_shapes { Some(rgba(self.fill_color)) } else { None };
                Gesture::Shape { kind, start: p, stroke: Stroke::shape(kind, p, p, color, self.shape_width, fill) }
            }
            Tool::Eraser => {
                self.erase_segment(p, p);
                Gesture::Erase { last: p }
            }
            Tool::Fill => {
                self.fill_at(p);
                self.finish_gesture();
                return;
            }
            Tool::Pen => match self.pen_begin(p) {
                Some(g) => g,
                None => {
                    self.pre = None;
                    return;
                }
            },
            Tool::Select => self.select_begin(p, shift, command),
            _ => {
                self.pre = None;
                return;
            }
        };
        // Pincel sobre una capa de mapa de bits: lo pinta el motor de pinceles (marcas con dureza,
        // espaciado, flujo, redondez y ángulo) en lugar de estampar el trazo vectorial.
        self.brush_live = None;
        self.brush_tex = None;
        if self.tool == Tool::Brush && self.layer().kind == LayerKind::Bitmap {
            let seed = (self.now * 1000.0) as u64 ^ self.frame_no.wrapping_mul(2_654_435_761);
            let spec = self.brush_spec([color[0], color[1], color[2]], self.brush_size, seed);
            let mut ls = crate::brush::LiveStroke::new(self.project.width, self.project.height, spec);
            ls.push_with(p, self.cur_pen());
            self.brush_live = Some(ls);
        }
        self.gesture = Some(g);
    }

    /// Lee la presión del lápiz de los eventos táctiles (egui no da inclinación). Sin lápiz, 1.
    pub(super) fn read_pen(&mut self, ctx: &egui::Context) {
        let touches: Vec<(egui::TouchPhase, Option<f32>)> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Touch { phase, force, .. } = e { Some((*phase, *force)) } else { None }).collect());
        (self.pen_pressure, self.pen_last) = track_pen(self.pen_pressure, self.pen_last, &touches);
    }

    /// La presión del último punto de un trazo (el del cierre): la que tenía el lápiz justo antes de levantarse. Al levantarlo
    /// el evento táctil de fin pone `pen_pressure` en 1, y con ese valor el último punto dejaba un punto grande al final.
    pub(super) fn release_pen(&self) -> crate::brush::Pen {
        crate::brush::Pen { pressure: if self.pressure { self.pen_last } else { 1.0 }, tilt: 1.0 }
    }

    /// Entrada del lápiz para el motor de pinceles (con el interruptor «Presión»).
    pub(super) fn cur_pen(&self) -> crate::brush::Pen {
        crate::brush::Pen { pressure: if self.pressure { self.pen_pressure } else { 1.0 }, tilt: 1.0 }
    }

    /// Termina el trazo del motor de pinceles: lo compone sobre la capa con la opacidad del trazo.
    fn commit_live(&mut self, ls: crate::brush::LiveStroke) {
        let f = self.frame;
        let (w, h) = (self.project.width, self.project.height);
        let layer = &mut self.project.layers[self.cl];
        if layer.drawing_at(f).is_none() {
            layer.keys.insert(f, Default::default());
        }
        if let Some(mut d) = layer.drawing_at_mut(f) {
            let r = d.raster.get_or_insert_with(|| Arc::new(crate::raster::Raster::new(w, h)));
            ls.finish_into(Arc::make_mut(r));
            self.changed = true;
        }
    }

    /// Relleno: la forma cerrada de más arriba que contiene el punto toma el color actual.
    fn fill_at(&mut self, p: [f32; 2]) {
        let f = self.frame;
        let color = rgba(self.color);
        if self.layer().kind == LayerKind::Bitmap {
            self.say("El relleno en capas de mapa de bits está pendiente: dibuja la forma con pincel o usa una capa vectorial");
            return;
        }
        let Some(mut d) = self.project.layers[self.cl].drawing_at_mut(f) else {
            self.say("No hay dibujo aquí para rellenar");
            return;
        };
        let hit = d.strokes.iter_mut().rev().find(|s| s.closed && s.points.len() >= 3 && crate::model::point_in_polygon(p, &s.points));
        let filled = hit.map(|s| s.fill = Some(color)).is_some();
        // Se suelta el dibujo antes de avisar: ahí reciben el cambio sus otros usos.
        drop(d);
        if filled {
            self.changed = true;
            self.say("Forma rellenada");
        } else {
            self.say("Haz clic dentro de una forma cerrada (rectángulo, elipse o trazo que vuelva a su inicio)");
        }
    }

    fn erase_segment(&mut self, a: [f32; 2], b: [f32; 2]) {
        let r = self.eraser_size * 0.5;
        let f = self.frame;
        let size = self.eraser_size;
        let bitmap = self.layer().kind == LayerKind::Bitmap;
        let Some(mut d) = self.project.layers[self.cl].drawing_at_mut(f) else { return };
        if bitmap {
            // Mapa de bits: el borrador quita píxeles.
            if let Some(ra) = d.raster.as_mut() {
                crate::render::erase_segment(Arc::make_mut(ra), a, b, size);
                self.changed = true;
            }
            return;
        }
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let n = (len / (r * 0.5).max(0.5)).ceil().max(1.0) as usize;
        let mut changed = false;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            if d.erase([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], r) {
                changed = true;
            }
        }
        if changed {
            self.changed = true;
        }
    }

    fn pick(&mut self, scene: [f32; 2]) {
        let f = self.frame;
        let (w, h) = (self.project.width as f32, self.project.height as f32);
        for l in &self.project.layers {
            if !l.visible {
                continue;
            }
            let p = l.transform_at(f).invert(w, h, scene);
            if let Some(c) = l.drawing_at(f).and_then(|d| d.pick(p)) {
                self.color = c32(c);
                return;
            }
        }
        self.color = c32(self.project.background);
    }

    pub(super) fn continue_gesture(&mut self, scene: [f32; 2], shift: bool) {
        let p = self.local(scene);
        let min_step = 0.8 / self.zoom;
        let smoothing = self.smoothing;
        match self.gesture.take() {
            Some(Gesture::Paint { mut stroke, mut smooth, .. }) => {
                let k = 1.0 - smoothing.clamp(0.0, 0.95);
                smooth = [smooth[0] + (p[0] - smooth[0]) * k, smooth[1] + (p[1] - smooth[1]) * k];
                let last = *stroke.points.last().unwrap();
                if ((smooth[0] - last[0]).powi(2) + (smooth[1] - last[1]).powi(2)).sqrt() >= min_step {
                    stroke.points.push(smooth);
                    let pen = self.cur_pen();
                    if stroke.style.is_some() {
                        stroke.pressure.push(pen.pressure);
                    }
                    if let Some(ls) = &mut self.brush_live {
                        ls.push_with(smooth, pen);
                    }
                }
                self.gesture = Some(Gesture::Paint { stroke, smooth, last_raw: p });
            }
            Some(Gesture::Shape { kind, start, mut stroke }) => {
                let mut end = p;
                if shift {
                    let (dx, dy) = (p[0] - start[0], p[1] - start[1]);
                    if kind == ShapeKind::Line {
                        let ang = dy.atan2(dx);
                        let snap = (ang / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                        let len = (dx * dx + dy * dy).sqrt();
                        end = [start[0] + len * snap.cos(), start[1] + len * snap.sin()];
                    } else {
                        let s = dx.abs().max(dy.abs());
                        end = [start[0] + s * dx.signum(), start[1] + s * dy.signum()];
                    }
                }
                let (pts, closed) = crate::model::shape_points(kind, start, end);
                stroke.points = pts;
                stroke.closed = closed;
                self.gesture = Some(Gesture::Shape { kind, start, stroke });
            }
            Some(Gesture::Erase { last }) => {
                self.erase_segment(last, p);
                self.gesture = Some(Gesture::Erase { last: p });
            }
            Some(Gesture::Move { last }) if self.rdrag.is_some() => {
                self.rsel_move(last, p);
                self.gesture = Some(Gesture::Move { last: p });
            }
            Some(Gesture::Move { last }) => {
                let (dx, dy) = (p[0] - last[0], p[1] - last[1]);
                if (dx != 0.0 || dy != 0.0) && self.transform_picked(|s| s.translate(dx, dy)) {
                    self.changed = true;
                }
                self.gesture = Some(Gesture::Move { last: p });
            }
            Some(Gesture::PenNode { idx }) => {
                self.pen_drag(idx, p);
                self.gesture = Some(Gesture::PenNode { idx });
            }
            Some(Gesture::NodeDrag { idx, part }) => {
                self.node_drag(idx, part, p);
                self.gesture = Some(Gesture::NodeDrag { idx, part });
            }
            Some(g @ (Gesture::Marquee { .. } | Gesture::SelScale { .. } | Gesture::SelRotate { .. })) => {
                let g = self.select_continue(g, p);
                self.gesture = Some(g);
            }
            Some(Gesture::Animate { start, base, mode }) => {
                let (dx, dy) = (scene[0] - start[0], scene[1] - start[1]);
                let mut t = base;
                match mode {
                    1 => {
                        // Girar no mueve el punto de anclaje: es el centro del ángulo.
                        let c = self.project.pivot_at(self.cl, self.frame);
                        let a0 = (start[1] - c[1]).atan2(start[0] - c[0]);
                        let a1 = (scene[1] - c[1]).atan2(scene[0] - c[0]);
                        t.r = base.r + (a1 - a0).to_degrees();
                    }
                    2 => t.s = (base.s * (1.0 + (dx - dy) * 0.004)).clamp(0.05, 20.0),
                    _ => {
                        t.x = base.x + dx;
                        t.y = base.y + dy;
                    }
                }
                if t != base {
                    self.project.layers[self.cl].tracks.set_changed(self.frame, &t, &base);
                    self.changed = true;
                }
                self.gesture = Some(Gesture::Animate { start, base, mode });
            }
            Some(Gesture::Anchor { start, pivot, base }) => {
                // Siempre desde las pistas de partida: así no se acumulan redondeos y volver al inicio no cambia nada.
                self.project.layers[self.cl].tracks = base.clone();
                let to = [pivot[0] + scene[0] - start[0], pivot[1] + scene[1] - start[1]];
                if scene != start {
                    self.project.move_pivot(self.cl, self.frame, to);
                }
                self.changed = self.project.layers[self.cl].tracks != base;
                self.gesture = Some(Gesture::Anchor { start, pivot, base });
            }
            Some(g @ Gesture::Camera { .. }) => {
                self.gesture = Some(g);
                self.camera_continue(scene);
            }
            Some(Gesture::Pick) => {
                self.pick(scene);
                self.gesture = Some(Gesture::Pick);
            }
            None => {}
        }
    }

    fn commit_stroke(&mut self, s: Stroke) {
        let f = self.frame;
        let (w, h) = (self.project.width, self.project.height);
        let layer = &mut self.project.layers[self.cl];
        let bitmap = layer.kind == LayerKind::Bitmap;
        if layer.drawing_at(f).is_none() {
            layer.keys.insert(f, Default::default());
        }
        if let Some(mut d) = layer.drawing_at_mut(f) {
            if bitmap {
                // Capa de mapa de bits: el trazo se pinta en los píxeles.
                let r = d.raster.get_or_insert_with(|| Arc::new(crate::raster::Raster::new(w, h)));
                crate::render::stamp_stroke(Arc::make_mut(r), &s);
            } else {
                d.strokes.push(s);
            }
            self.changed = true;
        }
    }

    pub(super) fn finish_gesture(&mut self) {
        match self.gesture.take() {
            Some(Gesture::Paint { mut stroke, last_raw, .. }) if self.brush_live.is_some() => {
                // Capa de mapa de bits con el motor de pinceles.
                let pen = self.release_pen();
                if let Some(mut ls) = self.brush_live.take() {
                    if stroke.points.len() > 1 {
                        ls.push_with(last_raw, pen);
                    }
                    self.commit_live(ls);
                }
                self.brush_tex = None;
                stroke.points.clear();
            }
            Some(Gesture::Paint { mut stroke, last_raw, .. }) => {
                let last = *stroke.points.last().unwrap();
                if last != last_raw && stroke.points.len() > 1 {
                    stroke.points.push(last_raw);
                    if stroke.style.is_some() {
                        stroke.pressure.push(self.release_pen().pressure);
                    }
                }
                stroke.simplify_in_place(0.2 / self.zoom.max(0.05));
                // Un trazo que vuelve a su inicio queda cerrado: así se puede rellenar.
                let n = stroke.points.len();
                if n >= 6 {
                    let (a, b) = (stroke.points[0], stroke.points[n - 1]);
                    let gap = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
                    if gap <= (stroke.width * 1.5).max(10.0 / self.zoom.max(0.05)) {
                        stroke.closed = true;
                    }
                }
                self.commit_stroke(stroke);
            }
            Some(Gesture::Shape { stroke, .. }) => {
                let b = stroke.points.iter().fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |a, p| {
                    (a.0.min(p[0]), a.1.max(p[0]), a.2.min(p[1]), a.3.max(p[1]))
                });
                if (b.1 - b.0).max(b.3 - b.2) >= 1.0 {
                    self.commit_stroke(stroke);
                }
            }
            Some(Gesture::Marquee { start, cur, add }) => self.select_finish(start, cur, add),
            Some(Gesture::Move { .. } | Gesture::SelScale { .. } | Gesture::SelRotate { .. }) => self.rdrag = None,
            _ => {}
        }
        if let Some(pre) = self.pre.take() {
            if self.changed {
                self.push_undo(pre);
                self.meta_skip = true;
            }
        }
        self.changed = false;
    }

    // ---------- Teclado ----------

    pub(super) fn typing(ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused())
            .map_or(false, |id| egui::text_edit::TextEditState::load(ctx, id).is_some())
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Con un diálogo abierto no hay atajos ni se sueltan archivos: el teclado es suyo.
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        // Mientras se importa un video no se cambia nada: las capas van donde se empezó.
        if self.video.importing() {
            return;
        }
        // Proyectos soltados sobre la ventana
        let dropped: Option<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(p) = dropped {
            if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("ltoon")) {
                self.request(ctx, Pending::OpenPath(p));
            } else {
                self.say("Solo se pueden abrir proyectos .ltoon");
            }
        }
        // Mientras se escribe un texto o se está dibujando, los atajos esperan.
        if Self::typing(ctx) || self.gesture.is_some() || self.cmd_menu.is_some() {
            self.space_down = false;
            return;
        }
        // G, S o R en curso: el teclado es de la operación (ejes, números, Intro, Esc).
        if self.modal_on() {
            self.modal_keys(ctx);
            return;
        }
        // F3: buscador de comandos (no durante G, S o R, que ya salieron arriba).
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            self.open_commands();
            return;
        }
        // Captura con cámara: F5 e Intro valen en toda la sala mientras el Live View está abierto.
        if self.sm_cap_keys(ctx) {
            return;
        }
        // Atajos de la sala Stop Motion (solo con el puntero sobre su panel).
        if self.sm_room_keys(ctx) {
            return;
        }
        // Línea de tiempo de montaje: A, P, S, R, T, U y F4 con el puntero encima.
        if self.mt_split_key(ctx) || self.mt_keys(ctx) {
            return;
        }
        // Pluma con una curva en curso: Intro termina, Esc cancela, Retroceso quita el último nodo.
        if self.pen_keys(ctx) {
            return;
        }
        // Espacio: si se pulsa y suelta sin arrastrar, reproduce / pausa (como en la versión web).
        let space = ctx.input(|i| i.key_down(Key::Space));
        if space && !self.space_down {
            self.space_panned = false;
        }
        let story = self.room_kind().def().story && !self.panel_canvas();
        if !space && self.space_down && !self.space_panned && (!story || self.room_kind() == RoomKind::Story) {
            self.toggle_play();
        }
        self.space_down = space;

        // Atajos del prototipo v0.3 (estilo Blender).
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::COMMAND, Key::Num3) && !story {
            self.toggle_view3d();
        }
        self.keys_3d(ctx);
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let none = Modifiers::NONE;
        let sh = Modifiers::SHIFT;
        let cmd = Modifiers::COMMAND;
        if k(cs, Key::C) {
            self.precompose_current();
        }
        // Ctrl + D duplica la capa (Ctrl + Mayús + D corta en el cabezal, en el montaje).
        if k(cmd, Key::D) && !story && !ctx.wants_keyboard_input() {
            self.duplicate_layer();
        }
        if k(cs, Key::G) {
            self.ungroup_current();
        } else if k(cmd, Key::G) {
            self.group_current();
        }
        if k(cs, Key::Z) || k(cmd, Key::Y) {
            self.do_redo();
        }
        if k(cmd, Key::Z) {
            self.do_undo();
        }
        if k(cs, Key::S) {
            self.save_as();
        }
        if k(cmd, Key::S) {
            self.save();
        }
        if k(cmd, Key::O) {
            self.request(ctx, Pending::Open);
        }
        if k(cmd, Key::N) {
            self.stage = super::start::Stage::Home;
        }
        if k(cmd, Key::Q) {
            self.request(ctx, Pending::Quit);
        }
        if k(cmd, Key::E) {
            self.goto_room_kind(RoomKind::Exportar);
        }
        if k(cmd, Key::Num1) || k(cmd, Key::Num0) {
            let f = 1.0 / self.zoom;
            self.zoom_by(f);
        }
        if k(cmd, Key::Tab) {
            if self.room_kind() != RoomKind::StopMotion {
                self.xs_horizontal = !self.xs_horizontal;
            }
        }
        if k(cmd, Key::J) {
            self.duplicate_layer();
        }
        if k(cmd, Key::T) {
            self.set_tool(Tool::Text);
        }
        let (copy, cut, paste) = ctx.input(|i| {
            (
                i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                i.events.iter().any(|e| matches!(e, egui::Event::Cut)),
                i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
            )
        });
        let selecting = self.tool == Tool::Select && !self.obj_mode && !story;
        if (copy || cut) && !(selecting && self.picked_copy()) {
            if cut {
                self.cut_any();
            } else {
                self.copy_any();
            }
        }
        // Con solo una imagen en el portapapeles egui no avisa del Ctrl+V: se lee la tecla directamente.
        let paste_key = ctrl_v_pressed() && ctx.input(|i| i.focused) && !ctx.wants_keyboard_input();
        if (paste || paste_key) && self.paste_image() {
            // Imagen pegada en la capa de mapa de bits.
        } else if if !selecting && !self.frame_clip.is_empty() && cfg!(windows) { paste_key } else { paste } {
            // Sin texto en el portapapeles del sistema egui no avisa del Ctrl+V: el bloque mira solo la tecla, y así no se
            // inserta dos veces cuando también llega el aviso.
            if selecting {
                self.picked_paste();
            } else {
                self.paste_any();
            }
        }
        if selecting {
            if k(cmd, Key::A) {
                self.select_all();
            }
            if k(none, Key::Escape) {
                self.picked.clear();
                self.rsel = None;
            }
            // Sin zona marcada, Supr sigue de largo y borra el dibujo.
            if self.layer().kind == LayerKind::Bitmap && self.rsel_rect().is_some() && (k(none, Key::Delete) || k(none, Key::Backspace)) {
                self.rsel_delete();
            }
            if !self.picked.is_empty() && (k(none, Key::Delete) || k(none, Key::Backspace)) {
                // Con un nodo elegido en una curva, Supr quita el nodo; si no, borra los trazos.
                if !self.node_delete_key() {
                    self.picked_delete();
                }
            }
        }
        if k(sh, Key::F5) {
            self.remove_frame();
        }
        if k(none, Key::F5) {
            self.insert_frame();
        }
        if k(none, Key::F1) {
            self.show_help = !self.show_help;
        }
        if k(Modifiers::ALT, Key::I) {
            self.mark_range(true);
        }
        if k(Modifiers::ALT, Key::O) {
            self.mark_range(false);
        }
        if k(sh, Key::A) {
            // Menú «Agregar capa» en el cursor, como en el prototipo.
            let at = ctx.input(|i| i.pointer.hover_pos()).unwrap_or_else(|| ctx.screen_rect().center());
            self.add_menu = Some(at);
        }
        if k(sh, Key::N) {
            self.add_layer();
        }
        if k(sh, Key::I) {
            self.add_key(false);
        }
        if k(sh, Key::D) {
            self.add_key(true);
        }
        if k(sh, Key::Delete) {
            self.delete_key();
        }
        if k(sh, Key::ArrowLeft) {
            self.playing = false;
            self.frame = self.play_bounds().0;
        }
        if k(sh, Key::ArrowRight) {
            self.playing = false;
            self.frame = self.play_bounds().1;
        }
        if story {
            // En la cuadrícula del storyboard se dibuja sobre las miniaturas: valen las teclas de las herramientas.
            if self.main_toolhead() {
                for t in Tool::ALL {
                    if let Some(key) = t.key() {
                        if k(t.mods(), key) {
                            self.set_tool(t);
                        }
                    }
                }
            }
            return;
        }
        // G, S y R: mover, escalar y girar con el teclado, como en Blender (con el puntero sobre el visor).
        if k(none, Key::G) {
            self.modal_start(super::modal::Kind::Move);
        }
        if k(none, Key::S) {
            self.modal_start(super::modal::Kind::Scale);
        }
        if k(none, Key::R) {
            self.modal_start(super::modal::Kind::Rotate);
        }
        // Mayús+Tab sale de la precomposición. Tab entra si la capa actual es una; si no, cambia entre modo objeto y edición.
        if self.project.in_comp() && k(Modifiers::SHIFT, Key::Tab) {
            self.exit_precomp();
        } else if k(none, Key::Tab) {
            if self.layer().kind == LayerKind::Precomp {
                self.enter_precomp(self.cl);
            } else {
                self.toggle_mode();
            }
        }
        if k(none, Key::T) {
            self.show_toolbar = !self.show_toolbar;
        }
        if k(none, Key::N) {
            self.show_n = !self.show_n;
        }
        if k(none, Key::O) {
            self.onion = !self.onion;
            self.say(if self.onion { "Papel cebolla activado" } else { "Papel cebolla desactivado" });
        }
        if k(none, Key::K) {
            self.set_xkey(None);
        }
        if k(none, Key::CloseBracket) {
            self.jump_xkey(true);
        }
        if k(none, Key::OpenBracket) {
            self.jump_xkey(false);
        }
        for t in Tool::ALL {
            if let Some(key) = t.key() {
                if k(t.mods(), key) {
                    self.set_tool(t);
                }
            }
        }
        if k(none, Key::ArrowRight) || k(none, Key::Period) {
            self.step(1);
        }
        if k(none, Key::ArrowLeft) || k(none, Key::Comma) {
            self.step(-1);
        }
        if k(none, Key::Home) {
            self.need_fit = true;
        }
        if k(none, Key::End) {
            self.playing = false;
            self.frame = self.play_bounds().1;
        }
        if k(none, Key::ArrowUp) {
            self.cl = self.cl.saturating_sub(1);
        }
        if k(none, Key::ArrowDown) {
            self.cl = (self.cl + 1).min(self.project.layers.len() - 1);
        }
        if k(none, Key::Enter) {
            self.toggle_play();
        }
        if k(none, Key::Delete) || k(none, Key::Backspace) {
            self.delete_key();
        }
        if k(none, Key::Plus) || k(none, Key::Equals) {
            self.zoom_step(1);
        }
        if k(none, Key::Minus) {
            self.zoom_step(-1);
        }
        // Que la barra espaciadora no "pulse" botones con foco.
        k(none, Key::Space);    }
}

/// `true` solo en el fotograma en que se pulsa Ctrl+V (Windows).
#[cfg(windows)]
fn ctrl_v_pressed() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(vk: i32) -> i16;
    }
    static WAS_DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: función de user32 sin punteros; solo lee el estado de dos teclas.
    let down = unsafe { GetAsyncKeyState(0x11) < 0 && GetAsyncKeyState(0x56) < 0 };
    !WAS_DOWN.swap(down, Ordering::Relaxed) && down
}

#[cfg(not(windows))]
fn ctrl_v_pressed() -> bool {
    false
}

/// Huella de los píxeles de una imagen del portapapeles.
fn image_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Huella de la imagen que hay ahora en el portapapeles del sistema, si la hay.
pub(super) fn clip_image_hash() -> Option<u64> {
    let img = arboard::Clipboard::new().ok()?.get_image().ok()?;
    Some(image_hash(&img.bytes))
}

/// Sigue la presión del lápiz con los eventos táctiles de un fotograma: devuelve (presión actual, presión justo antes de levantar).
/// Sin lápiz (ratón) ambas valen 1. Al levantar, la actual vuelve a 1 pero la otra conserva la última presión leída.
fn track_pen(mut pressure: f32, mut last: f32, touches: &[(egui::TouchPhase, Option<f32>)]) -> (f32, f32) {
    let (mut ended, mut seen) = (false, None);
    for (phase, force) in touches {
        match phase {
            egui::TouchPhase::Start | egui::TouchPhase::Move => {
                if let Some(f) = force {
                    pressure = f.clamp(0.0, 1.0);
                    seen = Some(pressure);
                }
            }
            _ => {
                ended = true;
                pressure = 1.0;
            }
        }
    }
    if ended {
        if let Some(f) = seen {
            last = f;
        }
    } else {
        last = pressure;
    }
    (pressure, last)
}

#[cfg(test)]
mod pen_tests {
    use super::track_pen;
    use eframe::egui::TouchPhase::{End, Move, Start};

    #[test]
    fn al_levantar_el_lapiz_el_ultimo_punto_conserva_la_presion_que_tenia() {
        let (mut p, mut l) = (1.0, 1.0);
        (p, l) = track_pen(p, l, &[(Start, Some(0.3))]);
        assert_eq!((p, l), (0.3, 0.3));
        (p, l) = track_pen(p, l, &[(Move, Some(0.12))]);
        // El fotograma de la liberación trae el fin táctil: la presión actual vuelve a 1, la del cierre no.
        (p, l) = track_pen(p, l, &[(End, None)]);
        assert_eq!(p, 1.0);
        assert_eq!(l, 0.12, "no se infla a 1 al levantar");
        // También si el último movimiento y el fin llegan en el mismo fotograma.
        let (p2, l2) = track_pen(0.5, 0.5, &[(Move, Some(0.2)), (End, None)]);
        assert_eq!((p2, l2), (1.0, 0.2));
        // Pasado un fotograma sin eventos (o con ratón), todo vuelve a 1.
        (p, l) = track_pen(p, l, &[]);
        assert_eq!((p, l), (1.0, 1.0));
    }
}
