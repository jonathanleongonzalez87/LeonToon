//! Buscador de comandos (F3), como en Blender (Issue #217): un cuadro de texto sobre el visor que filtra una lista de acciones
//! según el modo (objeto o edición). Solo invoca acciones que ya existen en los menús y atajos; no reimplementa nada.
//!
//! El registro y el filtrado son lógica pura con pruebas; el pegamento con la aplicación va debajo.

use super::modal::Kind;
use super::*;

/// Modo en que se abre el buscador.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Obj,
    Edit,
}

/// En qué modos aparece un comando.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Modes {
    Obj,
    Edit,
    Both,
}

impl Modes {
    fn has(self, m: Mode) -> bool {
        matches!((self, m), (Modes::Both, _) | (Modes::Obj, Mode::Obj) | (Modes::Edit, Mode::Edit))
    }
}

pub(super) struct Command {
    pub name: String,
    /// Palabras extra para encontrarlo (sinónimos, sin tildes o con ellas: da igual).
    pub keywords: &'static str,
    /// Atajo que se muestra a la derecha ("" si no tiene).
    pub shortcut: String,
    pub modes: Modes,
    pub run: Box<dyn Fn(&mut LeonApp)>,
}

fn cmd(name: impl Into<String>, keywords: &'static str, shortcut: impl Into<String>, modes: Modes, run: impl Fn(&mut LeonApp) + 'static) -> Command {
    Command { name: name.into(), keywords, shortcut: shortcut.into(), modes, run: Box::new(run) }
}

