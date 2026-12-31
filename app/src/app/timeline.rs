//! Xsheet (hoja de exposición): cada capa es una columna y cada fotograma una fila
//! (o al revés, con «Columnas»). Celdas: número de dibujo donde empieza, «│» mientras se mantiene.

use super::*;
use crate::model::LABELS;

const NUM_W: f32 = 40.0;
const COL_W: f32 = 90.0;
const HEAD_H: f32 = 24.0;
const NAME_W: f32 = 150.0;
const CELL_W_BASE: f32 = 26.0;
const LANE_H: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Corner,
    Frame(u32),
    Header(usize, u8),
    Cell(usize, u32),
    /// La barra de una capa: 0 = su entrada, 1 = el cuerpo (mueve la capa), 2 = su salida.
    Bar(usize, u8),
    None,
}

impl LeonApp {
    /// Operaciones de celdas desde el menú Animación > Celdas.
    pub(super) fn cell_op_pub(&mut self, op: u8) {
        self.cell_op(op);
    }

    /// Alto de las filas de capa (hoja en horizontal) o ancho de las columnas (hoja en vertical): el zoom del eje de las capas.
    fn lane_h(&self) -> f32 {
        LANE_H * self.xs_lane / XS_ZOOM_DEFAULT
    }

    fn col_w(&self) -> f32 {
        COL_W * self.xs_lane / XS_ZOOM_DEFAULT
    }

    /// El zoom del tiempo más pequeño de la hoja: el que deja ver todos los cuadros en el ancho (línea) o el alto (hoja) visibles.
    pub(super) fn xs_min_zoom(&self) -> f32 {
        let len = self.project.length as f32;
        let (cell, fixed, view) = if self.xs_horizontal { (CELL_W_BASE, NAME_W + 40.0, self.xs_view.0) } else { (XS_ROW_BASE, HEAD_H + 20.0, self.xs_view.1) };
        super::zoomfit::fit_zoom(len * cell / XS_ZOOM_DEFAULT, view - fixed, XS_ZOOM_MIN, 0.3)
    }

    /// El zoom que mueve un eje de la pantalla: en la hoja en horizontal el tiempo va de lado y las capas, de arriba abajo; en la
    /// hoja en vertical, al revés.
    pub(super) fn xs_axis_mut(&mut self, horizontal: bool) -> &mut f32 {
        if horizontal == self.xs_horizontal {
            &mut self.xs_zoom
        } else {
            &mut self.xs_lane
        }
    }

