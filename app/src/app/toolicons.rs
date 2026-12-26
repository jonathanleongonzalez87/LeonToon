//! Iconos de las herramientas: un solo juego sobre una rejilla de 24×24.
//! Reglas comunes: zona útil de 2 a 22, un único grosor de línea, puntas y esquinas redondas, y relleno suave solo en
//! los cuerpos cerrados.

use super::*;

/// Lado de la rejilla en la que están dibujados.
const GRID: f32 = 24.0;
/// Grosor de línea en unidades de la rejilla.
const STROKE: f32 = 2.0;

type Pt = (f32, f32);

enum Part {
    /// Contorno cerrado con relleno suave.
    Body(Vec<Pt>),
    /// Trazo abierto.
    Line(Vec<Pt>),
    /// Punto macizo: centro y radio.
    Dot(Pt, f32),
}

/// Arco en grados (0 = derecha; crece hacia abajo, como la pantalla).
fn arc(c: Pt, r: f32, from: f32, to: f32) -> Vec<Pt> {
    let n = ((to - from).abs() / 15.0).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            (c.0 + a.cos() * r, c.1 + a.sin() * r)
        })
        .collect()
}

fn circle(c: Pt, r: f32) -> Part {
    let mut pts = arc(c, r, 0.0, 360.0);
    pts.pop();
    Part::Body(pts)
}