/// Minúsculas y sin tildes, para comparar sin fijarse en ellas.
pub(super) fn norm(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Índices de los comandos que se ven con esa búsqueda. Vacía: el último usado primero y el resto en orden del registro.
/// Con texto: coincidencia por subcadena en el nombre (primero) o en las palabras clave, en el orden del registro.
pub(super) fn filter(cmds: &[Command], query: &str, mode: Mode, last: Option<&str>) -> Vec<usize> {
    let q = norm(query.trim());
    let visible = || cmds.iter().enumerate().filter(|(_, c)| c.modes.has(mode));
    if q.is_empty() {
        let first = last.and_then(|l| visible().find(|(_, c)| c.name == l).map(|(i, _)| i));
        return first.into_iter().chain(visible().map(|(i, _)| i).filter(|i| Some(*i) != first)).collect();
    }
    let by_name: Vec<usize> = visible().filter(|(_, c)| norm(&c.name).contains(&q)).map(|(i, _)| i).collect();
    let by_key = visible().filter(|(i, c)| !by_name.contains(i) && norm(c.keywords).contains(&q)).map(|(i, _)| i);
    by_name.iter().copied().chain(by_key.collect::<Vec<_>>()).collect()
}

/// Un comando de G, S o R: el modal exige el puntero sobre el visor, y al elegir en el buscador el puntero no tiene por qué estarlo.
fn modal(kind: Kind) -> impl Fn(&mut LeonApp) {
    move |a| {
        a.viewer_seen = (a.frame_no, true);
        a.modal_start(kind);
    }
}

/// Vista 3D: abre la vista si estaba cerrada y la pone en el ángulo pedido.
fn view3(v: u8) -> impl Fn(&mut LeonApp) {
    move |a| {
        a.view3d = true;
        a.set_v3(v);
    }
}

/// Todos los comandos. Mismos nombres y atajos que los menús y la guía F1.
pub(super) fn registry() -> Vec<Command> {
    use Modes::{Both, Edit, Obj};
    let mut v: Vec<Command> = Vec::new();
    // Transformar la capa (modo objeto) o lo elegido (modo edición).
    v.push(cmd("Mover", "trasladar desplazar transformar capa g", "G", Both, modal(Kind::Move)));
    v.push(cmd("Escalar", "tamano agrandar achicar transformar capa s", "S", Both, modal(Kind::Scale)));
    v.push(cmd("Girar", "rotar transformar capa r", "R", Both, modal(Kind::Rotate)));
    // Herramientas: cada una en su modo (las de mirar valen en los dos).
    for t in Tool::ALL {
        let modes = if t.obj_only() {
            Obj
        } else if t.edit_only() {
            Edit
        } else {
            Both
        };
        let kw: &'static str = match t {
            Tool::Select => "elegir mover capa",
            Tool::RotateObj => "girar capa",
            Tool::Anchor => "pivote centro",
            Tool::Camera => "camara",
            Tool::Brush => "dibujar pintar pixeles",
            Tool::Vector => "dibujar linea trazo",
            Tool::Pen => "bezier curva dibujar",
            Tool::Text => "escribir letras",
            Tool::Shape => "rectangulo elipse circulo linea figura",
            Tool::Eraser => "borrar goma",
            Tool::Fill => "rellenar bote pintura color",
            Tool::Picker => "color gotero",
            Tool::Hand => "desplazar mover vista",
            Tool::RotateView => "girar vista",
            Tool::Zoom => "acercar alejar lupa",
        };
        v.push(cmd(format!("Herramienta: {}", t.name()), kw, t.letter(), modes, move |a| a.set_tool(t)));
    }
    v.push(cmd("Seleccionar todo", "elegir todo trazos", "Ctrl+A", Edit, |a| {
        a.obj_mode = false;
        a.tool = Tool::Select;
        a.select_all();
    }));
    v.push(cmd("Voltear horizontal", "espejo trazos", "", Edit, |a| a.picked_flip(true)));
    v.push(cmd("Voltear vertical", "espejo trazos", "", Edit, |a| a.picked_flip(false)));
    v.push(cmd("Limpiar cuadro", "borrar dibujo vaciar", "", Edit, |a| a.clear_drawing()));
    // Capas (modo objeto).
    v.push(cmd("Agregar capa…", "nueva crear", "Mayús+A", Obj, |a| a.add_menu = Some(Pos2::new(560.0, 260.0))));
    for kind in LayerKind::ALL.into_iter().filter(|k| *k != LayerKind::Precomp) {
        v.push(cmd(format!("Agregar capa: {}", kind.label()), "nueva crear", "", Obj, move |a| a.add_layer_kind(kind)));
    }
    v.push(cmd("Duplicar capa", "copiar clonar", "Ctrl+J", Obj, |a| a.duplicate_layer()));
    v.push(cmd("Eliminar capa", "borrar quitar", "", Obj, |a| a.delete_layer()));
    v.push(cmd("Pasar la capa a 3D / 2D", "profundidad plano espacio", "", Obj, |a| {
        let i = a.cl;
        a.toggle_3d(i);
    }));
    v.push(cmd("Papel cebolla de la capa", "onion skin", "", Obj, |a| {
        let i = a.cl;
        if a.project.layers[i].kind.has_onion() {
            a.project.layers[i].onion = !a.project.layers[i].onion;
        } else {
            a.say("Esta capa no tiene papel cebolla");
        }
    }));
    // Comunes.
    v.push(cmd("Cambiar entre modo objeto y modo edición", "tab alternar", "Tab", Both, |a| a.toggle_mode()));
    v.push(cmd("Deshacer", "atras undo", "Ctrl+Z", Both, |a| a.do_undo()));
    v.push(cmd("Rehacer", "adelante redo", "Ctrl+Mayús+Z", Both, |a| a.do_redo()));
    v.push(cmd("Guardar", "proyecto archivo", "Ctrl+S", Both, |a| {
        a.save();
    }));
    v.push(cmd("Importar video…", "video mp4 mov importar", "", Both, |a| a.import_video()));
    v.push(cmd("Localizar video…", "video mover archivo enlazar", "", Both, |a| a.locate_video()));
    v.push(cmd("Separar video y audio", "desenlazar enlace", "", Obj, |a| a.separate_linked(a.cl)));
    v.push(cmd("Vaciar caché de video…", "video limpiar espacio disco", "", Both, |a| a.open_empty_cache()));
    v.push(cmd("Abrir o cerrar la vista 3D", "2d espacio escena", "Ctrl+3", Both, |a| a.toggle_view3d()));
    v.push(cmd("Vista 3D: frontal", "frente", "Num 1", Both, view3(4)));
    v.push(cmd("Vista 3D: lateral", "derecha costado", "Num 3", Both, view3(3)));
    v.push(cmd("Vista 3D: superior", "arriba planta", "Num 7", Both, view3(2)));
    v.push(cmd("Vista 3D: cámara", "camara", "Num 0", Both, view3(0)));
    v.push(cmd("Vista 3D: lado contrario", "opuesta atras invertir", "Num 9", Both, |a| {
        a.view3d = true;
        a.flip_view_3d();
    }));
    v.push(cmd("Vista 3D: ortográfica o perspectiva", "ortografica proyeccion", "Num 5", Both, |a| {
        a.view3d = true;
        a.ortho = !a.ortho;
        a.say(if a.ortho { "Vista ortográfica" } else { "Vista en perspectiva" });
    }));
    v.push(cmd("Mostrar u ocultar las herramientas", "barra panel izquierda", "T", Both, |a| a.show_toolbar = !a.show_toolbar));
    v.push(cmd("Mostrar u ocultar la barra lateral", "propiedades panel derecha", "N", Both, |a| a.show_n = !a.show_n));
    v.push(cmd("Papel cebolla general", "onion skin", "O", Both, |a| {
        a.onion = !a.onion;
        a.say(if a.onion { "Papel cebolla activado" } else { "Papel cebolla desactivado" });
    }));
    v.push(cmd("Guía rápida y atajos", "ayuda help", "F1", Both, |a| a.show_help = true));
    for k in RoomKind::ALL {
        v.push(cmd(format!("Ir a la sala: {}", k.def().name), "pestana", "", Both, move |a| a.goto_room_kind(k)));
    }
    v
}

