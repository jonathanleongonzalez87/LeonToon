# LeonToon — hoja de valores y reglas

Fuentes:
- **Original (Deep mode)**: `HarmonyPremium.exe`, función `0x1404e1200` (lee las preferencias del papel cebolla y las limita con `minsd` a [0, 1.0] — constante f64 en `0x140b3a550` = 1.0), y sus valores por defecto en `resources/prefs.xml` del programa instalado.
- **Versión web de la persona** (`leontoon/` y `leontoon.html`, su propio proyecto): interfaz, colores, salas, atajos y reglas de la barra de tiempo / Xsheet / StoryBoard. Se reescribió todo en Rust; no se copió código.

## Papel cebolla
| Valor | Dato | Fuente |
|---|---|---|
| Opacidad del dibujo más cercano | 0.8 | `DRAWING_ONIONSKIN_MAX_OPACITY` en prefs.xml, leído en `0x1404e1200` |
| Opacidad del dibujo más lejano | 0.2 | `DRAWING_ONIONSKIN_MIN_OPACITY` en prefs.xml, leído en `0x1404e1200` |
| Límite de opacidad | 0 … 1 | `0x1404e1200` (`minsd` con 1.0 en `0x140b3a550`) |
| Modo | por fotogramas | `DRAWING_ONIONSKIN_DRAWING_MODE = byFrames` (prefs.xml) |
| Peso por distancia (por defecto) | `w(d) = 1 − (d−1)/10` → 1.0, 0.9, 0.8 … 0.1 | `0x1404dbbc0`: rellena 10 pesos empezando en 1.0 (`0x140b3a550`) y restando 1.0/10 en cada uno |
| Opacidad del dibujo a distancia d | `0.2 + (0.8 − 0.2)·w(d)` → 0.80, 0.74, 0.68 … 0.26 | combinación de `0x1404dbbc0` (pesos) y `0x1404e1200` (mín./máx.); la mezcla exacta en el render no se vio: **derivado** |
| Máximo de dibujos por lado | 10 | `0x1404dbbc0` (10 pesos por lado, máscara `0x3ff` = 10 bits) |
| Dibujos por defecto | 1 antes, 1 después | `0x1404dbbc0` pone 1 en los campos +0x2c/+0x30; PREV/NEXT_DRAWINGS no están en prefs.xml (código: 0) — **derivado** |
| Degradado exponencial (opción) | `0.8 · 0.55^(d−1)` | versión web (`onionWeight`, 'exp') con el máximo del original |
| Colores antes / después | rojo (255,0,0) / verde (55,120,55) | `DRAWING_ONION_SKIN_COLOR_BEFORE/AFTER` en prefs.xml || Intensidad (multiplicador) | 100 % | decidido aquí (estimado) |

## Claves de animación (sala Animación)
- Cada clave guarda x, y, rotación (°), escala, opacidad e interpolación hacia la siguiente: Lineal, Suave o Escalón (versión web, `engine/anim.js`).
- Suave = cúbica `t<0.5 ? 4t³ : 1 − (−2t+2)³/2` (versión web).
- Giro y escala alrededor del centro de la cámara (versión web, `localToScene`).
- Herramienta Animar: arrastrar = mover; Mayús + arrastrar = girar; Ctrl + arrastrar = escalar (estimado: la web solo movía).

## Escena y reproducción
| Valor | Dato | Fuente |
|---|---|---|
| Bucle al reproducir | desactivado por defecto | PLAY_ENABLE_LOOP = false (prefs.xml); 0x1404180b0 guarda el estado en esa preferencia |
| Al llegar al final con bucle | vuelve al inicio sin pausa | 0x14041a1f0: espera PLAY_DELAY_END_OF_LOOP ms (por defecto 0, código) y salta al primer fotograma |
| Al llegar al final sin bucle | se queda en el último fotograma y para | 0x14041a1f0 |
| FPS por defecto | 24 | capturas del original (reference/picture-1.png: «FPS 24») y versión web |
| Tamaño por defecto | 1280 × 720 | versión web (`newProjectDialog`) |
| Bucle | activado | versión web (`loop: true`) |
| Rango de reproducción | doble clic abajo en la barra de tiempo = 1 segundo (fps fotogramas) | versión web (`onDbl`) |

