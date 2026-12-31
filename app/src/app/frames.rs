//! Mover, copiar, cortar y pegar dibujos con su duración, y el lápiz de boceto de la sala Animación.

use super::*;
use std::collections::BTreeSet;
use std::sync::Arc;

/// El lápiz con el que se entra a la sala Animación: azul y con poco suavizado.
pub(super) const ANIM_PENCIL: (Color32, f32) = (Color32::from_rgb(64, 132, 214), 0.12);

impl LeonApp {
    /// Los dibujos elegidos de la capa activa (por su entrada). La elección solo vale mientras siga a la vista: misma capa,
    /// mismo cabezal y los mismos dibujos en su sitio. Así Ctrl+X nunca actúa sobre algo que ya no se está mirando.
    pub(super) fn frame_sel(&self) -> BTreeSet<u32> {
        if self.fsel_at != (self.cl, self.frame) {
            return BTreeSet::new();
        }
        let keys = &self.layer().keys;
        let same = self.fsel.iter().all(|(k, d)| keys.get(k).is_some_and(|x| std::ptr::eq(Arc::as_ptr(x), d.as_ptr())));
        if same {
            self.fsel.iter().map(|f| f.0).collect()
        } else {
            BTreeSet::new()
        }
    }

    /// Elige dibujos (llamar con el cabezal ya en su sitio).
    pub(super) fn set_frame_sel(&mut self, sel: BTreeSet<u32>) {
        self.fsel_at = (self.cl, self.frame);
        let keys = &self.project.layers[self.cl].keys;
        self.fsel = sel.iter().filter_map(|k| keys.get(k).map(|d| (*k, Arc::downgrade(d)))).collect();
    }

    /// Lo que copiar o cortar toma: lo elegido o, sin elección, el dibujo que se ve en el cabezal.
    fn frames_to_take(&self) -> BTreeSet<u32> {
        let sel = self.frame_sel();
        if !sel.is_empty() {
            return sel;
        }
        self.layer().key_at_or_before(self.frame).into_iter().collect()
    }

    /// Ctrl+C: los dibujos elegidos, o el del cabezal.
    pub(super) fn copy_any(&mut self) {
        let sel = self.frames_to_take();
        if sel.is_empty() {
            self.say("No hay dibujo que copiar");
            return;
        }
        let clip = self.layer().copy_blocks(&sel, self.project.length);
        self.clipboard = clip.first().map(|c| (*c.1).clone());
        self.clip_stale = super::edit::clip_image_hash();
        self.say(format!("{} dibujo(s) copiado(s)", clip.len()));
        self.frame_clip = clip;
    }

    /// Ctrl+X: copia y cierra el hueco.
    pub(super) fn cut_any(&mut self) {
        let sel = self.frames_to_take();
        if sel.is_empty() {
            self.say("No hay dibujo que cortar");
            return;
        }
        if self.locked() {
            return;
        }
        self.copy_any();
        self.checkpoint();
        let len = self.project.length;
        self.project.layers[self.cl].remove_blocks(&sel, len);
        self.fsel.clear();
        self.sel = None;
        self.say(format!("{} dibujo(s) cortado(s)", sel.len()));
    }

    /// Ctrl+V: un bloque copiado se inserta desde el cabezal; un dibujo suelto se pega como siempre.
    pub(super) fn paste_any(&mut self) {
        if self.frame_clip.is_empty() {
            // Nada copiado en fotogramas: el aviso de siempre.
            self.paste_drawing();
            return;
        }
        if self.locked() {
            return;
        }
        self.checkpoint();
        let clip = self.frame_clip.clone();
        let (at, len) = (self.frame, self.project.length);
        let total: u32 = clip.iter().map(|c| c.0).sum();
        let new = self.project.layers[self.cl].insert_blocks(&clip, at, len);
        let first = new.first().copied().unwrap_or(at);
        let before = self.project.length;
        self.grow_to_fit(first + total);
        self.frame = first;
        self.sel = None;
        self.set_frame_sel(new);
        let grew = if self.project.length > before { format!(". La escena se alargó a {} fotogramas", self.project.length) } else { String::new() };
        self.say(format!("{} dibujo(s) insertado(s) en el fotograma {}{grew}", clip.len(), first + 1));
    }