fn glyph(t: Tool) -> Vec<Part> {
    use Part::{Body, Dot, Line};
    match t {
        Tool::Select => vec![Body(vec![(5.5, 3.0), (19.0, 13.0), (12.8, 13.8), (16.0, 19.8), (12.6, 21.4), (9.7, 15.3), (5.5, 19.0)])],
        Tool::RotateObj => vec![
            Line(arc((12.0, 12.0), 8.5, -20.0, 280.0)),
            Line(vec![(10.6, 2.1), (13.5, 3.6), (10.9, 6.4)]),
            Body(vec![(9.0, 9.0), (15.0, 9.0), (15.0, 15.0), (9.0, 15.0)]),
        ],
        Tool::RotateView => vec![
            Line(arc((12.0, 12.0), 8.8, 200.0, 325.0)),
            Line(vec![(19.8, 3.4), (19.3, 7.1), (15.6, 6.8)]),
            Line(arc((12.0, 12.0), 8.8, 20.0, 145.0)),
            Line(vec![(4.2, 20.6), (4.7, 16.9), (8.4, 17.2)]),
            Body(vec![(7.4, 11.0), (14.6, 8.4), (16.6, 13.0), (9.4, 15.6)]),
        ],
        Tool::Anchor => vec![
            circle((12.0, 12.0), 5.5),
            Dot((12.0, 12.0), 1.7),
            Line(vec![(12.0, 2.0), (12.0, 6.5)]),
            Line(vec![(12.0, 17.5), (12.0, 22.0)]),
            Line(vec![(2.0, 12.0), (6.5, 12.0)]),
            Line(vec![(17.5, 12.0), (22.0, 12.0)]),
        ],
        Tool::Camera => vec![
            Body(vec![(2.5, 7.0), (15.0, 7.0), (15.0, 18.0), (2.5, 18.0)]),
            Body(vec![(15.0, 11.0), (21.5, 7.5), (21.5, 17.5), (15.0, 14.0)]),
        ],
        Tool::Brush => vec![
            Body(vec![(19.0, 3.0), (21.0, 5.0), (13.6, 14.0), (10.0, 10.4)]),
            Body(vec![(10.0, 12.2), (12.0, 14.2), (11.6, 17.6), (8.6, 20.2), (3.0, 21.0), (5.2, 18.4), (5.6, 14.6), (7.6, 12.4)]),
        ],
        Tool::Vector => vec![
            Body(vec![(16.0, 3.0), (21.0, 8.0), (8.5, 20.5), (3.0, 21.0), (3.5, 15.5)]),
            Line(vec![(13.2, 5.8), (18.2, 10.8)]),
            Line(vec![(3.5, 15.5), (8.5, 20.5)]),
        ],
        Tool::Pen => vec![
            Body(vec![(8.0, 7.0), (16.0, 7.0), (18.5, 12.5), (12.0, 21.5), (5.5, 12.5)]),
            Body(vec![(8.5, 2.5), (15.5, 2.5), (15.5, 7.0), (8.5, 7.0)]),
            Dot((12.0, 12.5), 1.8),
            Line(vec![(12.0, 14.0), (12.0, 21.0)]),
        ],
        Tool::Text => vec![
            Line(vec![(5.0, 7.0), (5.0, 4.0), (19.0, 4.0), (19.0, 7.0)]),
            Line(vec![(12.0, 4.0), (12.0, 20.0)]),
            Line(vec![(8.5, 20.0), (15.5, 20.0)]),
        ],
        Tool::Shape => vec![Body(vec![(3.0, 11.0), (13.0, 11.0), (13.0, 21.0), (3.0, 21.0)]), circle((15.0, 9.0), 6.0)],
        Tool::Eraser => vec![
            Body(vec![(14.0, 4.0), (21.0, 11.0), (12.0, 20.0), (8.0, 20.0), (3.0, 15.0)]),
            Line(vec![(8.5, 9.5), (15.5, 16.5)]),
            Line(vec![(12.0, 20.0), (21.0, 20.0)]),
        ],
        Tool::Fill => vec![
            Body(vec![(10.0, 5.0), (18.0, 13.0), (10.0, 21.0), (2.0, 13.0)]),
            Line(vec![(2.5, 13.0), (17.5, 13.0)]),
            // El asa: un medio aro que nace de los dos lados del cubo.
            Line([vec![(6.8, 8.2)], arc((10.0, 5.5), 3.2, 180.0, 360.0), vec![(13.2, 8.2)]].concat()),
            Body(vec![(20.0, 15.0), (21.8, 18.4), (21.4, 20.2), (20.0, 21.0), (18.6, 20.2), (18.2, 18.4)]),
        ],
        Tool::Picker => vec![
            Body(vec![(4.0, 16.5), (12.5, 8.0), (16.0, 11.5), (7.5, 20.0), (4.0, 20.0)]),
            Body(vec![(14.0, 6.0), (17.0, 3.0), (19.2, 3.0), (21.0, 4.8), (21.0, 7.0), (18.0, 10.0)]),
            Line(vec![(11.0, 5.5), (18.5, 13.0)]),
            Line(vec![(4.0, 20.0), (3.0, 21.0)]),
        ],
        Tool::Hand => vec![
            Body(vec![
                (7.4, 13.0), (7.4, 6.2), (8.3, 5.0), (9.6, 5.0), (10.5, 6.2), (10.5, 4.2), (11.4, 3.0), (12.7, 3.0), (13.6, 4.2), (13.6, 5.4), (14.5, 4.4),
                (15.8, 4.4), (16.7, 5.6), (16.7, 8.0), (17.6, 7.0), (18.9, 7.0), (19.8, 8.2), (19.8, 15.5), (17.6, 21.0), (10.0, 21.0), (4.2, 14.0), (4.4, 12.4), (5.8, 12.0),
            ]),
            Line(vec![(10.5, 6.2), (10.5, 12.0)]),
            Line(vec![(13.6, 5.4), (13.6, 12.0)]),
            Line(vec![(16.7, 8.0), (16.7, 12.5)]),
        ],
        Tool::Zoom => vec![
            circle((10.0, 10.0), 7.0),
            Line(vec![(15.0, 15.0), (21.0, 21.0)]),
            Line(vec![(7.0, 10.0), (13.0, 10.0)]),
            Line(vec![(10.0, 7.0), (10.0, 13.0)]),
        ],
    }
}

