//! El estilo de las ventanas propias, en un solo sitio: cabecera naranja, borde y sombra que las separan del fondo.
//! Los botones se hacen con `pill`: naranja el principal o el elegido, neutro el resto. Las ventanas de abrir y guardar
//! son del sistema y no pasan por aquí.

use super::*;

/// Alto de la cabecera.
const HEAD_H: f32 = 30.0;
/// Margen alrededor del contenido.
const PAD: i8 = 12;
const ROUND: u8 = 10;
const BORDER: f32 = 1.5;

/// Marco de una ventana propia: sin margen, para que la cabecera llegue de borde a borde.
pub(super) fn frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG3)
        .stroke(stk(BORDER, ACCENT))
        .corner_radius(ROUND)
        .shadow(egui::Shadow { offset: [0, 12], blur: 36, spread: 4, color: Color32::from_black_alpha(170) })
}

/// Ventana centrada, de tamaño fijo y con el estilo común. `place` la cambia (otra posición, redimensionable…).
/// Con `open`, la cabecera lleva la X de cerrar.
pub(super) fn window(
    ctx: &egui::Context,
    title: &str,
    open: Option<&mut bool>,
    place: impl FnOnce(egui::Window<'static>) -> egui::Window<'static>,
    add: impl FnOnce(&mut egui::Ui),
) {
    let w = egui::Window::new(title.to_string()).title_bar(false).collapsible(false).resizable(false).frame(frame()).anchor(Align2::CENTER_CENTER, [0.0, 0.0]);
    place(w).show(ctx, |ui| contents(ui, title, open, add));
}

/// Cabecera y contenido de una ventana ya abierta (la usa también la ventana modal).
pub(super) fn contents(ui: &mut egui::Ui, title: &str, open: Option<&mut bool>, add: impl FnOnce(&mut egui::Ui)) {
    let title = ui.painter().layout_no_wrap(title.to_string(), semi(13.0), ACCENT_INK);
    let close_w = if open.is_some() { HEAD_H } else { 0.0 };
    // El fondo se reserva antes: su ancho es el de la ventana, que se sabe al acabar el contenido.
    let back = ui.painter().add(Shape::Noop);
    let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
    let (head, _) = ui.allocate_exact_size(Vec2::new(title.size().x + 2.0 * PAD as f32 + close_w, HEAD_H), Sense::hover());
    egui::Frame::new().inner_margin(egui::Margin::same(PAD)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = spacing;
        add(ui);
    });
    let head = Rect::from_min_size(head.min, Vec2::new(ui.min_rect().width(), HEAD_H));
    let round = egui::CornerRadius { nw: ROUND - 1, ne: ROUND - 1, sw: 0, se: 0 };
    ui.painter().set(back, egui::epaint::RectShape::filled(head, round, ACCENT));
    ui.painter().galley(Pos2::new(head.min.x + PAD as f32, head.center().y - title.size().y / 2.0), title, ACCENT_INK);
    if let Some(open) = open {
        let r = Rect::from_center_size(Pos2::new(head.max.x - HEAD_H / 2.0, head.center().y), Vec2::splat(20.0));
        let resp = ui.interact(r, ui.id().with("cerrar"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Cerrar"));
        if resp.hovered() {
            ui.painter().rect_filled(r, 4.0, Color32::from_black_alpha(50));
        }
        let x = r.shrink(6.0);
        ui.painter().line_segment([x.left_top(), x.right_bottom()], stk(1.8, ACCENT_INK));
        ui.painter().line_segment([x.right_top(), x.left_bottom()], stk(1.8, ACCENT_INK));
        if resp.clicked() {
            *open = false;
        }
    }
}
