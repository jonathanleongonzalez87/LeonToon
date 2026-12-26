# propiedades-3d-camara — Propiedades 3D como en el software profesional y cámara de uno y dos nodos

Base: rama `feat/camara-posicion-giro` (Refs #208: posición X/Y y giro de la cámara en `effective_at` y `view3d`) sobre `main` con #210 (perspectiva por profundidad). Este plan **requiere que #208 esté mergeado** antes de la Fase 3 (la Fase 1 y 2 solo necesitan la rama). Aquí no hay `CLAUDE.md` de proyecto, `docs/ROADMAP.md` ni `docs/aprendizajes.md`, y no existe plan anterior de la misma línea (no hay deuda previa que heredar; se revisó `docs/pendientes.md`, no menciona cámara ni 3D). No toca infraestructura (todo es local, sin hosting ni claves).

## Objetivo
Una persona que anima en 3D ve en la línea de tiempo de montaje las propiedades de una capa 3D y de la cámara como en el software profesional de motion graphics (anclaje, posición, escala, orientación, rotación X/Y/Z, opacidad; en la cámara, además, punto de interés), las anima con claves, y lo que fija se **ve** inclinado en perspectiva en el visor, la vista de cámara y la exportación. Las capas 2D no cambian en nada.

## Decisiones de diseño (con su porqué)

**D1. Un componente extra = una `Prop` nueva; el formato de archivo no cambia.** `PKey.v` sigue siendo `[f32; 2]`. Los componentes nuevos son `Prop` nuevas con su propio mapa en `Tracks` (`#[serde(default)]`, vacío = sin animar). Por qué no `PKey.v: [f32;3]`: un archivo viejo trae `v: [x, y]` y fallaría al leer sin un deserializador a medida; y `Scale` guarda `[s, 0.0]`, así que el `0.0` de «y» no se distingue de un «y = 0» real (no se puede migrar a ciegas). Por qué no un campo `z` dentro de `PKey`: dos fuentes de verdad para la profundidad (la pista `Depth` ya existe y animó proyectos). Con Props nuevas, un archivo viejo se lee idéntico y uno nuevo abierto en una versión vieja solo pierde lo que esa versión no conoce (serde ignora campos desconocidos; `Tracks` no usa `deny_unknown_fields`).
- Las variantes nuevas van **al final** del `enum Prop` (después de `Echo`) para no mover los discriminantes: el código del audio indexa `p as usize - Prop::AUDIO[0] as usize` y el montaje indexa `animated[p as usize]`.
- `Prop::ALL` (6, imagen 2D) **no cambia**: la usan el panel N (`panels.rs:668-720`), `set_all`, `eval`, tests. Se añade `Prop::SPACE` (las nuevas) y `EVERY` las incluye (mover, borrar, desplazar, duplicar, `sanitize`, `shift_from`, `remove_at` ya iteran `EVERY`, así que heredan el comportamiento sin tocarlas).

Props nuevas (valor en `v[0]`, o `v[0..2]` donde se indica): `AnchorZ`, `ScaleY`, `ScaleZ`, `Orient` (`v` = X, Y), `OrientZ`, `RotX`, `RotY`, `Interest` (`v` = X, Y), `InterestZ`. Existentes que cambian de papel sin cambiar de datos: `Depth` = **Z de Posición**, `Rotation` = **Rotación Z**, `Scale` = X de Escala.
- **Escala Y/Z guardan una proporción respecto a X** (defecto 1.0), no un valor absoluto. Por qué: `set_changed` compara `p.of(new) != p.of(old)` por propiedad; si Y fuera absoluta (`s*ky`), editar X cambiaría también la clave de Y. Con proporción, una capa vieja (solo `Scale`) es uniforme sin migrar, y animar X sin tocar Y escala ambas. La interfaz muestra `x`, `s*ky`, `s*kz` y al editar Y convierte `ky = v / s` (si `|s| < 1e-4` se ignora la edición: documentado).

**D2. Estado evaluado en `XKey`: un sub-struct `Space3` (Copy, `#[serde(default)]`).** `XKey` recibe `pub sp: Space3 { az, ky, kz, rx, ry, ox, oy, oz, poi: [f32;3] }` con `Default` (ky = kz = 1). Por qué un sub-struct y no 10 campos: el único literal completo de `XKey` está en `Default` (verificado con grep: el resto usa `..XKey::default()`), así que añadirlo no rompe ningún sitio, y `compose`, `is_identity` y `apply` lo tratan como un bloque («si `sp` es identidad, camino de hoy, bit a bit»).

**D3. Agrupar claves de varias Prop en una fila: *almacenadas por separado, mostradas y manipuladas como unidad*.** `Row::Prop(li, Prop)` se mantiene; la `Prop` de la fila es la «cabeza» (`Anchor`, `Position`, `Scale`, `Orient`, `RotX`, `RotY`, `Rotation`, `Opacity`, `Interest`) y `Prop::row_members(self, space: bool) -> &'static [Prop]` da sus componentes (`Position` → `[Position]` en 2D, `[Position, Depth]` en 3D; `Anchor` → `+AnchorZ`; `Scale` → `+ScaleY, ScaleZ`; `Orient` → `+OrientZ`; `Interest` → `+InterestZ`). Por qué cabeza en vez de un `Row::Group3`: los tests de filas (`Row::Prop(1, Prop::Anchor)`) y todos los `match` sobre `Row` siguen igual; por qué no una sola pista de 3 componentes: ver D1.
- Operaciones nuevas en `Tracks` (todas sobre los miembros): `row_frames(head, space)` (unión de cuadros; es lo que dibuja los rombos), `row_has(head, space)` (cronómetro encendido si alguno tiene claves), `row_set_key(head, space, f)` (pone clave en todos los miembros muestreando su valor actual), `row_remove_key`, `row_move_key`, `row_clear`, `row_fill_at(head, space, f)`.
- **Invariante que mantiene la interfaz, no el evaluador**: un rombo = clave en todos los miembros. Al editar un componente en el cuadro `f` y existir ya clave en cualquier miembro (o al crearla), se llama `row_fill_at` (los demás miembros reciben clave con su valor actual). El evaluador tolera cualquier mezcla (un proyecto viejo con claves de `Position` y de `Depth` en cuadros distintos muestra la unión de rombos y se evalúa igual que antes): nada se migra ni se reescribe.
- Los rombos de la fila de **2D** y las filas de una sola Prop son idénticos a hoy.

**D4. La Profundidad actual pasa a ser la Z de Posición sin cambiar de datos.** `Layer.depth` (el plano BG/MG/FG o la distancia de la cámara) y la pista `Depth` (desplazamiento) siguen sumándose (`depth_at`). La fila muestra `depth_at(f)` (antes mostraba solo el desplazamiento: un FG a z=600 decía «z 0»); al editar se guarda `dz = valor - layer.depth`. El botón «Cambiar de espacio» (2D/BG/MG/FG) sigue poniendo `Layer.depth` como hoy.

**D5. Orden de rotaciones como en el software profesional:** `M = Rz(r) · Ry(ry) · Rx(rx) · Rz(oz) · Ry(oy) · Rx(ox)` (Orientación primero, luego X, Y, Z). `r` es la `Rotation` de siempre y queda la más externa: por eso un padre con giro 2D compone sumando `r` (como hoy) y los tests de padres no cambian. Convención de signo de `Rz`: la de `XKey::apply` (`x*cos - y*sin`, y hacia abajo). Rx/Ry: positivo = el lado superior/derecho se aleja de la cámara (documentarlo en la ayuda de la fila). Si `rx = ry = ox = oy = 0` (sin inclinación) la orientación Z se pliega en `r` (`r + oz`) en un único sitio (`XKey::folded`, usado al principio de `effective_inner`) y todo el camino afín de hoy sigue valiendo.

**D6. Cómo se dibuja una inclinación en perspectiva: un plano proyectado es una homografía; se alabea la capa ya dibujada.** `tiny-skia` solo es afín, así que:
- Una capa 3D **sin** inclinación y con cámara sin rotación X/Y/orientación/interés sigue por el camino afín de hoy (`effective_at`: escala de perspectiva + traslación + giro). Cero cambio de píxeles, cero costo extra, los 348 tests intactos.
- Una capa 3D **con** inclinación (o con cámara que gira en 3D) pasa por `Project::layer_homography(li, f) -> Option<[[f32;3];3]>` (nuevo, en `app/src/space3d.rs`): devuelve `Some` solo cuando hace falta. `render.rs` dibuja la capa **plana** (transformación identidad × escala de salida) en un `Pixmap` temporal con la misma rutina de hoy (sirve igual para vectores, mapas de bits, texto, Time Code, Stop Motion, color sólido y precomposición: un solo mecanismo, ninguna rama nueva por tipo) y la **alabea** con `warp_over`: para cada píxel destino del rectángulo envolvente (con borde recortado a la pantalla) se invierte la homografía, se comprueba que la profundidad es mayor a 40 (el mismo mínimo de `perspective_at`; evita lo que queda detrás de la cámara) y se muestrea el origen bilineal premultiplicado (fuera = transparente, así el borde sale suavizado). Luego se compone con opacidad y modo de fusión como hoy (`draw_pixmap` con identidad).
- Por qué esto y no proyectar los puntos de los trazos: (a) cubre bitmaps, texto y fotos con el mismo código; (b) un trazo proyectado punto a punto cambia el grosor de forma no afín (habría que teselar); (c) la teselación en rejilla de triángulos con `tiny-skia` deja costuras de antialias. Costo: la nitidez de un trazo vectorial muy ampliado por perspectiva (`k > 1.5`) baja porque se dibuja plano a la escala de salida y se estira (aceptado; mejora posible a futuro: dibujar el plano a `scale * clamp(k_centro, 1, 2)`, queda como deuda).
- **Visor 2D**: hoy, con `has_blend_at(f)`, `paint_scene` ya compone toda la escena con `render_scene_opts` y la muestra como textura. Se añade `has_tilt_at(f)` (alguna capa visible con `layer_homography = Some`) y `let blended = has_blend_at(f) || has_tilt_at(f)`. Así el visor y la exportación usan literalmente el mismo código (cero divergencia) y solo se paga el costo cuando hay inclinación. Pierde papel cebolla y trazo en vivo de esas capas mientras haya inclinación (igual que ya ocurre con modos de fusión; se avisa en la barra de estado).
- **Vista 3D (`view3d.rs`)** tiene su propia proyección: aquí se añade `XKey::apply3(w, h, p) -> [f32;3]` (la misma matriz, devuelve x, y de escena y desplazamiento z) y `map` pasa `vl.p(x, y, z + dz3)`; los rectángulos y trazos se ven inclinados sin alabeo (la proyección ya es perspectiva por vértice).

**D7. Matemática única.** Todo vive en `app/src/space3d.rs` (nuevo; `model.rs` ya tiene 3412 líneas): `Mat3`, `rot_x/rot_y/rot_z`, `XKey::rotation()`, `XKey::apply3`, `Rig` (pose de la cámara), `Project::camera_rig(f)`, `Project::layer_homography`. Coordenadas centradas: el origen es el centro del encuadre; la cámara por defecto está en `(0, 0, -CAM_DIST)` mirando hacia +Z, con `CAM_DIST = 2400`.
- Punto del dibujo `p` (coordenadas de encuadre) → mundo: `W = (ax + x, ay + y, z) + M·S·(p - (w/2 + ax, h/2 + ay), -az)` con `S = diag(s, s·ky, s·kz)` y `z = Layer::z_at(f)` (la profundidad propia, igual que `perspective_at` hoy). Esto reproduce `XKey::apply` cuando no hay inclinación.
- Cámara → vista: `v = Rcᵀ · (W - C)`, `C = (cam.x, cam.y, cam.depth_at(f))`; pantalla `= (w/2, h/2) + (v.x, v.y) · CAM_DIST / v.z`. Sin rotación X/Y, `v.z = z - zcam` y `v.xy = Rz(-r)(q - c - cam.xy)`: es exactamente lo de `effective_at` y el test `la_camara_mueve_y_gira_lo_que_ve_pero_no_las_capas_2d` (r = 90 → `effective_at.r = -90`) sigue valiendo.
- Homografía de la capa: sea `A` la matriz 3×3 cuyas columnas son `M·S·e_x`, `M·S·e_y` y el término constante de `W` (las tres coordenadas son afines en `(u, v, 1)`); `B = Rcᵀ · (A con C restada de la 3.ª columna)`; `H = [CAM_DIST·B₀ + (w/2)·B₂; CAM_DIST·B₁ + (h/2)·B₂; B₂]`. Se multiplica por la escala de salida a cada lado (`S_out · H · S_out⁻¹`).
- **Padres y colecciones**: `XKey::compose` conserva la inclinación del hijo (`sp` propio; `parent.r` se suma a `r`, `parent.s` multiplica `s`, y el pliegue del anclaje suma la parte Z a `dz`). La inclinación 3D **de un padre no se hereda** (fuera de alcance; ver deuda).
- Cámaras (Fase 3): `Rig.rot` de **un nodo** = `M` con los valores de la capa Cámara (Orientación, Rotación X/Y/Z). De **dos nodos** = base «mirar a»: `fwd = normalize(I - C)`, `I = Interest` (mismo origen centrado, defecto `(0,0,0)`), `right = normalize(up_mundo × fwd)` con `up_mundo = (0,-1,0)` (y hacia abajo), `up = fwd × right`; luego se aplica `Rz(r)` (la Rotación Z de la cámara = alabeo, conserva el sentido de hoy «Giro de la cámara»). Con el defecto `I = (0,0,0)` y `C = (0,0,-2400)` la imagen es idéntica a la de un nodo sin giro: cambiar de tipo no salta. En dos nodos las filas Orientación y Rotación X/Y no se muestran ni se aplican (otros programas las dejan activas; se simplifica porque componer dos orientaciones no aporta y se documenta). Si `I == C` (dirección nula) se usa la rotación de un nodo.

## Fases
Cada fase se puede fusionar sola, con `cargo test` verde y la app usable. Orden recomendado: 1 → 2 → 3; las fases 2 y 3 se pueden lanzar en la misma entrega que la 1 si se quiere que ningún control quede sin efecto visible (ver Riesgos de la Fase 1).

---

### Fase 1 — Datos, filas del montaje y edición con claves

**Resultado:** en el montaje, una capa 3D y la Cámara muestran las filas habituales del software profesional, con valores editables y claves; las capas 2D se ven y se comportan igual que hoy. Todavía no se dibujan Rotación X/Y, Orientación, Escala Y/Z ni Anclaje Z (se guardan y se animan).

**Criterios de aceptación**
- [ ] `cargo test` pasa con los 348 existentes (modificados solo los dos que codifican la lista de filas 3D: ver Pruebas) y los nuevos.
- [ ] Un proyecto guardado antes de esta fase (fixture sintético con `Layer` 3D con claves de `Depth`, de `Position` y de `Rotation`, JSON sin ningún campo nuevo) se abre sin error y `Tracks::eval(f)` da exactamente lo mismo que antes, cuadro a cuadro (test con igualdad exacta de `XKey` para f en 0..=30).
- [ ] Guardar y abrir una capa con las Props nuevas devuelve `Tracks` iguales (`serde_json` ida y vuelta) y una capa sin Props nuevas **no** escribe campos nuevos (`skip_serializing_if` / mapas vacíos: el JSON de una capa 2D es byte a byte el de antes).
- [ ] Capa 2D desplegada: `Anchor, Position, Scale, Rotation, Opacity` (mismas filas y mismo orden; Posición x e y en una fila con valores horizontales). Capa 3D: `Anchor(x,y,z), Position(x,y,z), Scale(x,y,z), Orient(x,y,z), RotX, RotY, Rotation(=Rotación Z), Opacity`. Cámara de un nodo: `Position, Orient, RotX, RotY, Rotation`; sin filas de anclaje, escala ni opacidad aunque estén vacías (si tienen claves se siguen mostrando con «U»).
- [ ] Cronómetro de la fila Posición de una capa 3D: pone clave en `Position` y `Depth` del cuadro actual; apagarlo borra las dos. Un rombo por cuadro en la unión de cuadros de los miembros. Doble clic en la fila crea clave en todos los miembros; clic derecho la borra en todos; arrastrar la mueve en todos.
- [ ] Editar solo la Z de Posición en un cuadro donde ya hay clave de `Position` crea clave de `Depth` en ese cuadro y `Position` no cambia; el valor mostrado en una capa FG (`Layer.depth = plane_z(2)`) es `depth_at`, y al editar a un valor `v` queda `dz = v - layer.depth`.
- [ ] Editar la Escala Y de una capa 3D con `s = 2` a `4` guarda `ScaleY = 2.0` (proporción) y la Escala X sigue en 2.
- [ ] Capa con `locked` no se edita (igual que hoy en `Act::EditValue`).
- [ ] Teclas `A P S R T` siguen mostrando la fila correspondiente; se añaden `Mayús`-combinaciones no nuevas: `R` en una capa 3D muestra Orient, RotX, RotY y Rotación Z juntas (como en el software profesional: «R» abre las rotaciones); `U` muestra las animadas, incluyendo las de las Props nuevas.
- [ ] Se revierte el cambio de etiquetas de `montage.rs` de #208 (`"Posición X · Y"`, `"Posición Z (distancia)"`, `"Giro de la cámara"`): las etiquetas salen de `Prop::row_label(is_camera, ...)`.

**Archivos**
- `app/src/tracks.rs`: variantes nuevas al final de `Prop`; `SPACE`, `EVERY` ampliada (14 → 23), `name`, `default_value` (`ScaleY/ScaleZ` = 1.0, el resto 0), `of`/`put` para las nuevas (sobre `XKey.sp`), `is_space()`, `row_members`, `row_label`; los 9 mapas nuevos en `Tracks` (+ `map`, `map_mut`); `eval` recorre `ALL` y `SPACE`; `set_changed` recorre `ALL` + `SPACE` (ahí vive la comparación por Prop); `set_all` no crea pistas nuevas (igual que Depth: solo si ya existen o el valor no es el defecto); las operaciones `row_*` de D3; `sanitize`: `ScaleY/Z` acotada (-50..50), ángulos finitos (ya cubierto por el `retain` de `is_finite`).
- `app/src/model.rs`: `Space3` y `XKey.sp` (+ `is_identity`, `compose` que conserva `sp`; el camino sin `sp` queda igual); `Layer::z_at` sin cambios.
- `app/src/app/montage.rs`: `Info.animated` y `build_rows_ex` pasan de `[bool; 6]` a `[bool; Prop::COUNT]` indexado con `Prop::index()` (nuevo; mismo valor que `as usize`); `build_rows_ex` decide las filas con `rows_for(kind_is_camera, is3d, cam_two_node)` en vez del filtro `keep` de Depth; `prop_key` (letra) para las nuevas; `Row::Prop` pinta el valor con 1, 2 o 3 `DragValue` (ancho calculado, `x`/`y`/`z` como prefijo) según los miembros; `mt_grid` usa `row_frames`; `Act::Stopwatch/AddKey/DeleteKey/MoveKey` llaman a las `row_*`; `Act::EditValue` termina con `row_fill_at`; `mt_keys` añade que `R` muestre las cuatro rotaciones de una capa 3D (`Reveal::Props` acepta lista).
- `app/src/app/edit.rs`: `toggle_stopwatch(p)` usa `row_*` cuando `p` es cabeza de grupo (lo llama el panel N con una sola Prop: se mantiene el comportamiento de una Prop para `Prop::Depth`, que el panel muestra aparte).
- `app/src/app/panels.rs`: sin cambios funcionales (sigue usando `Prop::ALL`; si compila con `ALL` intacta no se toca). Opcional: mostrar `Prop::name()` nuevo no hace falta.
- `app/src/main.rs`/`lib` (donde se declaren los módulos): `mod space3d;` queda para la Fase 2 (esta fase no lo necesita).

**Pasos**
1. Pruebas en `tracks.rs`: lectura de fixture viejo (eval igual), ida y vuelta, `row_members`, `row_set_key/remove/move/fill/clear`, `Prop::index()` = discriminante de las 14 antiguas (protege la indexación del audio).
2. `Space3` + `XKey.sp` + `Prop` nuevas + mapas + `eval/of/put`.
3. Operaciones `row_*`.
4. `build_rows_ex` con `rows_for`; adaptar `animated`.
5. Pintado de valores y rombos en `mt_grid`; acciones; teclas.
6. Revertir etiquetas de #208.

**Pruebas**
- Unitarias (datos sintéticos): las de arriba, más `build_rows`: 2D = 5 filas (el test `sin_desplegar_hay_una_fila...` queda igual: `3 + 1 + 5`); 3D = 8; cámara de un nodo = 5; dos nodos = `Interest, Position, Rotation` (3, en la Fase 3).
- Se **modifica** `la_profundidad_solo_sale_en_las_capas_3d` (afirmaba `(5, 6)` filas y una fila `Depth` propia; ahora `(5, 8)` y `Depth` no es fila sino miembro de `Position`). Se modifica el helper `animated(n)` de los tests de `montage.rs` (cambia el tamaño del array). Ningún otro test cambia; si otro falla, es un error de la fase, no del test.
- Con datos reales: abrir `Project::demo()` (tiene capas BG/MG/FG y cámara), desplegar una capa 3D y la cámara, poner clave de Posición en dos cuadros, editar Z, deshacer/rehacer (`Act::Checkpoint` debe seguir cubriendo el cambio de varias Props), guardar y reabrir.

**Riesgos**
- Seguridad: archivos de proyecto de terceros con `NaN`/infinitos en las Props nuevas: ya los descarta `sanitize` (`is_finite`); `ScaleY/ScaleZ` acotadas. Sin rutas ni procesos nuevos.
- Rendimiento y costo: `EVERY` pasa de 14 a 23 mapas: `frames()`, `has_key_at`, `eval` iteran 9 `BTreeMap` más (vacíos: ~ns cada uno). `eval` se llama por capa por cuadro: 100 capas × 9 mapas vacíos = <1 µs. Sin medición necesaria, pero comprobar que el montaje de 100 capas desplegadas sigue fluido (`cargo test --release` no mide UI: mirarlo a mano).
- UX: si la Fase 1 se fusiona sola, 5 controles (Rot X/Y, Orientación, Escala Y/Z, Anclaje Z) guardan valores pero no cambian la imagen hasta la Fase 2: poner en el tooltip de esas filas «Se dibuja desde la siguiente versión» o fusionar 1+2 juntas. Decisión recomendada: fusionar 1 y 2 en la misma entrega.

---

### Fase 2 — Dibujo de rotaciones, orientación y escala 3D en el visor y la exportación

**Resultado:** Rotación X/Y y Orientación inclinan la capa en perspectiva en el visor 2D, la vista de cámara 3D, la vista 3D orbital y la exportación; Escala Y/Z y Anclaje Z cambian la imagen.

**Criterios de aceptación**
- [ ] `cargo test` verde (todos los de la Fase 1 y los 348 originales).
- [ ] Prueba de regresión de píxeles: `render_frame(&p, f, 0.25)` de un proyecto con capas 3D **sin** inclinación da exactamente los mismos bytes que en `main` (test que compara contra una renderización con `layer_homography` forzada a `None`; el camino afín no se toca).
- [ ] Propiedad matemática (`space3d.rs`): para una capa 3D con `rx = ry = 0`, la homografía mapea los cuatro vértices del encuadre a los mismos puntos que `effective_at(..).apply` (tolerancia 0.01 px). Con `ry = 60°`, el borde que se aleja es más corto en pantalla que el que se acerca, y `rx = 180°` voltea la capa verticalmente (espejo).
- [ ] Prueba de exportación: capa 3D con un rectángulo sólido, `ry = 45°`, `render_frame(&p, 0, 1.0)`: el píxel central conserva el color; el ancho horizontal ocupado por el color es < 0.85 × el de `ry = 0`; un píxel fuera del trapecio es el fondo; con `ry = 90°` no hay pánico ni NaN (el plano es de canto: se omite).
- [ ] Capa 3D con la Posición Z detrás de la cámara (`v.z <= 40`): no se dibuja y no hay pánico.
- [ ] En el visor 2D, con una capa inclinada, `paint_scene` usa la ruta compuesta (`has_tilt_at(f)`); sin inclinación, la ruta de siempre (test sobre `has_tilt_at`).
- [ ] Vista 3D: los vértices proyectados de una capa con `ry = 45°` en vista de cámara coinciden con la proyección de `layer_homography` en los 4 vértices (tolerancia 0.5 px, test de `Proj` con `cam_view = true`).
- [ ] Rendimiento medido: una capa 1920×1080 inclinada tarda < 40 ms en `render_frame(.., 1.0)` y una de 1280×720 al 0.5 < 10 ms (medir con `std::time::Instant` en un test `#[ignore]` y pegar los números en el PR). Si no se cumple, limitar el bucle al rectángulo envolvente proyectado y paralelizar por filas.
- [ ] Una capa 2D, una colección, una precomposición y una capa de audio **no** reciben homografía.

**Archivos**
- `app/src/space3d.rs` (nuevo): `Mat3`, `rot_*`, `XKey::rotation/folded/apply3`, `Rig` (en esta fase solo `Rig::from_default` y `Rig` con `x, y, z, r`; la rotación 3D de cámara es Fase 3), `Project::layer_homography`, `Project::has_tilt_at`; con sus pruebas.
- `app/src/model.rs`: `effective_inner` empieza con `XKey::folded()`; `compose` conserva `sp` y pliega el anclaje 3D (parte Z a `dz`).
- `app/src/render.rs`: `draw_layer` calcula `layer_homography`; si es `Some`: dibuja la capa plana en un `Pixmap` temporal (refactor mínimo: el cuerpo de `draw_layer` pasa a recibir `t`, `op` y `blend` como argumentos; el camino sin inclinación llama con los mismos valores de hoy) y llama a `warp_over`; `warp_over` (nuevo, bucle por píxel, bilinear premultiplicado, recorte por profundidad mínima 40, `rayon` solo si ya es dependencia: comprobar `Cargo.toml`, si no, sin paralelizar).
- `app/src/app/canvas.rs`: `let blended = has_blend_at(f) || has_tilt_at(f)`; mensaje de estado cuando hay inclinación.
- `app/src/app/view3d.rs`: `map` usa `apply3`; las esquinas del rectángulo de la capa también (para que el marco se vea inclinado).
- `app/src/app/select.rs` / `edit.rs` / `penui.rs` / `smview.rs`: **sin cambios** (siguen con `effective_at`, la aproximación afín: ver riesgos de UX).

**Pasos**
1. `space3d.rs` con pruebas de matemática pura (sin UI): rotaciones, `apply3` = `apply` sin inclinación, homografía vs `effective_at`.
2. `warp_over` con una prueba de píxeles sintética (un `Pixmap` de 2 colores).
3. Integrar en `draw_layer` (refactor mínimo) y prueba de regresión byte a byte del camino afín.
4. `canvas.rs` (`blended`).
5. `view3d.rs` (`apply3`).
6. Medir tiempos y pegarlos.

**Pruebas**
- Unitarias: las de los criterios, todas con datos inventados (rectángulos de color, `Project::demo()`).
- Datos reales: abrir un proyecto con dibujos reales (el demo o uno del usuario), inclinar una capa 3D con RotY 45° y comprobar en el visor, en la vista de cámara y en un PNG exportado que coinciden (comparar visualmente los tres; el PNG es el que manda).

**Riesgos**
- Seguridad: ninguna superficie nueva (sin E/S). Un proyecto con ángulos enormes o `NaN` no debe colgar el bucle: la homografía se descarta si algún elemento no es finito o el determinante es < 1e-9.
- Rendimiento y costo: el visor 2D re-renderiza toda la escena cada repintado mientras haya inclinación (igual que con fusión hoy): 1280×720 a escala visor ≈ 20–40 ms según capas (estimación; medir). Mitigación si molesta: no re-renderizar si ni el cuadro ni el proyecto cambiaron (clave de caché `(frame, revisión del proyecto, escala)`); se deja como deuda salvo que la medición supere 33 ms. El alabeo reserva un `Pixmap` por capa inclinada (1920×1080×4 ≈ 8 MB) que se libera al salir de `draw_layer`.
- UX: las asas del visor (mover, girar, anclaje) usan la transformación afín (`effective_at`), así que sobre una capa inclinada el asa queda aproximada, no exacta; se acepta y se anota. Las 2D no se tocan.

---

### Fase 3 — Cámara de uno y de dos nodos, con su parámetro en la interfaz

**Resultado:** la capa Cámara tiene un tipo (un nodo / dos nodos). De un nodo se orienta con Orientación y Rotaciones X/Y/Z; de dos nodos mira a un Punto de interés animable. Su posición, su punto de interés y sus rotaciones se aplican a lo que se ve en el visor, la vista de cámara 3D y la exportación.

**Criterios de aceptación**
- [ ] `cargo test` verde; todos los de las fases anteriores sin cambios, incluido `la_camara_mueve_y_gira_lo_que_ve_pero_no_las_capas_2d`.
- [ ] Un proyecto anterior (sin campo de tipo de cámara) se abre como **un nodo** y se ve exactamente igual que antes (test: campo `#[serde(default)]` = `OneNode`; una capa no-cámara no escribe el campo: `skip_serializing_if`).
- [ ] Con `CameraKind::TwoNode`, `I = (0,0,0)` y la cámara en su sitio por defecto, la proyección de las capas 3D es idéntica (tolerancia 1e-3 px en los 4 vértices) a la de un nodo sin rotación.
- [ ] Un nodo: `RotY = 30°` de la cámara desplaza hacia la izquierda lo que ve (las capas se corren en dirección contraria al giro) y deja de ser simétrico en perspectiva; las capas 2D no se mueven.
- [ ] Dos nodos: mover `Interest` en X de 0 a 400 entre dos cuadros hace que a mitad de camino (`f` intermedio) lo que se ve gire de forma continua (monótono, sin saltos); `I == C` no produce NaN.
- [ ] Cambiar el tipo de la cámara en la interfaz conserva `Position` y las claves existentes; las filas pasan de `Orient, RotX, RotY` a `Interest` y viceversa; las claves de las Props ocultas **no se borran** (vuelven al cambiar de tipo).
- [ ] La capa Cámara nueva (`LayerKind::Camera` creada desde el menú) nace de un nodo.
- [ ] El marco de la cámara de la vista 3D orbital (el dibujo de la cámara y su pirámide de visión, `view3d.rs` ~línea 492 y 597) se orienta con la misma `Rig` y, en dos nodos, dibuja la línea hasta el punto de interés.
- [ ] `layer_homography` devuelve `Some` para las capas 3D cuando la cámara tiene rotación X/Y/Orientación (un nodo) o es de dos nodos con dirección distinta de +Z; `None` en caso contrario (camino afín, con los costos de la Fase 2).
- [ ] Exportación de un cuadro con cámara de un nodo con `RotY = 20°` coincide (misma forma de trapecios) con la vista de cámara 3D: comparación de los 4 vértices de una capa entre `layer_homography` y `Proj::p` (< 0.5 px).

**Archivos**
- `app/src/model.rs`: `pub enum CameraKind { OneNode, TwoNode }` (`#[default] OneNode`, `Serialize/Deserialize`, `label()`); `Layer.cam: CameraKind` con `#[serde(default, skip_serializing_if = "CameraKind::is_default")]`; `Layer::new` lo inicializa. `camera_z_at` se mantiene.
- `app/src/space3d.rs`: `Rig` completa (D7: `rot` de un nodo y de dos nodos), `Project::camera_rig(f)`, `effective_at` usa `camera_rig` solo para decidir camino afín vs. homografía (el afín conserva `cam.x/y/r` de #208).
- `app/src/tracks.rs`: `Interest` e `InterestZ` ya existen desde la Fase 1; defecto de `Interest` = `(0, 0, 0)`; `rows_for` ya los usa.
- `app/src/app/montage.rs`: en la fila `Row::Group` de una capa Cámara, un `ComboBox` «Un nodo / Dos nodos» (acción `Act::SetCameraKind(li, kind)` con `Act::Checkpoint`); `rows_for` recibe `cam_two_node`.
- `app/src/app/view3d.rs`: `Cam`/`Proj` pasan a usar `Rig` (sustituye `Cam { x, y, z, r }` y el giro manual de `Proj::p`); el dibujo de la cámara (líneas ~492-600) usa su rotación.
- `app/src/app/edit.rs`: crear una cámara fija `cam = OneNode` (ya es el defecto; sin cambio funcional).
- `app/src/app/panels.rs`: la ficha de la capa (línea ~960) muestra el tipo de cámara en solo lectura (una línea).

**Pasos**
1. Pruebas de `Rig` (puro): un nodo = `M`; dos nodos con `I` por defecto = identidad; casos de `I == C`; vertical (mirar arriba/abajo con `fwd ∥ up_mundo`: usar `right = (1,0,0)` como respaldo).
2. `CameraKind` + campo + serde (+ prueba de archivo viejo).
3. `camera_rig`, `layer_homography` usa la cámara completa; `effective_at` conserva su camino afín.
4. `view3d.rs` con `Rig`.
5. Combo en el montaje y `rows_for` por tipo.
6. Comprobación visual con una cámara que orbita un par de capas, comparando visor, vista de cámara y PNG.

**Pruebas**
- Unitarias con datos inventados: las de los criterios; `Project` con una cámara, tres capas 3D y una 2D.
- Datos reales: `Project::demo()` con la cámara del demo: animar `RotY` de 0 a 30° en 24 cuadros y exportar dos fotogramas PNG (inicio, mitad); animar `Interest` en el modo de dos nodos y comparar.

**Riesgos**
- Seguridad: `Interest` y rotaciones salen de un archivo: `sanitize` ya valida números finitos; `Rig` normaliza con guarda (`len < 1e-6` → un nodo).
- Rendimiento y costo: con cámara que gira en 3D, **todas** las capas 3D visibles pasan por el alabeo (antes solo las inclinadas): N capas × ~10 ms a 1280×720. 10 capas ≈ 100 ms por cuadro de exportación a escala 1.0 (aceptable; 24 fps × 10 s ≈ 25 s de más en 240 cuadros: informar en la barra de progreso existente de `export_sequence_range`, que ya tiene cancelación). En el visor, mismo caso: puede requerir la caché de la Fase 2 (clave de caché por cuadro).
- UX: gimbal lock con `RotX = ±90°` en un nodo (limitación conocida de ángulos de Euler, igual que en el software profesional); en dos nodos con la cámara justo encima del punto de interés la base es inestable (respaldo de arriba). Ocultar `Orient/RotX/RotY` en dos nodos puede confundir a quien viene de otro programa de motion graphics: tooltip explicativo en el combo.

---

## Notas de implementación (Fases 1 y 2, hechas)
Cambios respecto al plan, decididos al implementar:
- **`Warp` en vez de `Option`**: `Project::layer_warp(li, f)` devuelve `Flat` (camino afín), `Matrix(h)` o `Hidden` (hace falta homografía pero el plano está de canto o los números no valen: no se dibuja; con `Option` una capa a `ry = 90°` habría caído al camino afín y se habría dibujado sin inclinar). `layer_homography` queda como atajo. `has_tilt_at` es `layer_warp != Flat`.
- **Cuándo hace falta homografía**: inclinación (rotación X/Y u orientación X/Y), escala Y distinta de X (`ky != 1`) o anclaje Z (`az != 0`). Escala Z sola no cambia nada visible sin anclaje Z. Una orientación Z sin inclinación se pliega en `r` (`XKey::folded`, también para madres).
- **Precisión del determinante**: el umbral de «de canto» es relativo al producto de las normas de las columnas (cota de Hadamard), no al elemento mayor (con la columna de traslación grande rechazaba planos válidos a 60°).
- **`compose` con inclinación**: si el hijo tiene propiedades 3D se conserva su anclaje (la inclinación gira alrededor de él) y se mueve la posición; sin propiedades 3D es el de siempre.
- **Vista 3D**: las esquinas del marco de la capa solo pasan por `apply3` cuando la capa necesita homografía (si no, el marco sigue en el plano sin mover, como antes).
- **Alabeo**: `warp_over` reparte las filas entre hilos (`std::thread::scope`, tope 8) cuando el rectángulo pasa de 150 000 píxeles; sin dependencias nuevas. Sin mensaje en la barra de estado cuando se compone aparte por inclinación (el pintado del visor no tiene acceso mutable); queda como deuda.
- **Rows**: `Prop::rows_for(camera, space, two_node)` y `Prop::row_label` viven en `tracks.rs`; `rows_for` ya conoce el caso de dos nodos (Fase 3) pero el montaje aún pasa `two_node = false`.
- **Medición** (perfil de pruebas, opt-level 1 con debug-assertions; no se midió release): 1920×1080 a escala 1: 45 ms por cuadro inclinado (20 ms el mismo cuadro sin inclinar; el alabeo solo ≈ 22 ms); 1280×720 a escala 0.5: 5,4 ms.

## Fuera de alcance
- Herencia de la inclinación 3D de un padre o colección a sus hijas (solo se heredan x, y, r, s, dz como hoy).
- Asas de edición exactas sobre capas inclinadas (siguen afines).
- Capas de luz, sombras, profundidad de campo, apertura/enfoque de cámara, zoom/campo de visión como propiedad (la distancia focal sigue fija en `CAM_DIST`).
- Varias cámaras activas y cortes entre ellas (se usa la primera visible, como hoy).
- Calidad extra del alabeo: supersampling o filtrado mip.
- Cambiar el panel N (`anim_panel`) para mostrar las filas nuevas: solo el montaje.
- Migrar datos existentes: no se migra nada.

## Deuda para los próximos ciclos
(se completa al cerrar cada fase; candidatas ya vistas)
- Herencia de inclinación de padres/colecciones (`compose` con matriz 3D completa).
- Caché del visor para la ruta compuesta (`(cuadro, revisión del proyecto, escala)`) si la medición de Fase 2 supera 33 ms.
- Dibujar el plano a `scale * clamp(k_centro, 1, 2)` antes de alabear, para que no se vea borroso lo ampliado por perspectiva.
- Mostrar las propiedades nuevas en el panel N, y asas del visor para Orientación/Rotación X/Y.
- Interpolación de rotaciones por cuaterniones (hoy lineal por ángulo, como las demás propiedades).

## Notas de implementación (Fase 3, hecha)
- **Signo de la cámara**: en un nodo, `RotY` y la Orientación Y de la cámara se aplican con el signo contrario al de una capa (la cámara gira hacia el lado positivo y lo que ve se corre a la izquierda, como pide el criterio); `RotX` positivo mira hacia abajo. `Rig` (`space3d.rs`) es la única fuente: la usan `homography_of`, `effective_at` (camino afín: `pos` y `roll`), la vista de cámara y el dibujo de la cámara en la vista 3D orbital.
- Dos nodos: ignora Orientación y Rotación X/Y (sus claves se conservan, «U» las muestra); `I` sobre la cámara cae a un nodo. El marco de «encuadre en el plano medio» de la vista orbital sigue siendo el de siempre (no se inclina con la cámara).
- La ficha de la capa (panel) y la fila `Transformar` del montaje tienen el combo; el panel no es solo lectura como decía el plan.