/// Área con signo de un triángulo (positiva o negativa según el sentido).
fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Triángulos de un contorno simple (cortando orejas): `convex_polygon` deforma los cuerpos cóncavos.
fn triangulate(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let area: f32 = (0..pts.len()).map(|i| cross(Pos2::ZERO, pts[i], pts[(i + 1) % pts.len()])).sum();
    let mut left: Vec<usize> = (0..pts.len()).collect();
    if area < 0.0 {
        left.reverse();
    }
    let mut out = Vec::new();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            cross(pts[a], pts[b], pts[c]) > 0.0
                && left.iter().filter(|&&p| p != a && p != b && p != c).all(|&p| {
                    let q = pts[p];
                    cross(pts[a], pts[b], q) < 0.0 || cross(pts[b], pts[c], q) < 0.0 || cross(pts[c], pts[a], q) < 0.0
                })
        });
        let Some(i) = ear else { break };
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    out
}

/// Dibuja el icono de la herramienta en el cuadrado `r`. El color debe ser opaco: las puntas se solapan con la línea.
pub(super) fn draw_tool_icon(t: Tool, p: &egui::Painter, r: Rect, c: Color32) {
    let k = r.width() / GRID;
    let at = |v: &[Pt]| -> Vec<Pos2> { v.iter().map(|&(x, y)| r.min + Vec2::new(x, y) * k).collect() };
    let w = (STROKE * k).max(1.3);
    let parts = glyph(t);
    for part in &parts {
        if let Part::Body(v) = part {
            let pts = at(v);
            let soft = c.gamma_multiply(0.28);
            let mut mesh = egui::Mesh::default();
            for &q in &pts {
                mesh.colored_vertex(q, soft);
            }
            for [a, b, d] in triangulate(&pts) {
                mesh.add_triangle(a as u32, b as u32, d as u32);
            }
            p.add(mesh);
        }
    }
    for part in &parts {
        let (v, closed) = match part {
            Part::Body(v) => (v, true),
            Part::Line(v) => (v, false),
            Part::Dot(q, radius) => {
                p.circle_filled(at(&[*q])[0], radius * k, c);
                continue;
            }
        };
        let pts = at(v);
        // egui no tiene puntas ni uniones redondas: un punto del grosor de la línea en los extremos y en las esquinas
        // marcadas las da. En las curvas no se pone, porque las dejaría con bultos.
        let n = pts.len();
        for i in 0..n {
            let end = !closed && (i == 0 || i == n - 1);
            let corner = !end && (pts[i] - pts[(i + n - 1) % n]).normalized().dot((pts[(i + 1) % n] - pts[i]).normalized()) < 0.8;
            if end || corner {
                p.circle_filled(pts[i], w * 0.46, c);
            }
        }
        p.add(if closed { Shape::closed_line(pts, stk(w, c)) } else { Shape::line(pts, stk(w, c)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Tool> {
        TOOLS_EDIT.iter().chain(TOOLS_OBJ.iter()).flatten().copied().collect()
    }

    fn outline(part: &Part) -> Vec<Pt> {
        match part {
            Part::Body(v) | Part::Line(v) => v.clone(),
            Part::Dot((x, y), r) => vec![(x - r, y - r), (x + r, y + r)],
        }
    }

    #[test]
    fn tool_icons_share_the_grid_and_optical_size() {
        for t in all() {
            let pts: Vec<Pt> = glyph(t).iter().flat_map(outline).collect();
            let (mut lo, mut hi) = ((GRID, GRID), (0.0f32, 0.0f32));
            for (x, y) in pts {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            assert!(lo.0 >= 2.0 && lo.1 >= 2.0 && hi.0 <= 22.0 && hi.1 <= 22.0, "{t:?} se sale de la zona útil: {lo:?} {hi:?}");
            let side = (hi.0 - lo.0).max(hi.1 - lo.1);
            assert!((16.0..=20.0).contains(&side), "{t:?} mide {side}");
            let centre = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
            assert!((centre.0 - 12.0).abs() <= 1.0 && (centre.1 - 12.0).abs() <= 1.0, "{t:?} está descentrado: {centre:?}");
        }
    }

    #[test]
    fn concave_bodies_are_filled_completely() {
        for t in all() {
            for part in glyph(t) {
                if let Part::Body(v) = part {
                    let pts: Vec<Pos2> = v.iter().map(|&(x, y)| Pos2::new(x, y)).collect();
                    assert_eq!(triangulate(&pts).len(), pts.len() - 2, "{t:?} tiene un contorno que se cruza");
                }
            }
        }
    }
}