    /// Fija de qué fotograma a cuál se reproduce (desde 0, ambos incluidos). Toda la escena es no tener rango.
    pub(super) fn set_play_range(&mut self, a: u32, b: u32) {
        let last = self.project.length.saturating_sub(1);
        let a = a.min(last);
        let b = b.clamp(a, last);
        let range = (a != 0 || b != last).then_some((a, b));
        if self.project.range != range {
            self.project.range = range;
            self.dirty = true;
        }
    }

    /// Reproducir solo lo elegido: del primer dibujo elegido al final del último, en bucle.
    pub(super) fn range_from_selection(&mut self) {
        let sel = self.frame_sel();
        let blocks = self.layer().drawing_blocks(self.project.length);
        let mut picked = blocks.iter().filter(|b| sel.contains(&b.0));
        let Some(first) = picked.next() else { return };
        let end = picked.next_back().unwrap_or(first);
        let (a, b) = (first.0, end.0 + end.1 - 1);
        self.set_play_range(a, b);
        self.loop_play = true;
        self.say(format!("Se reproduce del fotograma {} al {}", a + 1, b + 1));
    }

    /// Mueve los dibujos elegidos delante del puesto `to`.
    pub(super) fn move_frames(&mut self, to: usize) {
        let sel = self.frame_sel();
        if sel.is_empty() || self.locked() {
            return;
        }
        let len = self.project.length;
        let mut layer = self.project.layers[self.cl].clone();
        let Some(new) = layer.move_blocks(&sel, to, len) else { return };
        self.checkpoint();
        self.project.layers[self.cl] = layer;
        self.frame = new.first().copied().unwrap_or(self.frame);
        self.sel = None;
        let n = new.len();
        self.set_frame_sel(new);
        self.say(format!("{n} dibujo(s) movido(s)"));
    }

    /// La escena crece si lo insertado no cabe.
    fn grow_to_fit(&mut self, end: u32) {
        let last_key = self.layer().keys.keys().next_back().map_or(0, |k| k + 1);
        self.project.length = self.project.length.max(end).max(last_key).min(100_000);
    }

    /// El puesto de destino al soltar sobre el dibujo que se ve en el fotograma `f`: detrás de él si se va hacia delante.
    pub(super) fn drop_slot(&self, f: u32) -> Option<usize> {
        let sel = self.frame_sel();
        let blocks = self.layer().drawing_blocks(self.project.length);
        let i = blocks.iter().position(|b| f >= b.0 && f < b.0 + b.1)?;
        if sel.contains(&blocks[i].0) {
            return None;
        }
        Some(if sel.first().is_some_and(|s| *s < blocks[i].0) { i + 1 } else { i })
    }