## Barra de tiempo (versión web, `ui/timebar.js`)
Alto 58 px; regla 16 px; banda de cebolla en y=20 (18 px); claves en y=42. Ancho por fotograma = ancho / (n+1), entre 3 y 48 px (zoom 2–80). Paso de la regla: el primero de 1,2,5,10,20,25,50,100… que deje ≥ 38 px.

## Xsheet (versión web, `ui/xsheet.js`)
Filas (por defecto) o columnas. Celda: número del dibujo donde empieza, raya «│» mientras se mantiene, borde dorado en claves de animación, línea más clara cada segundo. Operaciones: ×2, Rev (invertir), Swing (ida y vuelta), Vaciar.

## Interfaz (versión web, `styles/main.css`)
Fondo #1d1d1d / #252525 / #303030 / #3a3a3a, texto #d6d6d6, apagado #8c8c8c, acento #EA7221 (#ff8c42), visor #161616. Barra superior 34 px, herramientas 38–40 px, panel lateral 250 px, Xsheet 230 px.

## Salas (versión web, `rooms/*.js`)
StoryBoard · Basics · Limpieza · Dibujo · Animación · Timing · Xsheet · Paleta · Esquema · Explorador · Render, cada una con su visor/herramientas/barra de tiempo/Xsheet/paneles laterales.

## Pendiente (no hecho)
Herramienta Texto en el visor (las capas de Texto sí existen y se editan en el panel N), Cortador, Esqueleto/huesos, limpieza automática. La presión de tableta está programada, pero no probada con hardware real.

## Ronda 2 (selección, paletas, sustitución, vídeo)
- Paletas de escena «Boceto», «Limpieza» y «Color» como en reference/picture-1.png; rojo #b33939, verde #3f833f, azul #3f3f95 medidos en esa captura. «Cambiar en la escena» recolorea todos los trazos que usaban ese color (como las paletas del original).
- Sustitución de dibujo (reference/picture-2.png): número y deslizador eligen qué dibujo de la capa se ve en la celda actual; los fotogramas que muestran el mismo dibujo comparten número en el Xsheet.
- Selección (V): clic o recuadro; arrastrar mueve, esquinas escalan (Mayús = libre), asa superior gira; voltear, girar 90°, aplicar color, borrar, copiar/pegar. Tamaño de asas 9 px (estimado).
- Vídeo MP4 con ffmpeg (H.264, yuv420p; estimado); ffmpeg se busca en el PATH, junto al programa o en Descargas.

## Zoom (ronda 3, leído del original)
| Valor | Dato | Fuente |
|---|---|---|
| Niveles de zoom del visor | 1, 1.25, 1.6, 2, 2.5, 3.3, 4, 5, 6.3, 8, 10, 12.5, 16, 20, 25, 32, 40, 50, 63, 80, 100, 125, 160, 200, 250, 320, 400, 500, 630, 800, 1000 … 80000 % | tabla de textos en `0x140c1b840`–`0x140c1b9a0` (selector de zoom). Acercar/alejar, la rueda y la herramienta Zoom saltan de un nivel al siguiente; «Ajustar» y el arrastre siguen libres. |
| Rueda del ratón | un nivel por muesca, alrededor del cursor | `0x14047b850`: umbral = 2 × `WHEEL_ZOOM_THRESHOLD` (por defecto 50 en el código) = 100 unidades; una muesca de Qt = 120 → 1 paso, mínimo ±1 |
| Atajos de zoom (+ / −) | centrados en la vista | `SHORTCUT_ZOOM_ON_MOUSE = false` (prefs.xml) |
| Xsheet: alto de fila | 17 px a zoom 10 | `0x140106d90`: `UT_DPI::scale(17)`, zoom inicial 10.0 (`0x4024000000000000`) |
| Xsheet: zoom mínimo / máximo | 5 / 16 | `XSHEET_MIN_ZOOM` / `XSHEET_MAX_ZOOM` en prefs.xml, leídos en `0x140106d90` (código: 1 / 20) |
| Xsheet: tamaño de letra | `17·zoom/10 − 5` px (12 px a zoom 10) | `0x140106d90` (multiplica por zoom, divide por 10.0 en `0x140b52248`, resta `UT_DPI::scale(5)`) |

