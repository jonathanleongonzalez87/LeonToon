//! Zoom horizontal mínimo de las líneas de tiempo: el que deja ver TODO el contenido en el ancho visible.

/// Holgura (px) para que, con todo a la vista, no aparezca una barra de desplazamiento por un píxel de más.
const SLACK: f32 = 2.0;

/// El zoom más pequeño permitido (px por unidad de contenido: segundo, cuadro, celda…): el que hace que `contenido` unidades
/// ocupen justo `visible` px. Nunca es mayor que `viejo_min` (si el contenido es corto, sigue valiendo el límite de antes) ni menor
/// que `piso` (para no llegar a cero). Con contenido vacío o ancho desconocido (0), devuelve `viejo_min`.
pub(super) fn fit_zoom(content: f32, visible: f32, old_min: f32, floor: f32) -> f32 {
    if !(content > 0.0) || !(visible > 0.0) {
        return old_min;
    }
    ((visible - SLACK).max(0.0) / content).min(old_min).max(floor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_content_fits() {
        // 143 s en 1000 px: 998 / 143 px por segundo, bajo el viejo mínimo de 20.
        let z = fit_zoom(143.0, 1000.0, 20.0, 1.0);
        assert!((z - 998.0 / 143.0).abs() < 1e-4);
        assert!(143.0 * z <= 1000.0);
    }

    #[test]
    fn short_content_keeps_old_min() {
        assert_eq!(fit_zoom(10.0, 1000.0, 20.0, 1.0), 20.0);
    }

    #[test]
    fn unknown_width_or_empty_content_keeps_old_min() {
        assert_eq!(fit_zoom(143.0, 0.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(143.0, -5.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(0.0, 800.0, 20.0, 1.0), 20.0);
        assert_eq!(fit_zoom(f32::NAN, 800.0, 20.0, 1.0), 20.0);
    }

    #[test]
    fn absolute_floor() {
        assert_eq!(fit_zoom(1_000_000.0, 500.0, 2.0, 0.05), 0.05);
        assert_eq!(fit_zoom(100.0, 1.0, 2.0, 0.05), 0.05);
    }

    #[test]
    fn floor_wins_over_tiny_old_min() {
        assert_eq!(fit_zoom(1_000.0, 100.0, 0.02, 0.05), 0.05);
    }

    #[test]
    fn exact_fit_is_not_larger_than_visible() {
        for (c, v) in [(72.0, 1280.0), (5000.0, 900.0), (333.3, 777.7)] {
            let z = fit_zoom(c, v, 1000.0, 0.01);
            assert!(c * z <= v);
        }
    }
}