    /// Al entrar en la sala Animación el pincel pasa al lápiz de boceto; al salir vuelven los ajustes de las demás salas.
    /// Lo que se cambie dentro se recuerda mientras el programa esté abierto.
    pub(super) fn swap_pencil(&mut self, in_anim: bool) {
        if in_anim && self.pencil_outside.is_none() {
            self.pencil_outside = Some((self.color, self.smoothing));
            (self.color, self.smoothing) = self.anim_pencil;
        } else if !in_anim {
            if let Some(outside) = self.pencil_outside.take() {
                self.anim_pencil = (self.color, self.smoothing);
                (self.color, self.smoothing) = outside;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Drawing, Layer};

    /// Una capa con dibujos en las entradas dadas, y la lista (para reconocerlos por su puntero).
    fn layer(keys: &[u32]) -> (Layer, Vec<Arc<Drawing>>) {
        let mut l = Layer::new("prueba");
        l.keys.clear();
        let ds: Vec<Arc<Drawing>> = keys.iter().map(|_| Arc::new(Drawing::default())).collect();
        for (k, d) in keys.iter().zip(&ds) {
            l.keys.insert(*k, d.clone());
        }
        (l, ds)
    }

    /// Qué dibujo (por letra de puesto original) entra en cada fotograma.
    fn map(l: &Layer, ds: &[Arc<Drawing>]) -> Vec<(u32, usize)> {
        l.keys.iter().map(|(k, d)| (*k, ds.iter().position(|x| Arc::ptr_eq(x, d)).unwrap_or(99))).collect()
    }

    fn set(v: &[u32]) -> BTreeSet<u32> {
        v.iter().copied().collect()
    }

    #[test]
    fn mover_el_ultimo_al_principio_no_arrastra_su_cola() {
        let (mut l, ds) = layer(&[0, 2, 4]);
        let new = l.move_blocks(&set(&[4]), 0, 100).unwrap();
        assert_eq!(map(&l, &ds), [(0, 2), (2, 0), (4, 1)]);
        assert_eq!(new, set(&[0]));
    }

    #[test]
    fn mover_varios_sueltos_conserva_duraciones_y_orden() {
        let (mut l, ds) = layer(&[0, 3, 4, 9]);
        let new = l.move_blocks(&set(&[0, 4]), 4, 20).unwrap();
        // Quedan B(1) y D (5, como el anterior), y después A(3) y C(5).
        assert_eq!(map(&l, &ds), [(0, 1), (1, 3), (6, 0), (9, 2)]);
        assert_eq!(new, set(&[6, 9]));
        assert!(l.move_blocks(&set(&[0]), 1, 20).is_none(), "soltar donde ya está no cambia nada");
    }

    #[test]
    fn cortar_cierra_el_hueco() {
        let (mut l, ds) = layer(&[2, 4, 8]);
        l.remove_blocks(&set(&[4]), 20);
        assert_eq!(map(&l, &ds), [(2, 0), (4, 2)]);
    }

    #[test]
    fn pegar_inserta_sin_borrar() {
        let (mut l, ds) = layer(&[0, 4]);
        let clip = l.copy_blocks(&set(&[0]), 10);
        assert_eq!(clip[0].0, 4);
        // A mitad del primero: entra a continuación de él.
        assert_eq!(l.insert_blocks(&clip, 2, 10), set(&[4]));
        assert_eq!(map(&l, &ds), [(0, 0), (4, 99), (8, 1)]);
        // En la entrada de un dibujo: entra delante.
        assert_eq!(l.insert_blocks(&clip, 0, 14), set(&[0]));
        assert_eq!(map(&l, &ds), [(0, 99), (4, 0), (8, 99), (12, 1)]);
        // A mitad del último, en el cabezal.
        assert_eq!(l.insert_blocks(&clip, 20, 40), set(&[20]));
    }

    #[test]
    fn copiar_y_pegar_sin_eleccion_inserta_y_la_eleccion_no_sobrevive_al_mover_el_cabezal() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].locked = false;
        app.project.layers[0].keys = layer(&[0, 4]).0.keys;
        (app.project.length, app.frame) = (8, 0);
        app.copy_any();
        app.frame = 4;
        app.paste_any();
        assert_eq!(app.layer().keys.keys().copied().collect::<Vec<_>>(), [0, 4, 8], "pegar inserta, no pisa");
        assert_eq!(app.frame_sel(), set(&[4]));
        app.frame = 8;
        assert!(app.frame_sel().is_empty(), "lejos de lo elegido no hay elección");
        app.cut_any();
        assert_eq!(app.layer().keys.len(), 2, "corta el del cabezal");
    }