    pub(super) fn xsheet(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        // Ctrl + rueda: zoom horizontal; Alt + rueda: zoom vertical (un nivel por muesca). La rueda sola desplaza, y con Mayús, de lado.
        let hovered = ui.rect_contains_pointer(avail);
        let (ctrl, alt, dy) = ui.input(|i| (i.modifiers.command, i.modifiers.alt, i.raw_scroll_delta.y));
        if hovered && (ctrl || alt) && dy != 0.0 {
            self.wheel_acc += dy;
            while self.wheel_acc.abs() >= WHEEL_NOTCH {
                let s = self.wheel_acc.signum();
                let lo = if !alt == self.xs_horizontal { self.xs_min_zoom() } else { XS_ZOOM_MIN };
                *self.xs_axis_mut(!alt) = (*self.xs_axis_mut(!alt) + s).clamp(lo, XS_ZOOM_MAX);
                self.wheel_acc -= WHEEL_NOTCH * s;
            }
            ui.input_mut(|i| {
                i.smooth_scroll_delta = Vec2::ZERO;
                i.raw_scroll_delta = Vec2::ZERO;
            });
        }
        let key = ui.id().with(("xs_bars", self.xs_horizontal));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(super::zoomfit::inner(avail)));
        let mut sa = egui::ScrollArea::both()
            .id_salt(("xs", self.xs_horizontal))
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let (px_, py_) = super::zoomfit::pending(ui.ctx(), key);
        if let Some(o) = px_ {
            sa = sa.horizontal_scroll_offset(o);
        }
        if let Some(o) = py_ {
            sa = sa.vertical_scroll_offset(o);
        }
        let out = sa.show(&mut child, |ui| self.xsheet_grid(ui));
        self.xs_view = (out.inner_rect.width(), out.inner_rect.height());
        ui.allocate_rect(avail, Sense::hover());
        // El zoom del eje horizontal de la pantalla: el tiempo en la línea, las capas en la hoja.
        let hmin = if self.xs_horizontal { self.xs_min_zoom() } else { XS_ZOOM_MIN };
        let hz = *self.xs_axis_mut(true);
        if let Some(z) = super::zoomfit::bars(ui, avail, key, out.state.offset, out.inner_rect.size(), out.content_size, Some((hz, hmin, XS_ZOOM_MAX))) {
            *self.xs_axis_mut(true) = z;
        }
    }

    /// Operaciones de celdas: 0 = ×2, 1 = invertir, 2 = ida y vuelta, 3 = vaciar.
    fn cell_op(&mut self, op: u8) {
        if self.locked_layer() {
            return;
        }
        let last = self.project.length - 1;
        let (l, a, b) = match self.sel {
            Some((l, a, b)) if l == self.cl => (l, a, b),
            _ => (self.cl, 0, last),
        };
        self.checkpoint();
        let len = self.project.length;
        let layer = &mut self.project.layers[l];
        match op {
            0 => {
                layer.double_timing();
                self.project.length = (len * 2).min(100_000);
                self.say("Tiempos duplicados: la escena dura el doble");
            }
            1 => {
                layer.reverse_range(a, b);
                self.say("Orden de los dibujos invertido");
            }
            2 => {
                let n = layer.swing_range(a, b, len);
                self.project.length = n.min(100_000);
                self.say("Ida y vuelta añadida");
            }
            _ => {
                layer.clear_range(a, b);
                self.say("Celdas vaciadas");
            }
        }
    }

    fn locked_layer(&mut self) -> bool {
        if self.layer().locked {
            self.say("La columna está bloqueada");
            true
        } else {
            false
        }
    }

    /// Orden de dibujo de las columnas: en vertical, la de más atrás a la izquierda.
    fn col_order(&self) -> Vec<usize> {
        let n = self.project.layers.len();
        let show = |i: &usize| !(self.hide_shy && self.project.layers[*i].shy && *i != self.cl);
        if self.xs_horizontal {
            (0..n).filter(show).collect()
        } else {
            (0..n).rev().filter(show).collect()
        }
    }

    fn xsheet_grid(&mut self, ui: &mut egui::Ui) {
        // Zoom del Xsheet: fila de 17 px a zoom 10 (de 5 a 16); fuente = fila − 5 px.
        let row_h = XS_ROW_BASE * self.xs_zoom / XS_ZOOM_DEFAULT;
        let cell_w = CELL_W_BASE * self.xs_zoom / XS_ZOOM_DEFAULT;
        let lane_h = self.lane_h();
        let col_w = self.col_w();
        let order = self.col_order();
        let nl = order.len();
        let len = self.project.length;
        let horiz = self.xs_horizontal;
        let size = if horiz {
            Vec2::new(NAME_W + len as f32 * cell_w + 40.0, HEAD_H + nl as f32 * lane_h)
        } else {
            Vec2::new((NUM_W + nl as f32 * col_w).max(ui.available_width()), HEAD_H + len as f32 * row_h + 20.0)
        };
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let o = resp.rect.min;
        let clip = ui.clip_rect();
        // Coordenadas "pegajosas": cabeceras y números siguen a la vista al desplazarse.
        let sx = clip.min.x.max(o.x);
        let sy = clip.min.y.max(o.y);
        let fps = self.project.fps.max(1);

        // Celdas visibles
        let (f0, f1) = if horiz {
            let a = ((clip.min.x - o.x - NAME_W) / cell_w).floor().max(0.0) as u32;
            (a, (((clip.max.x - o.x - NAME_W) / cell_w).ceil().max(0.0) as u32 + 1).min(len))
        } else {
            let a = ((clip.min.y - o.y - HEAD_H) / row_h).floor().max(0.0) as u32;
            (a, (((clip.max.y - o.y - HEAD_H) / row_h).ceil().max(0.0) as u32 + 1).min(len))
        };
        let cell_rect = |c: usize, f: u32| -> Rect {
            if horiz {
                Rect::from_min_size(Pos2::new(o.x + NAME_W + f as f32 * cell_w, o.y + HEAD_H + c as f32 * lane_h), Vec2::new(cell_w, lane_h))
            } else {
                Rect::from_min_size(Pos2::new(o.x + NUM_W + c as f32 * col_w, o.y + HEAD_H + f as f32 * row_h), Vec2::new(col_w, row_h))
            }
        };
        painter.rect_filled(resp.rect, 0.0, BG);
        let (sa, sb) = match self.sel {
            Some((l, a, b)) => (Some(l), (a, b)),
            None => (None, (1, 0)),
        };
        let picked = self.frame_sel();
        for (c, &li) in order.iter().enumerate() {
            let layer = &self.project.layers[li];
            let numbers: Vec<(u32, usize)> = layer.keys.keys().map(|k| (*k, layer.drawing_number(*k).unwrap_or(0))).collect();
            for f in f0..f1 {
                let r = cell_rect(c, f);
                let key_idx = if layer.keys.contains_key(&f) { numbers.iter().position(|(k, _)| *k == f).map(|i| numbers[i].1) } else { None };
                let shown = layer.key_at_or_before(f);
                let empty = shown.map_or(true, |k| layer.keys[&k].is_empty());
                let mut bg = if shown.is_some() && !empty { Color32::from_gray(0x3a) } else { BG };
                if key_idx.is_none() && shown.is_some() && !empty {
                    bg = Color32::from_gray(0x33);
                }
                if (sa == Some(li) && f >= sb.0 && f <= sb.1) || (li == self.cl && shown.is_some_and(|k| picked.contains(&k))) {
                    bg = CELL_SEL;
                }
                painter.rect_filled(r, 0.0, bg);
                if !layer.active_at(f) {
                    painter.rect_filled(r, 0.0, Color32::from_black_alpha(130));
                }
                let (edge_a, edge_b) = if horiz { (r.right_top(), r.right_bottom()) } else { (r.left_bottom(), r.right_bottom()) };
                painter.line_segment([edge_a, edge_b], stk(1.0, Color32::from_black_alpha(80)));
                if f % fps == 0 && f != 0 {
                    let (a, b) = if horiz { (r.left_top(), r.left_bottom()) } else { (r.left_top(), r.right_top()) };
                    painter.line_segment([a, b], stk(1.0, Color32::from_gray(0x88)));
                }
                let txt_col = if !layer.visible { Color32::from_gray(0x66) } else { TX };
                if let Some(i) = key_idx {
                    let label = if layer.keys[&f].is_empty() { "×".to_string() } else { format!("{}", i + 1) };
                    painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional((row_h - 5.0).clamp(8.0, 16.0)), txt_col);
                } else if shown.is_some() && !empty {
                    let (a, b) = if horiz {
                        (r.left_center(), r.right_center())
                    } else {
                        (r.center_top() + Vec2::new(0.0, 3.0), r.center_bottom() - Vec2::new(0.0, 3.0))
                    };
                    painter.line_segment([a, b], stk(1.0, Color32::from_gray(0x77)));
                }
                if layer.tracks.has_key_at(f) {
                    painter.rect_stroke(r.shrink(1.0), 0.0, stk(2.0, KEY_GOLD), EStrokeKind::Inside);
                }
                if f == self.frame {
                    painter.rect_stroke(r, 0.0, stk(1.0, ACCENT), EStrokeKind::Inside);
                }
            }
            // Barra de la capa: de su entrada a su salida, del color de su etiqueta.
            {
                let (bi, bo) = (layer.in_f, layer.out_frame(len));
                let col = if layer.label == 0 { with_alpha(MU, 0.7) } else { c32(LABELS[(layer.label as usize).min(LABELS.len() - 1)]) };
                let br = if horiz {
                    let (x0, x1) = (o.x + NAME_W + bi as f32 * cell_w, o.x + NAME_W + (bo + 1) as f32 * cell_w);
                    let y = o.y + HEAD_H + c as f32 * lane_h + lane_h - 5.0;
                    Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + 3.0))
                } else {
                    let (y0, y1) = (o.y + HEAD_H + bi as f32 * row_h, o.y + HEAD_H + (bo + 1) as f32 * row_h);
                    let x = o.x + NUM_W + c as f32 * col_w;
                    Rect::from_min_max(Pos2::new(x + 1.0, y0), Pos2::new(x + 4.0, y1))
                };
                painter.rect_filled(br, 1.0, col);
            }
            // Separador de columna
            let a = cell_rect(c, f0);
            let b = cell_rect(c, f1.max(1) - 1);
            if horiz {
                painter.hline(a.min.x..=b.max.x, a.max.y, stk(1.0, Color32::from_black_alpha(90)));
            } else {
                painter.vline(a.max.x, a.min.y..=b.max.y, stk(1.0, Color32::from_black_alpha(90)));
            }
        }

        // Números de fotograma (pegajosos)
        for f in f0..f1 {
            let r = if horiz {
                Rect::from_min_size(Pos2::new(o.x + NAME_W + f as f32 * cell_w, sy), Vec2::new(cell_w, HEAD_H))
            } else {
                Rect::from_min_size(Pos2::new(sx, o.y + HEAD_H + f as f32 * row_h), Vec2::new(NUM_W, row_h))
            };
            let cur = f == self.frame;
            painter.rect_filled(r, 0.0, if cur { ACCENT } else { BG3 });
            if f % fps == 0 && f != 0 {
                painter.line_segment(if horiz { [r.left_top(), r.left_bottom()] } else { [r.left_top(), r.right_top()] }, stk(1.0, Color32::from_gray(0x88)));
            }
            let show = !horiz || cur || f == 0 || (f + 1) % 5 == 0;
            if show {
                let (pos, al) = if horiz { (r.center(), Align2::CENTER_CENTER) } else { (r.right_center() - Vec2::new(6.0, 0.0), Align2::RIGHT_CENTER) };
                painter.text(pos, al, format!("{}", f + 1), FontId::proportional(10.5), if cur { Color32::WHITE } else { MU });
            }
        }

        // Cabeceras de columna (pegajosas)
        for (c, &li) in order.iter().enumerate() {
            let r = header_rect(horiz, c, o, sx, sy, lane_h, col_w);
            let layer = &self.project.layers[li];
            let on = li == self.cl;
            painter.rect_filled(r, 0.0, if on { SEL_BG } else { BG3 });
            painter.rect_stroke(r, 0.0, stk(1.0, LINE), EStrokeKind::Inside);
            let eye = Rect::from_min_size(r.right_top() - Vec2::new(44.0, 0.0), Vec2::new(20.0, r.height()));
            let lock = Rect::from_min_size(r.right_top() - Vec2::new(22.0, 0.0), Vec2::new(20.0, r.height()));
            draw_eye(&painter, eye, layer.visible, false);
            draw_lock(&painter, lock, layer.locked, false);
            let renaming = matches!(&self.renaming, Some((i, _, _)) if *i == li);
            if !renaming {
                let name_r = Rect::from_min_max(r.min + Vec2::new(6.0, 0.0), Pos2::new(eye.min.x - 2.0, r.max.y));
                let g = painter.layout_no_wrap(layer.name.clone(), FontId::proportional(12.0), if on { Color32::WHITE } else { TX });
                painter.with_clip_rect(name_r).galley(Pos2::new(name_r.min.x, name_r.center().y - g.size().y / 2.0), g, TX);
            }
        }
        let corner = Rect::from_min_size(Pos2::new(sx, sy), Vec2::new(if horiz { NAME_W } else { NUM_W }, HEAD_H));
        painter.rect_filled(corner, 0.0, BG3);
        painter.rect_stroke(corner, 0.0, stk(1.0, LINE), EStrokeKind::Inside);
        if horiz {
            painter.text(corner.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, "Columnas", FontId::proportional(11.0), MU);
        }

        // ---- interacción ----
        // Barras de las capas (entrada, salida) para reconocer dónde se pulsa.
        let bars: Vec<(u32, u32)> = self.project.layers.iter().map(|l| (l.in_f, l.out_frame(len))).collect();
        let hit = |p: Pos2| -> Hit {
            if corner.contains(p) {
                return Hit::Corner;
            }
            if horiz && p.y >= o.y + HEAD_H && p.x >= o.x + NAME_W {
                let c = ((p.y - o.y - HEAD_H) / lane_h).floor();
                if c >= 0.0 && (c as usize) < nl && (p.y - o.y - HEAD_H) - c * lane_h >= lane_h - 8.0 {
                    let li = order[c as usize];
                    let (bi, bo) = bars[li];
                    let (x0, x1) = (o.x + NAME_W + bi as f32 * cell_w, o.x + NAME_W + (bo + 1) as f32 * cell_w);
                    if p.x >= x0 - 4.0 && p.x <= x1 + 4.0 {
                        let part = if p.x < x0 + 6.0 { 0 } else if p.x > x1 - 6.0 { 2 } else { 1 };
                        return Hit::Bar(li, part);
                    }
                }
            }
            for (c, &li) in order.iter().enumerate() {
                let r = header_rect(horiz, c, o, sx, sy, lane_h, col_w);
                if r.contains(p) {
                    let part = if p.x >= r.max.x - 22.0 { 2 } else if p.x >= r.max.x - 44.0 { 1 } else { 0 };
                    return Hit::Header(li, part);
                }
            }
            let (num_hit, f, c) = if horiz {
                (p.y < sy + HEAD_H, ((p.x - o.x - NAME_W) / cell_w).floor(), ((p.y - o.y - HEAD_H) / lane_h).floor())
            } else {
                (p.x < sx + NUM_W, ((p.y - o.y - HEAD_H) / row_h).floor(), ((p.x - o.x - NUM_W) / col_w).floor())
            };
            if f < 0.0 || f as u32 >= len {
                return Hit::None;
            }
            if num_hit {
                return Hit::Frame(f as u32);
            }
            if c >= 0.0 && (c as usize) < nl {
                return Hit::Cell(order[c as usize], f as u32);
            }
            Hit::None
        };
        let ptr = resp.interact_pointer_pos();
        let hp = ptr.map(hit).unwrap_or(Hit::None);
        // egui da por empezado un arrastre cuando el puntero ya se movió: lo que se arrastra se decide por dónde se pulsó.
        let pressed_at = ui.input(|i| i.pointer.press_origin()).or(ptr);
        let grabbed = pressed_at.map(hit).unwrap_or(Hit::None);
        // Arrastrar la barra de una capa: los extremos recortan, el cuerpo mueve la capa entera en el tiempo.
        let bar_id = ui.id().with("xs_bar");
        if resp.drag_started() {
            if let (Hit::Bar(li, part), Some(p)) = (grabbed, pressed_at) {
                self.checkpoint();
                self.cl = li;
                let f0 = ((p.x - o.x - NAME_W) / cell_w).floor() as i64;
                let (bi, bo) = bars[li];
                ui.data_mut(|d| d.insert_temp(bar_id, (li, part, f0, 0i32, bi, bo)));
            }
        }
        let bar_drag: Option<(usize, u8, i64, i32, u32, u32)> = ui.data(|d| d.get_temp(bar_id));
        if let (Some((li, part, f0, applied, bi0, bo0)), Some(p)) = (bar_drag, ptr) {
            if resp.dragged() {
                let d = (((p.x - o.x - NAME_W) / cell_w).floor() as i64 - f0) as i32;
                let last = len.saturating_sub(1);
                // Lo que diga el modelo vale para la capa y para su pareja enlazada.
                let done = match part {
                    // Mover el borde izquierdo recorta: un video o un sonido empiezan desde más adelante.
                    0 => self.project.trim_layer_in(li, (bi0 as i64 + d as i64).max(0) as u32),
                    2 => {
                        let o2 = (bo0 as i64 + d as i64).clamp(self.project.layers[li].in_f as i64, last as i64) as u32;
                        self.project.trim_layer_out(li, if o2 >= last { None } else { Some(o2) })
                    }
                    _ => {
                        let diff = d - applied;
                        let real = if diff != 0 { self.project.shift_layer(li, diff) } else { Some(0) };
                        if let Some(real) = real.filter(|r| *r != 0) {
                            ui.data_mut(|dd| dd.insert_temp(bar_id, (li, part, f0, applied + real, bi0, bo0)));
                        }
                        real.is_some()
                    }
                };
                if !done {
                    self.say(LINK_LOCKED);
                }
                self.changed = true;
            }
            if resp.drag_stopped() {
                ui.data_mut(|dd| dd.remove::<(usize, u8, i64, i32, u32, u32)>(bar_id));
            }
        }
        let drag_id = ui.id().with("xs_drag_col");
        if resp.drag_started() && bar_drag.is_none() {
            if let Hit::Header(li, 0) = grabbed {
                ui.data_mut(|d| d.insert_temp(drag_id, li));
            }
        }
        let dragging_col: Option<usize> = ui.data(|d| d.get_temp(drag_id));
        if let (Some(from), Some(p)) = (dragging_col, ptr) {
            if resp.dragged() {
                painter.text(p + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, "Mover columna aquí", FontId::proportional(11.0), ACCENT2);
            }
            if resp.drag_stopped() {
                ui.data_mut(|d| d.remove::<usize>(drag_id));
                if let Hit::Header(to, _) | Hit::Cell(to, _) = hit(p) {
                    self.move_layer_to(from, to);
                }
            }
        } else if bar_drag.is_none() && ui.data(|d| d.get_temp::<u32>(ui.id().with("xs_move"))).is_none() && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
            match hp {
                Hit::Cell(li, f) => {
                    self.playing = false;
                    let block = self.project.layers[li].key_at_or_before(f);
                    // Lo elegido se mira antes de mover el cabezal, y la nueva elección se anota con él ya en su sitio.
                    let before = if li == self.cl { self.frame_sel() } else { Default::default() };
                    self.frame = f;
                    if pressed && ctrl {
                        // Ctrl: suma o quita ese dibujo.
                        let mut set = before;
                        if let Some(k) = block {
                            if !set.remove(&k) {
                                set.insert(k);
                            }
                        }
                        self.cl = li;
                        self.sel = None;
                        self.set_frame_sel(set);
                    } else if pressed && !shift && block.is_some_and(|k| before.contains(&k)) {
                        // Se pulsó sobre lo elegido: empieza a moverse. Sobre lo demás, arrastrar elige (abajo).
                        self.cl = li;
                        self.sel = None;
                        self.set_frame_sel(before);
                        ui.data_mut(|d| d.insert_temp(ui.id().with("xs_move"), f));
                    } else if ctrl {
                    } else if pressed {
                        // Mayús extiende desde el tramo marcado o, tras elegir con Ctrl, desde el primer dibujo elegido.
                        let from = match self.sel {
                            _ if !shift => None,
                            Some((l, a, _)) if l == li => Some(a),
                            _ => before.first().copied(),
                        };
                        let a = from.unwrap_or(f);
                        self.sel = Some((li, a.min(f), a.max(f)));
                        ui.data_mut(|d| d.insert_temp(ui.id().with("xs_anchor"), a));
                        self.cl = li;
                        // Un clic elige el dibujo que se ve ahí; con Mayús, todos los del rango.
                        let set = match self.sel {
                            Some((_, a, b)) => self.project.layers[li].blocks_in(a, b, len),
                            _ => Default::default(),
                        };
                        self.set_frame_sel(set);
                    } else if let Some((l, _, _)) = self.sel {
                        if l == li {
                            let anchor: u32 = ui.data(|d| d.get_temp(ui.id().with("xs_anchor"))).unwrap_or(f);
                            self.sel = Some((li, anchor.min(f), anchor.max(f)));
                            let set = self.project.layers[li].blocks_in(anchor.min(f), anchor.max(f), len);
                            self.set_frame_sel(set);
                        }
                    }
                }
                Hit::Frame(f) => {
                    self.playing = false;
                    self.frame = f;
                }
                _ => {}
            }
        }
        // Arrastre de los dibujos elegidos: al soltar sobre otro, se mueven ahí; soltar en el mismo sitio es un clic.
        let move_id = ui.id().with("xs_move");
        if let Some(from) = ui.data(|d| d.get_temp::<u32>(move_id)) {
            let (released, down, at) = ui.input(|i| (i.pointer.primary_released(), i.pointer.primary_down(), i.pointer.interact_pos()));
            // Solo vale soltar en lo que está a la vista: fuera de ahí no se mueve nada.
            let over = at.filter(|p| clip.contains(*p)).map(hit);
            // Esc cancela. Se mira la tecla apretada porque otros atajos pueden haber gastado la pulsación.
            if ui.input(|i| i.key_down(egui::Key::Escape)) {
                ui.data_mut(|d| d.remove::<u32>(move_id));
                self.say("Movimiento cancelado");
                return;
            }
            if down && resp.dragged() {
                if let Some(p) = at {
                    painter.text(p + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, "Mover dibujos · Esc cancela", FontId::proportional(11.0), ACCENT2);
                    // Cerca de un borde la hoja se desplaza, para llegar a lo que no se ve.
                    let (at_p, lo, hi) = if horiz { (p.x, clip.min.x + NAME_W, clip.max.x) } else { (p.y, clip.min.y + HEAD_H, clip.max.y) };
                    let step = if at_p > hi - 28.0 { -12.0 } else if at_p < lo + 28.0 { 12.0 } else { 0.0 };
                    if step != 0.0 && clip.expand(40.0).contains(p) {
                        ui.scroll_with_delta(if horiz { Vec2::new(step, 0.0) } else { Vec2::new(0.0, step) });
                        ui.ctx().request_repaint();
                    }
                }
                // La línea de destino: dónde quedará lo que se mueve.
                if let Some(Hit::Cell(li, f)) = over {
                    let blocks = self.project.layers[li].drawing_blocks(len);
                    let to = (li == self.cl).then(|| self.drop_slot(f)).flatten();
                    let edge = to.and_then(|i| blocks.get(i).map(|b| b.0).or_else(|| blocks.last().map(|b| b.0 + b.1)));
                    if let (Some(edge), Some(c)) = (edge, order.iter().position(|x| *x == li)) {
                        let r = cell_rect(c, edge);
                        if horiz {
                            painter.vline(r.min.x, r.y_range(), stk(3.0, ACCENT));
                        } else {
                            painter.hline(r.x_range(), r.min.y, stk(3.0, ACCENT));
                        }
                    }
                }
            }
            if released || !down {
                ui.data_mut(|d| d.remove::<u32>(move_id));
                match over {
                    Some(Hit::Cell(li, f)) if li == self.cl && f == from => {
                        // Clic sobre lo elegido sin arrastrar: queda solo ese dibujo.
                        self.sel = Some((li, f, f));
                        self.frame = f;
                        let set = self.project.layers[li].key_at_or_before(f).into_iter().collect();
                        self.set_frame_sel(set);
                    }
                    Some(Hit::Cell(li, f)) if li == self.cl => {
                        if let Some(to) = self.drop_slot(f) {
                            self.move_frames(to);
                        }
                    }
                    _ => {}
                }
            }
        }
        if resp.clicked() {
            match hp {
                Hit::Header(li, 1) => self.project.layers[li].visible = !self.project.layers[li].visible,
                Hit::Header(li, 2) => self.project.layers[li].locked = !self.project.layers[li].locked,
                Hit::Header(li, _) => {
                    self.cl = li;
                    self.sel = None;
                }
                _ => {}
            }
        }
        if resp.double_clicked() {
            match hp {
                Hit::Header(li, 0) => self.renaming = Some((li, self.project.layers[li].name.clone(), true)),
                Hit::Cell(li, f) if !self.project.layers[li].keys.contains_key(&f) => {
                    self.cl = li;
                    self.frame = f;
                    self.add_key(false);
                }
                _ => {}
            }
        }
        if let Some(Hit::Bar(_, part)) = resp.hover_pos().map(hit) {
            ui.ctx().set_cursor_icon(if part == 1 { egui::CursorIcon::Grab } else { egui::CursorIcon::ResizeHorizontal });
            resp.clone().on_hover_text(["Arrastra para cambiar la entrada de la capa", "Arrastra para mover la capa en el tiempo (con sus dibujos y claves)", "Arrastra para cambiar la salida de la capa"][part as usize]);
        }
        if let Some(Hit::Header(_, part)) = resp.hover_pos().map(hit) {
            let tip = ["Clic: elegir · doble clic: renombrar · arrastrar: reordenar", "Visible", "Bloquear"][part as usize];
            resp.clone().on_hover_text(tip);
        }
        if self.last_scroll_frame != Some(self.frame) {
            if let Some(c) = order.iter().position(|l| *l == self.cl) {
                let r = cell_rect(c, self.frame);
                ui.scroll_to_rect(r.expand2(if horiz { Vec2::new(cell_w * 3.0, 0.0) } else { Vec2::new(0.0, row_h * 3.0) }), None);
            }
            self.last_scroll_frame = Some(self.frame);
        }
        self.rename_box(ui, &order, o, sx, sy);
        resp.context_menu(|ui| {
            ui.label(RichText::new(format!("Fotograma {} · {}", self.frame + 1, self.layer().name)).strong());
            ui.separator();
            for (label, act) in [
                ("Nuevo dibujo   N", 0),
                ("Duplicar dibujo   D", 1),
                ("Eliminar dibujo   Supr", 2),
                ("Copiar dibujo", 3),
                ("Pegar dibujo", 4),
                ("Insertar fotograma   F5", 5),
                ("Quitar fotograma   Mayús+F5", 6),
                ("Fijar clave de animación   K", 7),
            ] {
                if ui.button(label).clicked() {
                    ui.close_menu();
                    match act {
                        0 => self.add_key(false),
                        1 => self.add_key(true),
                        2 => self.delete_key(),
                        3 => self.copy_any(),
                        4 => self.paste_any(),
                        5 => self.insert_frame(),
                        6 => self.remove_frame(),
                        _ => self.set_xkey(None),
                    }
                }
            }
        });
    }

    fn rename_box(&mut self, ui: &mut egui::Ui, order: &[usize], o: Pos2, sx: f32, sy: f32) {
        let Some((li, mut buf, first)) = self.renaming.take() else { return };
        let Some(c) = order.iter().position(|l| *l == li) else { return };
        let r = header_rect(self.xs_horizontal, c, o, sx, sy, self.lane_h(), self.col_w());
        let edit = Rect::from_min_max(r.min + Vec2::new(2.0, 2.0), Pos2::new(r.max.x - 46.0, r.max.y - 2.0));
        let resp = ui.put(edit, egui::TextEdit::singleline(&mut buf).font(FontId::proportional(12.0)));
        if first {
            resp.request_focus();
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        if resp.lost_focus() && !first {
            let name = buf.trim();
            if !name.is_empty() {
                self.project.layers[li].name = name.to_string();
            }
        } else {
            self.renaming = Some((li, buf, false));
        }
    }
}