## Atajos de herramientas
El original usa Alt + tecla (`DRAWING_*_TOOL_KEY` en `resources/shortcuts.xml`, leídos en `0x1403b45e0`; p. ej. Zoom = Alt+Z). LeonToon conserva las teclas sueltas de la versión web de la persona (B, P, E, V…), porque así lo pidió.

## Tipos de curva del original
`0x14088a790` registra los tipos de columna DRAWING, SOUND, TIMING, 3DPATH, BEZIER, EASE, EXPR, QUATERNIONPATH, ANNOTATION, VELOBASED. LeonToon ofrece Lineal / Suave (cúbica) / Escalón; las curvas Bézier editables siguen pendientes. La fórmula de EASE del original no se encontró en este ejecutable (estará en una biblioteca aparte): la curva Suave sigue siendo **estimada** (la de la versión web).

## Interfaz y arquitectura (prototipo v0.3 de la persona, «LeonToon — Prototipo de interfaz v0.3.html»)
- **Arranque**: bienvenida con la ilustración del puma, «El León Solitario», porcentaje y mensajes (Iniciando, Preparando la mesa de luz, Cargando pinceles, Afilando lápices, Ordenando la hoja de exposición, Listo). Dura 3,4 s con curva `1 − (1 − p)²` y 0,35 s de pausa; «Omitir», Esc o Intro la saltan. Después, la pantalla de inicio.
- **Pantalla de inicio**: «Nuevo archivo según el tipo de animación» (5 tipos), Recientes (los últimos 8 archivos abiertos o guardados; más el ejemplo de la pelota) y Ayuda.
- **Conjuntos de salas** (ANIMT): Animación tradicional = Layout, Dibujo, Limpieza, Animación, Timing, Color, Exportar · Cutout o rigging 2D = Layout, Rigging, Animación, Interpolación, Exportar · Motion graphics = Layout, Interpolación, Composición 3D, Exportar · Storyboard = Storyboard, Exportar · Animatic = Storyboard, Animatic, Exportar.
- **Tipos de sala** (ROOMT): Layout (línea de tiempo abajo, 210 px), Dibujo (170, Pincel), Limpieza (170, Lápiz vectorial), Animación y Timing (hoja de exposición al lado, 330 px), Interpolación (290), Rigging (220), Composición 3D (190), Color (160, Relleno), Storyboard (el centro es el storyboard), Animatic (230), Exportar (150). Cada una con su panel de propiedades: Paleta, Interpolación, Rigging, Composición, Paletas, Plano, Animatic, Exportar.
- **Pestañas**: se guardan en el archivo `.ltoon` (tipo y nombre propio). Clic elige, doble clic renombra, x o clic central cierra, arrastrar reordena; «+» añade una sala por grupos (Producción, Dibujo, Animación, Composición y salida) o reemplaza el conjunto.
- **Paneles**: barra de herramientas (44 px), cabecera de herramienta (34 px), mesa de luz con píldoras (zoom, 2D/3D, Mesa de luz, Guías, Papel cebolla), barra lateral N (236 px; Ítem, Herramienta, Vista), área de línea de tiempo con «Línea de tiempo / Hoja de exposición», columna derecha de 268 px con Capas y Propiedades. La cabecera de Propiedades cambia el editor: Propiedades de la sala, Biblioteca de paletas, Editor de curvas, Explorador, Esquema, Sustitución de dibujo, Vista previa.
- **Herramientas** por modo (Tab): objeto = Seleccionar V, Rotación W, Punto de anclaje Y, Cámara C, Mano H, Rotar vista Ctrl+R, Zoom (rueda); edición = Seleccionar V, Pincel B, Lápiz vectorial L, Pluma P, Texto Ctrl+T*, Formas Q, Borrador E, Relleno F, Cuentagotas I, Mano, Rotar vista, Zoom. (* pendiente: está en la barra pero no hace nada todavía.) T oculta herramientas, N la barra lateral, O el papel cebolla.
- **Papel cebolla de la interfaz**: 2 atrás y 2 adelante, hasta 12, opacidad del más cercano 40 % (10–80 %), ámbar `#fd6724` antes y azul `#5f8fb4` después. La caída por distancia sigue al original (0x1404dbbc0 y 0x1404e1200): `opacidad(d) = O · (0,25 + 0,75 · (1 − (d − 1)/10))`.
- **Colores**: ui-0 `#141312`, ui-1 `#1a1918`, ui-2 `#211f1e`, ui-3 `#2a2826`, ui-4 `#34312e`, línea `#2e2b29`/`#3a3633`, tinta `#f2e8da`/`#b5a898`/`#857a6e`, acento `#fd6724`/`#ff8a52`.
- **Pendiente**: huesos y deformadores, herramienta Texto, punto de anclaje, cámara, rotar vista, preferencias (idioma de términos, escala de interfaz).

