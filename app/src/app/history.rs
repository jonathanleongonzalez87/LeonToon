//! El historial de Deshacer y cuánta memoria ocupa. Cada paso es una copia del proyecto, pero los dibujos se comparten:
//! solo cuesta lo que un paso tiene y no tienen ni el proyecto actual ni los pasos más nuevos.

use super::*;
use std::collections::HashSet;
use std::sync::Arc;

/// Memoria que puede ocupar el historial. 256 MB son unos 30 trazos sobre capas de mapa de bits de 1920x1080 (8 MB cada
/// uno); con dibujo vectorial no se llega y manda el tope de pasos.
pub(super) const UNDO_BUDGET: usize = 256 << 20;
/// Tope de pasos, quepan o no.
pub(super) const UNDO_STEPS: usize = 150;

/// Descarta los pasos más antiguos hasta que el historial quepa en `budget`. El más reciente se queda siempre.
pub(super) fn trim(undo: &mut Vec<Project>, current: &Project, budget: usize) {
    // Lo del proyecto actual está en memoria de todos modos: se marca como visto y no cuenta.
    let mut seen = HashSet::new();
    cost(current, &mut seen);
    let (mut total, mut keep) = (0, 0);
    for step in undo.iter().rev() {
        total += cost(step, &mut seen);
        if keep > 0 && (total > budget || keep >= UNDO_STEPS) {
            break;
        }
        keep += 1;
    }
    undo.drain(..undo.len() - keep);
}

/// Bytes que aporta `p` y que no estén ya en `seen` (dibujos y mapas de bits, por dirección).
fn cost(p: &Project, seen: &mut HashSet<usize>) -> usize {
    // Las imágenes de pincel no se comparten: cada paso tiene las suyas.
    let mut total: usize = p.brush_images.iter().map(|i| i.png.len()).sum();
    let layers = p.layers.iter().chain(p.comps.iter().flat_map(|c| &c.layers)).chain(p.stack.iter().flat_map(|l| &l.layers));
    for d in layers.flat_map(|l| l.keys.values()).chain(p.storyboard.iter().map(|s| &s.drawing)) {
        if !seen.insert(Arc::as_ptr(d) as usize) {
            continue;
        }
        for s in &d.strokes {
            total += std::mem::size_of_val(s) + std::mem::size_of_val(s.points.as_slice()) + std::mem::size_of_val(s.pressure.as_slice());
        }
        if let Some(r) = d.raster.as_ref().filter(|r| seen.insert(Arc::as_ptr(r) as usize)) {
            total += r.memory();
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::Raster;

    const SIDE: usize = 64;
    const ONE: usize = SIDE * SIDE * 4;

    /// Un proyecto con dos capas de mapa de bits de un dibujo cada una.
    fn project() -> Project {
        let mut p = Project::blank(SIDE as u32, SIDE as u32, 24, 8);
        let d = || Arc::new(Drawing { share: 0, strokes: vec![], raster: Some(Arc::new(Raster::new(SIDE as u32, SIDE as u32))) });
        p.layers = vec![Layer::new("A"), Layer::new("B")];
        p.layers.iter_mut().for_each(|l| {
            l.keys.insert(0, d());
        });
        p
    }

    /// Pinta en la primera capa, como un trazo: el paso guarda el dibujo anterior.
    fn paint(undo: &mut Vec<Project>, p: &mut Project, budget: usize) {
        undo.push(p.clone());
        let d = Arc::make_mut(p.layers[0].keys.get_mut(&0).unwrap());
        Arc::make_mut(d.raster.as_mut().unwrap()).edit(|pm| pm.fill(tiny_skia::Color::BLACK));
        trim(undo, p, budget);
    }

    #[test]
    fn the_oldest_steps_go_when_the_budget_is_exceeded() {
        let (mut undo, mut p) = (Vec::new(), project());
        for _ in 0..10 {
            paint(&mut undo, &mut p, 3 * ONE);
        }
        // La otra capa la comparten todos con el proyecto actual: no cuenta ni una vez.
        assert_eq!(undo.len(), 3);
    }

    #[test]
    fn a_shared_raster_counts_once() {
        let (mut undo, mut p) = (Vec::new(), project());
        paint(&mut undo, &mut p, ONE);
        for _ in 0..5 {
            undo.push(undo[0].clone());
        }
        trim(&mut undo, &p, ONE);
        assert_eq!(undo.len(), 6, "seis pasos con el mismo dibujo ocupan como uno");
    }

    #[test]
    fn the_last_step_always_stays_and_the_step_count_is_capped() {
        let (mut undo, mut p) = (Vec::new(), project());
        paint(&mut undo, &mut p, 0);
        paint(&mut undo, &mut p, 0);
        assert_eq!(undo.len(), 1, "aunque no quepa, se puede deshacer lo último");
        let mut undo = vec![project(); UNDO_STEPS + 5];
        trim(&mut undo, &p, usize::MAX);
        assert_eq!(undo.len(), UNDO_STEPS);
    }
}