fn header_rect(horiz: bool, c: usize, o: Pos2, sx: f32, sy: f32, lane_h: f32, col_w: f32) -> Rect {
    if horiz {
        Rect::from_min_size(Pos2::new(sx, o.y + HEAD_H + c as f32 * lane_h), Vec2::new(NAME_W, lane_h))
    } else {
        Rect::from_min_size(Pos2::new(o.x + NUM_W + c as f32 * col_w, sy), Vec2::new(col_w, HEAD_H))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AudioRef, VideoRef};

    /// Arrastra en la línea de tiempo horizontal desde `from` (posición en la rejilla) `cells` cuadros, como lo hace el ratón:
    /// pulsar, moverse poco a poco y soltar.
    fn drag(app: &mut LeonApp, ctx: &egui::Context, from: Pos2, cells: f32) {
        let dx = cells * CELL_W_BASE * app.xs_zoom / XS_ZOOM_DEFAULT;
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        // El reloj sigue corriendo entre un arrastre y el siguiente.
        let mut t = ctx.input(|i| i.time) + 1.0;
        let mut frame = |events: Vec<egui::Event>| {
            t += 0.02;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 900.0))), time: Some(t), events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                let before = super::super::meta_of(&app.project);
                app.meta_skip = false;
                app.frame_no += 1;
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| app.xsheet_grid(ui));
                app.track_meta(ctx, &before);
            });
        };
        frame(vec![egui::Event::PointerMoved(from)]);
        frame(vec![]);
        frame(vec![button(from, true)]);
        for k in [0.15, 0.6, 1.0] {
            frame(vec![egui::Event::PointerMoved(from + Vec2::new(dx * k, 0.0))]);
        }
        frame(vec![button(from + Vec2::new(dx, 0.0), false)]);
        frame(vec![]);
    }

    /// Un punto de la barra de la primera capa: `edge` 0 = junto a la entrada, 1 = centro, 2 = junto a la salida.
    fn bar(app: &LeonApp, edge: u8) -> Pos2 {
        let cell = CELL_W_BASE * app.xs_zoom / XS_ZOOM_DEFAULT;
        let l = &app.project.layers[0];
        let (x0, x1) = (NAME_W + l.in_f as f32 * cell, NAME_W + (l.out_frame(app.project.length) + 1) as f32 * cell);
        Pos2::new([x0 + 3.0, (x0 + x1) / 2.0, x1 - 3.0][edge as usize], HEAD_H + app.lane_h() - 4.0)
    }

    #[test]
    fn dragging_the_edges_of_a_bar_trims_every_kind_of_layer() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        // Con «captura» no hay copias de seguridad ni archivos de sesión.
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.xs_horizontal = true;

        let mut video = Layer::new("video");
        video.kind = LayerKind::Video;
        video.video = Some(VideoRef { path: "C:/no/existe.mp4".into(), rel: None, name: "v".into(), audio: false, key: "0".repeat(32), frames: 40, start: 0, rate: 24.0, base_fps: 24, per_frame: false });
        let mut audio = Layer::new("audio");
        audio.kind = LayerKind::Audio;
        audio.audio = Some(AudioRef { path: "C:/no/existe.wav".into(), rel: None, name: "a".into(), offset: 0.0, params: Default::default(), video_key: None, picked: false, source: None });
        for mut layer in [Layer::new("dibujo"), video, audio] {
            let name = layer.name.clone();
            layer.in_f = 4;
            layer.out_f = Some(35);
            app.project.layers = vec![layer];
            app.project.length = 48;
            app.project.fps = 24;
            app.cl = 0;
            let range = |app: &LeonApp| (app.project.layers[0].in_f, app.project.layers[0].out_f);

            let from = bar(&app, 0);
            drag(&mut app, &ctx, from, 6.0);
            assert_eq!(range(&app), (10, Some(35)), "{name}: borde izquierdo");
            let l = &app.project.layers[0];
            assert!(l.video.as_ref().map_or(true, |v| v.start == 6), "{name}: se ve desde más adelante");
            assert!(l.audio.as_ref().map_or(true, |a| (a.offset - 0.25).abs() < 1e-4), "{name}: suena desde más adelante");

            let from = bar(&app, 2);
            drag(&mut app, &ctx, from, -8.0);
            assert_eq!(range(&app), (10, Some(27)), "{name}: borde derecho");

            let from = bar(&app, 1);
            drag(&mut app, &ctx, from, 5.0);
            assert_eq!(range(&app), (15, Some(32)), "{name}: el centro mueve");
        }
    }

    #[test]
    fn dragging_a_linked_bar_edits_both_and_one_undo_puts_them_back() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = LeonApp::new(&cc, Some("captura.png".into()), None);
        app.xs_horizontal = true;
        app.project = crate::model::Project::blank(640, 360, 24, 48);
        app.project.insert_video(0, 4, VideoRef { path: "C:/no/existe.mp4".into(), name: "v".into(), key: "0".repeat(32), frames: 32, rate: 24.0, base_fps: 24, audio: true, ..Default::default() });
        app.cl = 0;
        let pair = |app: &LeonApp| -> Vec<(u32, Option<u32>, Option<u32>, Option<f32>)> { app.project.layers[..2].iter().map(|l| (l.in_f, l.out_f, l.video.as_ref().map(|v| v.start), l.audio.as_ref().map(|a| a.offset))).collect() };
        let start = pair(&app);
        for (edge, cells, in_f, out_f) in [(0, 6.0, 10, 35), (2, -8.0, 4, 27), (1, 5.0, 9, 40)] {
            let from = bar(&app, edge);
            drag(&mut app, &ctx, from, cells);
            let moved = pair(&app);
            assert_eq!((moved[0].0, moved[0].1), (in_f, Some(out_f)), "borde {edge}");
            assert_eq!((moved[0].0, moved[0].1), (moved[1].0, moved[1].1), "borde {edge}: el audio va con el video");
            app.do_undo();
            assert_eq!(pair(&app), start, "borde {edge}: un solo Deshacer");
        }
    }
}