/// El buscador abierto.
pub(super) struct CmdMenu {
    cmds: Vec<Command>,
    mode: Mode,
    query: String,
    /// Fila resaltada dentro del resultado filtrado.
    sel: usize,
    /// Primer cuadro: pide el foco del cuadro de texto.
    fresh: bool,
}

impl LeonApp {
    /// F3: abre el buscador con la lista del modo actual.
    pub(super) fn open_commands(&mut self) {
        let mode = if self.obj_mode { Mode::Obj } else { Mode::Edit };
        self.cmd_menu = Some(CmdMenu { cmds: registry(), mode, query: String::new(), sel: 0, fresh: true });
    }

    pub(super) fn commands_menu(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.cmd_menu.take() else { return };
        let last = self.cmd_last.clone();
        let hits_before = filter(&m.cmds, &m.query, m.mode, last.as_deref());
        // Teclas antes de dibujar el cuadro de texto, para que Intro y las flechas sean de la lista.
        let (down, up, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape) || i.consume_key(Modifiers::NONE, Key::F3),
            )
        });
        let n = hits_before.len();
        if down && n > 0 {
            m.sel = (m.sel + 1) % n;
        }
        if up && n > 0 {
            m.sel = (m.sel + n - 1) % n;
        }
        let moved = down || up;
        let mut run: Option<usize> = if enter { hits_before.get(m.sel).copied() } else { None };
        let screen = ctx.screen_rect();
        let width = 440.0f32.min(screen.width() - 16.0);
        let pos = Pos2::new(screen.center().x - width / 2.0, screen.min.y + 90.0);
        let out = egui::Area::new(egui::Id::new("cmd_menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::default()
                .fill(BG2)
                .stroke(stk(1.0, LINE_STRONG))
                .corner_radius(9.0)
                .inner_margin(egui::Margin::same(6))
                .shadow(egui::epaint::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(115) })
                .show(ui, |ui| {
                    ui.set_width(width - 12.0);
                    let before = m.query.clone();
                    let edit = ui.add(egui::TextEdit::singleline(&mut m.query).hint_text("Buscar un comando…").desired_width(f32::INFINITY));
                    if m.fresh {
                        edit.request_focus();
                        m.fresh = false;
                    }
                    if m.query != before {
                        m.sel = 0;
                    }
                    let hits = filter(&m.cmds, &m.query, m.mode, last.as_deref());
                    m.sel = m.sel.min(hits.len().saturating_sub(1));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                        if hits.is_empty() {
                            ui.label(RichText::new("Sin resultados").size(12.0).color(INK3));
                        }
                        for (row, &i) in hits.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                            if row == m.sel {
                                ui.painter().rect_filled(r, 5.0, BG4);
                                if moved {
                                    resp.scroll_to_me(None);
                                }
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, 5.0, with_alpha(BG4, 0.5));
                            }
                            let c = &m.cmds[i];
                            ui.painter().text(r.left_center() + Vec2::new(8.0, 0.0), Align2::LEFT_CENTER, &c.name, FontId::proportional(12.5), TX);
                            if !c.shortcut.is_empty() {
                                ui.painter().text(r.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, &c.shortcut, FontId::monospace(11.0), INK3);
                            }
                            if resp.clicked() {
                                run = Some(i);
                            }
                        }
                    });
                });
        });
        let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).map_or(false, |p| !out.response.rect.contains(p));
        if let Some(i) = run {
            self.cmd_last = Some(m.cmds[i].name.clone());
            (m.cmds[i].run)(self);
        } else if !(esc || (outside && self.frame_no > 1)) {
            self.cmd_menu = Some(m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, keywords: &'static str, modes: Modes) -> Command {
        cmd(name, keywords, "", modes, |_| {})
    }

    fn sample() -> Vec<Command> {
        vec![
            c("Mover", "trasladar", Modes::Both),
            c("Pincel", "dibujar pintar papel", Modes::Edit),
            c("Punto de anclaje", "pivote", Modes::Obj),
            c("Guardar", "archivo", Modes::Both),
            c("Papel cebolla", "onion", Modes::Both),
        ]
    }

    fn names(cmds: &[Command], hits: &[usize]) -> Vec<String> {
        hits.iter().map(|i| cmds[*i].name.clone()).collect()
    }

    #[test]
    fn vacio_muestra_todo_lo_del_modo_en_orden() {
        let s = sample();
        assert_eq!(names(&s, &filter(&s, "", Mode::Obj, None)), ["Mover", "Punto de anclaje", "Guardar", "Papel cebolla"]);
        assert_eq!(names(&s, &filter(&s, "  ", Mode::Edit, None)), ["Mover", "Pincel", "Guardar", "Papel cebolla"]);
    }

    #[test]
    fn subcadena_sin_mayusculas_ni_tildes() {
        let s = sample();
        assert_eq!(names(&s, &filter(&s, "CEBOLLA", Mode::Obj, None)), ["Papel cebolla"]);
        assert_eq!(names(&s, &filter(&s, "anc", Mode::Obj, None)), ["Punto de anclaje"]);
        let t = vec![c("Cámara unificada", "", Modes::Both), c("Rotación", "", Modes::Both)];
        assert_eq!(filter(&t, "camara", Mode::Obj, None), [0]);
        assert_eq!(filter(&t, "CÁMARA", Mode::Obj, None), [0]);
        assert_eq!(filter(&t, "rotacion", Mode::Edit, None), [1]);
        assert!(filter(&t, "zzz", Mode::Obj, None).is_empty());
    }

    #[test]
    fn palabras_clave_y_nombre_primero() {
        let s = sample();
        assert_eq!(names(&s, &filter(&s, "pivote", Mode::Obj, None)), ["Punto de anclaje"]);
        // «pa» está en el nombre de «Papel cebolla» y solo en las palabras clave de «Pincel» (papel).
        assert_eq!(names(&s, &filter(&s, "pa", Mode::Edit, None)), ["Papel cebolla", "Pincel"]);
    }

    #[test]
    fn el_modo_filtra() {
        let s = sample();
        assert!(filter(&s, "pincel", Mode::Obj, None).is_empty());
        assert!(filter(&s, "anclaje", Mode::Edit, None).is_empty());
        assert_eq!(filter(&s, "guardar", Mode::Edit, None), [3]);
    }

    #[test]
    fn el_ultimo_comando_va_primero_solo_con_la_busqueda_vacia() {
        let s = sample();
        assert_eq!(names(&s, &filter(&s, "", Mode::Obj, Some("Guardar"))), ["Guardar", "Mover", "Punto de anclaje", "Papel cebolla"]);
        // Si el último no es de este modo, no aparece ni descoloca.
        assert_eq!(names(&s, &filter(&s, "", Mode::Obj, Some("Pincel"))), ["Mover", "Punto de anclaje", "Guardar", "Papel cebolla"]);
        // Con texto manda la coincidencia.
        assert_eq!(names(&s, &filter(&s, "pa", Mode::Obj, Some("Guardar"))), ["Papel cebolla"]);
    }

    #[test]
    fn el_registro_es_valido() {
        let r = registry();
        let mut seen = std::collections::HashSet::new();
        for c in &r {
            assert!(!c.name.trim().is_empty(), "comando sin nombre");
            assert!(seen.insert(c.name.clone()), "nombre repetido: {}", c.name);
        }
        for mode in [Mode::Obj, Mode::Edit] {
            let n = filter(&r, "", mode, None).len();
            assert!(n >= 20, "pocos comandos en {mode:?}: {n}");
        }
        // Mover, Escalar y Girar existen en los dos modos; las herramientas de dibujo solo en edición.
        assert_eq!(filter(&r, "Mover", Mode::Obj, None).first().map(|i| r[*i].name.as_str()), Some("Mover"));
        assert!(filter(&r, "Pincel", Mode::Obj, None).is_empty());
        assert!(!filter(&r, "Pincel", Mode::Edit, None).is_empty());
        assert!(filter(&r, "Punto de anclaje", Mode::Edit, None).is_empty());
        assert!(!filter(&r, "Punto de anclaje", Mode::Obj, None).is_empty());
        assert!(!filter(&r, "sala", Mode::Obj, None).is_empty());
    }
}