## Mesa de luz

«Medido» = tomado del prototipo v0.3 (`referencia/`) y comprobado igual en el código. «Estimado» = propio de LeonToon, no tomado del prototipo. Vale para esta sección y las dos siguientes.

| Dato | Valor | Fuente |
|---|---|---|
| Luz (0–100 %) | 55 % | medido: prototipo v0.3, estado `light` |
| Temperatura (0 cálida – 100 fría) | 30 | medido: prototipo v0.3, estado `temp` |
| Nombre de la temperatura | < 35 Cálida, < 65 Neutra, el resto Fría | medido: prototipo v0.3, `tempR` |
| Color de la luz (0, 50 y 100) | `#ffcf8f` → `#fff4e2` → `#dfeaff`, mezcla lineal | medido: prototipo v0.3, `lightColor` |
| Resplandor sobre el fondo | opacidad = luz × 0,55; radio = 0,85 × lado mayor de la hoja (pleno hasta el 10 %) | medido: prototipo v0.3, dibujo del visor |
| Reflejo sobre el papel | opacidad = luz × 0,45; radio de 10 px a 0,7 × ancho de la hoja | medido: prototipo v0.3, dibujo del papel |
| Gris del fondo (0 negro – 100 blanco) | 10, de 5 en 5 | medido: prototipo v0.3, estado `gray` |
| Papeles de color | Blanco `#fbfaf7`, Crema `#f6efe2`, Arena `#ece2d2`, Gris `#d9d6d2` | medido: prototipo v0.3, `PAPERS` |
| Cuadrícula de transparencia: tamaño | 20 px (6–60) | medido: prototipo v0.3, `chkSizeR` |
| Cuadrícula de transparencia: contraste | 12 % (4–60); cuadro oscuro = blanco mezclado con negro en esa proporción | medido: prototipo v0.3, `chkConR`, `paperFill` |
| Opacidad de la vista | 100 % (10–100, de 5 en 5) | medido: prototipo v0.3, `viewOpR` |
| Barra de registro (pegbar) | activada | medido: prototipo v0.3, `pegChk` |
| Papeles de estudio | 9 papeles, cada uno con color, grano, fuerza y translucidez (tabla `PAPERS`) | estimado: LeonToon, `app/src/paper.rs` (Issue #52) |
| Textura de grano | 512 px de lado; 1 px de textura = 0,75 px de escena | estimado: LeonToon, `app/src/paper.rs` |
| Escala del grano | 40–400 %, por defecto 100 % | estimado: LeonToon, `app/src/paper.rs` |
| Opacidad del grano según la luz | `0,34 · fuerza · (mín + (1 − mín) · luz)`, con `mín = 0,05 + 0,3 · (1 − translucidez)` | estimado: LeonToon, `app/src/paper.rs` |

## Agregar capa (Mayús+A)

El prototipo ofrece 7 tipos (`ADDL`). El menú actual ofrece además Stop Motion, Colección, Audio y Time Code; la Precomposición no se agrega desde el menú. La capa nueva se inserta sobre la actual, salvo el color sólido, que va al fondo de la pila, y el Time Code, que va arriba.

| Dato | Valor | Fuente |
|---|---|---|
| Atajo | Mayús+A, en la posición del cursor | medido: prototipo v0.3, mapa de teclas |
| Tipos del prototipo | Vectorial, Mapa de bits, Color sólido, Nulo, Texto, Luz, Cámara | medido: prototipo v0.3, `ADDL` |
| Tipos añadidos por LeonToon | Stop Motion, Colección, Audio, Time Code | estimado: LeonToon, `app/src/app/dialogs.rs` |
| Color de etiqueta | Vectorial `#fd6724`, Mapa de bits `#8fb3cf`, Sólido `#c58f5e`, Nulo y Cámara `#b7a2e6`, Texto `#e9a07a`, Luz `#f2d27a` | medido: prototipo v0.3, `addLayer` |
| Color sólido nuevo | color activo, opaco (100 %), al fondo de la pila (el prototipo usa crema al 40 %) | estimado: LeonToon, `app/src/app/edit.rs` (Issue #174) |
| Cámara nueva | 3D, profundidad −2400 | medido: prototipo v0.3, `addLayer` |
| Luz nueva | 3D, profundidad −600, Y −300 | medido: prototipo v0.3, `addLayer` |
| Tipos sin efecto todavía | Luz y Nulo se marcan «pendiente» | estimado: LeonToon, `app/src/model.rs` |

## Capas 3D y cámara

Medido en After Effects (captura de la persona) y decidido en `docs/planes/propiedades-3d-camara.md`.

- **Capas 2D**: Posición x·y en una fila, Rotación de un solo valor; siguen fijas a la cámara, como una interfaz pegada a ella.
- **Capas 3D y Cámara**: el montaje muestra Punto de anclaje, Posición, Escala y Orientación con x·y·z en una fila, Rotación X, Y y Z en filas separadas y Opacidad. La Z de Posición es la Profundidad de siempre y la Rotación Z, la Rotación de siempre; el resto de propiedades es opcional en el archivo, así que los proyectos viejos abren igual. La Escala Y y Z se guardan como proporción de la X.
- **Perspectiva**: una capa 3D se escala por `2400 / (z − z cámara)` (Issue #209); Rotación X/Y, Orientación y Escala por eje la inclinan en perspectiva en el visor, la vista de cámara y la exportación (se dibuja plana y se alabea con una homografía).
- **Cámara**: tipo «Un nodo» (Orientación y Rotación X/Y/Z) o «Dos nodos» (mira al Punto de interés, con la Rotación Z como alabeo); su posición X/Y/Z, su giro y su punto de interés se aplican a lo que ve. Con la cámara de un nodo, Rotación Y positiva corre la imagen a la izquierda.
- **Herramienta Cámara (C)**: con ella, arrastrar en el visor o en cualquier vista 3D orbita la cámara activa (la primera capa Cámara visible); Mayús la desplaza (su X e Y, la escena sigue al puntero), Ctrl o la rueda la acercan (su Z; hacia abajo acerca). La de dos nodos gira su posición alrededor del Punto de interés (cabeceo ±85°) y al desplazarla mueve también el interés; la de un nodo gira su Rotación X/Y. Escribe claves en el cuadro actual (un paso de deshacer por gesto); sin cámara avisa. En las vistas 3D que no son la de Cámara, desplazar y acercar usan los píxeles de la pantalla y no siguen la dirección de la vista.
- **Color sólido**: un rectángulo del tamaño del lienzo que sigue la posición, el giro y la escala de la capa.
- **Pendiente**: las capas hijas y las colecciones no heredan la inclinación; papel cebolla y trazo en vivo no se ven en capas inclinadas.

## Visor al estilo Blender

Decidido por la persona: en el espacio 3D se prioriza la experiencia de Blender.

- **Orbitar con el ratón**: la escena sigue al puntero (arrastrar a la derecha lleva a la derecha lo que está delante). Mayús + clic central desplaza y Ctrl + clic central acerca. Num 9 va al lado contrario; Num 4 y 6 giran en el mismo sentido que el ratón.
- **G, S y R modales** (modo objeto sobre la capa activa; modo edición sobre trazos o píxeles elegidos): X, Y o Z bloquean un eje y Mayús + eje bloquea los otros dos (Z solo en capas 3D; al girar, Mayús no se usa); valores numéricos escritos; clic o Intro confirma, Esc o clic derecho cancela; un solo paso de deshacer. Relleno pasó a F y Rotar vista a Ctrl+R; Zoom queda sin tecla.
- **F3**: buscador de comandos filtrado por modo objeto o edición, con el último comando primero.
- **Herramienta Cámara (C)**: arrastrar orbita la cámara activa (dos nodos: su posición gira alrededor del Punto de interés; un nodo: gira su orientación), Mayús desplaza y Ctrl o la rueda acercan; escribe claves en el cuadro actual.

## Vista 3D

| Dato | Valor | Fuente |
|---|---|---|
| Abrir y cerrar | Ctrl+3 | medido: prototipo v0.3, mapa de teclas |
| Profundidad de los planos | BG 900, MG 0, FG −380 | medido: prototipo v0.3, `PLANEZ` |
| Distancia de la cámara | 2400 | medido: prototipo v0.3, `camState` |
| Proyección en perspectiva | `s = d / máx(40, d + z)`; en la vista Cámara se multiplica por 2400 / d | medido: prototipo v0.3, `proj` |
| Distancia en las vistas libres | 5600 | medido: prototipo v0.3, `proj` |
| Escala en ortográfica | 0,85 | medido: prototipo v0.3, `proj` |
| Encuadre | `mín((An − N − 80) / ancho, (Al − 110) / alto)`, mínimo 0,02; × 0,42 fuera de la vista Cámara | medido: prototipo v0.3, `v3` |
| Vista inicial (giro, inclinación) | −32°, 16° | medido: prototipo v0.3, estado `yaw`, `pitch` |
| Vistas fijas (giro, inclinación) | Frontal 0/0, Posterior 180/0, Lateral derecha −90/0, Lateral izquierda 90/0, Superior 0/85, Inferior 0/−85 | medido: prototipo v0.3, `numpad` |
| Teclas de vista | 1 Frontal, 3 Lateral derecha, 7 Superior, 0 Cámara, 5 ortográfica | medido: prototipo v0.3, `numpad` |
| Vistas opuestas | Alt + 1, 3 o 7 (el prototipo usa Ctrl) | estimado: LeonToon, `app/src/app/view3d.rs` |
| Girar con el teclado | 4 / 6 giran ±15°; 8 / 2 inclinan ∓15° | medido: prototipo v0.3, `numpad` |
| Orbitar arrastrando | 0,35° por píxel (clic izquierdo o central) | medido: prototipo v0.3, puntero |
| Límite de inclinación | ±85° | medido: prototipo v0.3, puntero, `numpad` |
| Desplazar | arrastrar con el botón derecho, o con la Mano o Espacio | estimado: LeonToon, `app/src/app/view3d.rs` |
| Zoom con teclas | + / − multiplican o dividen por 1,15 (0,1–4); . restablece zoom y desplazamiento | medido: prototipo v0.3, `numpad` |
| Zoom con la rueda | × 1,0015 por unidad de desplazamiento (el prototipo usa × 1,1 por paso) | estimado: LeonToon, `app/src/app/view3d.rs` |
| Rejilla del suelo | X de −1800 a 1800, Z de −2600 a 1600, cada 200; altura de la hoja + 60 | medido: prototipo v0.3, dibujo 3D |
| Gizmo: largo de los ejes | X 150, profundidad 360 (150 × 2,4), altura 150 | medido: prototipo v0.3, `giz` |
| Gizmo: zona para agarrar | a menos de 14 px del eje y pasado el primer 25 % | medido: prototipo v0.3, `gizHit` |
| Control «Cámara X» | −400 a 400 | medido: prototipo v0.3, `camX` |

### Diferencias con el prototipo

Anotadas al comparar; no se decide aquí cuál es la correcta.

- Vistas opuestas: el prototipo usa Ctrl + 1, 3 o 7; LeonToon usa Alt.
- Rueda en la vista 3D: el prototipo multiplica por 1,1 en cada paso; LeonToon, por 1,0015 en cada unidad de desplazamiento.
- Fondo de la mesa en 2D: el prototipo usa un gris neutro; LeonToon resta 1 al verde y 2 al azul.
- Barra de registro: el prototipo la dibuja bajo la hoja; LeonToon, dentro del borde inferior.
- Teclas de vista: el prototipo usa solo el teclado numérico; LeonToon responde también a los números de la fila superior.
- Color sólido nuevo: el prototipo lo crea crema al 40 %; LeonToon, opaco con el color activo y al fondo.
- Agregar capa: 7 tipos en el prototipo, 11 en el menú de LeonToon.