//! Mover, copiar, cortar y pegar dibujos con su duración, y el lápiz de boceto de la sala Animación.

use super::*;
use std::collections::BTreeSet;

/// El lápiz con el que se entra a la sala Animación: azul y con poco suavizado.
pub(super) const ANIM_PENCIL: (Color32, f32) = (Color32::from_rgb(64, 132, 214), 0.12);

impl LeonApp {
    /// Los dibujos elegidos de la capa activa (por su entrada).
    pub(super) fn frame_sel(&self) -> BTreeSet<u32> {
        if self.fsel_layer != self.cl {
            return BTreeSet::new();
        }
        self.fsel.iter().copied().filter(|k| self.layer().keys.contains_key(k)).collect()
    }

    pub(super) fn set_frame_sel(&mut self, sel: BTreeSet<u32>) {
        self.fsel_layer = self.cl;
        self.fsel = sel;
    }

    /// Ctrl+C: los dibujos elegidos, o el del cabezal.
    pub(super) fn copy_any(&mut self) {
        let sel = self.frame_sel();
        if sel.is_empty() {
            self.copy_drawing();
            return;
        }
        let clip = self.layer().copy_blocks(&sel, self.project.length);
        self.clipboard = clip.first().map(|c| (*c.1).clone());
        self.clip_stale = super::edit::clip_image_hash();
        self.say(format!("{} dibujo(s) copiado(s)", clip.len()));
        self.frame_clip = clip;
    }

    /// Ctrl+X: copia los elegidos y cierra el hueco. Sin elección, solo copia (como hasta ahora).
    pub(super) fn cut_any(&mut self) {
        let sel = self.frame_sel();
        if sel.is_empty() || self.locked() {
            self.copy_any();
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
        self.grow_to_fit(first + total);
        self.frame = first;
        self.sel = None;
        self.set_frame_sel(new);
        self.say(format!("{} dibujo(s) insertado(s) en el fotograma {}", clip.len(), first + 1));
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
    use std::sync::Arc;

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
    fn los_dibujos_de_un_rango() {
        let (l, _) = layer(&[0, 4, 8]);
        assert_eq!(l.blocks_in(3, 4, 20), set(&[0, 4]));
        assert_eq!(l.blocks_in(15, 16, 20), set(&[8]));
    }
}