    #[test]
    fn supr_quita_todos_los_elegidos_y_se_deshace_de_una() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].locked = false;
        app.project.layers[0].keys = layer(&[0, 4, 8, 12]).0.keys;
        (app.project.length, app.frame) = (16, 4);
        app.set_frame_sel(set(&[4, 12]));
        app.delete_key();
        assert_eq!(app.layer().keys.keys().copied().collect::<Vec<_>>(), [0, 8]);
        assert_eq!(app.project.length, 16, "la escena no se acorta");
        app.do_undo();
        assert_eq!(app.layer().keys.len(), 4);
    }

    /// Pulsa Supr como lo haría el teclado.
    fn press_delete(app: &mut LeonApp) {
        let ctx = egui::Context::default();
        let event = egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let _ = ctx.run(egui::RawInput { events: vec![event], ..Default::default() }, |ctx| app.handle_shortcuts(ctx));
    }

    #[test]
    fn supr_borra_el_dibujo_que_se_ve_aunque_no_sea_su_primer_fotograma() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].locked = false;
        app.project.layers[0].keys = layer(&[0, 4, 8]).0.keys;
        (app.project.length, app.frame) = (12, 6);
        press_delete(&mut app);
        assert_eq!(app.layer().keys.keys().copied().collect::<Vec<_>>(), [0, 8]);
    }

    #[test]
    fn supr_borra_con_la_herramienta_de_seleccion_en_una_capa_de_mapa_de_bits() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].locked = false;
        app.project.layers[0].kind = crate::model::LayerKind::Bitmap;
        app.project.layers[0].keys = layer(&[0, 4]).0.keys;
        (app.project.length, app.frame) = (8, 4);
        (app.tool, app.obj_mode) = (Tool::Select, false);
        press_delete(&mut app);
        assert_eq!(app.layer().keys.len(), 1, "sin zona marcada, Supr borra el dibujo");
    }

    /// Una línea, para distinguir si un dibujo cambió.
    fn line() -> crate::model::Stroke {
        crate::model::Stroke::shape(crate::model::ShapeKind::Line, [0.0, 0.0], [9.0, 9.0], [0, 0, 0, 255], 2.0, None)
    }

    fn strokes(l: &Layer) -> Vec<usize> {
        l.keys.values().map(|d| d.strokes.len()).collect()
    }

    #[test]
    fn editar_un_dibujo_reutilizado_cambia_todos_sus_usos() {
        let (mut l, _) = layer(&[0, 4, 8]);
        let d = l.reuse(0).unwrap();
        l.keys.insert(8, d);
        l.drawing_at_mut(9).unwrap().strokes.push(line());
        assert_eq!(strokes(&l), [1, 0, 1]);
        assert_eq!((l.uses(0), l.unique_drawings().len()), (2, 2), "siguen siendo el mismo");
        l.make_unique(8);
        l.drawing_at_mut(0).unwrap().strokes.push(line());
        assert_eq!(strokes(&l), [2, 0, 1], "el separado ya no cambia");
    }

    #[test]
    fn el_dibujo_reutilizado_sigue_unido_al_guardar_y_abrir() {
        let mut p = crate::model::Project::blank(64, 64, 24, 16);
        let (mut l, _) = layer(&[0, 4, 8]);
        let d = l.reuse(0).unwrap();
        l.keys.insert(8, d);
        l.drawing_at_mut(0).unwrap().strokes.push(line());
        p.layers = vec![l];
        let mut q: crate::model::Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        q.sanitize();
        assert_eq!(q.layers[0].uses(0), 2);
        q.layers[0].drawing_at_mut(8).unwrap().strokes.push(line());
        assert_eq!(strokes(&q.layers[0]), [2, 0, 2]);
    }

    #[test]
    fn sustituir_usa_el_mismo_dibujo_y_duplicar_o_pegar_hacen_copias() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].locked = false;
        app.project.layers[0].keys = layer(&[0, 4]).0.keys;
        (app.project.length, app.frame) = (16, 4);
        app.substitute(0);
        assert_eq!(app.layer().uses(0), app.layer().uses(4));
        assert!(app.layer().uses(4) > 1);
        app.frame = 4;
        app.add_key(true);
        let copy = app.frame;
        assert_eq!(app.layer().uses(copy), 1, "duplicar es una copia suelta");
        app.frame = 0;
        app.copy_any();
        app.frame = 12;
        app.paste_any();
        assert_eq!(app.layer().uses(app.frame), 1, "pegar es una copia suelta");
    }

    #[test]
    fn reproducir_lo_elegido_y_volver_a_toda_la_escena() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.cl = 0;
        app.project.layers[0].keys = layer(&[0, 4, 8, 12]).0.keys;
        (app.project.length, app.frame) = (20, 4);
        app.set_frame_sel(set(&[4, 8]));
        app.range_from_selection();
        assert_eq!((app.project.range, app.loop_play), (Some((4, 11)), true));
        assert_eq!(app.play_bounds(), (4, 11));
        app.set_play_range(0, 19);
        assert_eq!(app.project.range, None);
        app.set_play_range(9, 2);
        assert_eq!(app.project.range, Some((9, 9)), "el final nunca queda antes del inicio");
    }

    #[test]
    fn los_dibujos_de_un_rango() {
        let (l, _) = layer(&[0, 4, 8]);
        assert_eq!(l.blocks_in(3, 4, 20), set(&[0, 4]));
        assert_eq!(l.blocks_in(15, 16, 20), set(&[8]));
    }
}
