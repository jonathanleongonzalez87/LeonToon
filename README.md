# LeonToon

Estudio de animación 2D de escritorio, hecho en Rust con egui. Mezcla ideas de los programas de animación tradicional,
de motion graphics y de stop motion (salas de trabajo, mesa de luz, papel cebolla, línea de tiempo de montaje, hoja de
exposición, Live View) con un motor propio de dibujo **vectorial** y de **píxeles**. Está en desarrollo activo; la versión
actual es la **0.11.1**.

![LeonToon: salas, editores y herramientas](docs/img/00-portada-v2.png)

Todas las imágenes salen del **proyecto de muestra** que trae el programa: una pelota que rebota (animación tradicional, a dos cuadros), un sol que va y viene (interpolación) y un paisaje con paralaje en bucle de cuatro segundos, con cielo, nubes, montañas, arbustos y carretera. Se abre desde la pantalla de inicio.

**Contenido:** [Dibujo](#dibujo) · [Interfaz](#interfaz-por-editores) · [Montaje y motion graphics](#montaje-y-motion-graphics) ·
[Video](#video) · [Stop Motion](#stop-motion) · [Storyboard y animatic](#storyboard-y-animatic) · [Exportar](#exportar) ·
[Descargar](#descargar) · [Compilar](#compilar) · [Estado y límites](#estado-y-límites)

## Dibujo

- **Sala Animación**: lápiz de boceto azul, tira de dibujos con miniaturas, mover, copiar y pegar fotogramas, y rango de reproducción a la vista. La pantalla de inicio trae un ejemplo de animación tradicional: un saco de harina que salta.
- **Lápiz vectorial** (L) con grosor por presión, perfiles de grosor (afilado o dibujado con puntos), extremos y uniones, y una biblioteca de 22 pinceles con vista previa, favoritos, buscador y paquetes `.ltvb` para importar y exportar.
- **Pluma Bézier** (P) con nodos y tiradores; los trazos libres se pueden convertir en curvas.
- **Edición no destructiva**: se eligen uno o varios trazos para cambiar grosor, color, opacidad, perfil o pincel sin volver a dibujarlos, y se puede restaurar el aspecto original.
- **Capas de mapa de bits** con un motor de pinceles de píxeles (dureza, espaciado, dinámica de forma y de transferencia, dispersión, textura, doble pincel, bordes húmedos, puntas de imagen) e importación y exportación de pinceles `.abr`, el formato habitual en el software de ilustración profesional. El panel del Pincel muestra arriba una **vista previa del trazo** (que se queda a la vista al desplazar), una **muestra de cada pincel en la lista** y un **buscador**; los `.abr` importados traen un tamaño razonable (tope de 40 px).
- **Tableta gráfica**: la presión se respeta hasta el último punto del trazo (sin el punto suelto al levantar el lápiz).
- **Pegar imágenes**: con una imagen en el portapapeles (una captura, por ejemplo), Ctrl+V la pega centrada en la capa de mapa de bits; si la capa actual es de otra clase, crea una capa de mapa de bits nueva.
- **Selección de píxeles** en capas de mapa de bits: se elige una zona arrastrando (o todo el lienzo con Ctrl+A) y se puede **mover, escalar y girar**, copiar al portapapeles (Ctrl+C) o borrar (Supr).
- **Capa de color sólido**: nace como un fondo opaco del color activo, debajo de todo; su color se cambia en el panel N (Ítem) y se puede mover, girar y escalar como cualquier capa.
- **Mesa de luz** con luz, temperatura, papel cebolla y **papeles de estudio** (Bond, Genga, TMK y otros) con grano orgánico cuya intensidad sigue la luz.

| | |
|---|---|
| ![Lápiz vectorial con su biblioteca de pinceles](docs/img/01-vectorial-biblioteca.png) | ![Edición de trazos](docs/img/03-edicion-de-trazos.png) |
| **Biblioteca de pinceles**: vista previa, favoritos y paquetes `.ltvb` | **Edición de trazos**: un solo panel para el Lápiz y para lo elegido |
| ![Pluma y nodos](docs/img/02-pluma-nodos.png) | ![Perfil de grosor](docs/img/07-perfil-de-grosor.png) |
| **Pluma y nodos**: curvas Bézier editables | **Perfil de grosor** dibujado con puntos |
| ![Pinceles de píxeles](docs/img/04-pinceles-de-pixeles.png) | ![Papeles de estudio](docs/img/05-papeles-de-estudio.png) |
| **Pinceles de píxeles** con presets y dinámicas | **Papeles de estudio** con grano que responde a la luz |

## Interfaz por editores

La pantalla se divide en **huecos** y cada hueco muestra el **editor** que elijas (visor, capas, propiedades, línea de tiempo,
X-Sheet, storyboard…), como en Blender. Cada sala trae su propia disposición, pero se puede cambiar. La barra de herramientas
tiene iconos con color y los ajustes de la herramienta elegida están en la barra lateral **N**, pestaña *Herramienta*.

![Barra de herramientas con iconos de color y panel de la herramienta](docs/img/08-barra-de-herramientas-v2.png)

Las líneas de tiempo (hoja de exposición, montaje y storyboard) tienen **zoom horizontal y vertical**, con un deslizador para cada uno en su cabecera y con la rueda: **Ctrl + rueda** acerca o aleja el tiempo, **Alt + rueda** cambia el alto de las filas, la rueda sola desplaza y **Mayús + rueda** desplaza de lado.

Al abrir el programa, la pantalla de inicio ofrece un archivo nuevo según el tipo de animación o fase del proceso de animación (storyboard, animatic,
animación tradicional, cutout, motion graphics o stop motion), cada uno con su conjunto de salas.

![Pantalla de inicio y lista de tipos de animación](docs/img/09-pantalla-de-inicio.png)

| Tipo de trabajo | Salas | Lo propio |
|---|---|---|
| Storyboard | Storyboard, Exportar | Vista previa arriba a la derecha y línea de tiempo del storyboard en las dos |
| Animatic | Animatic, Exportar | Vista previa en la sala Animatic |
| Animación tradicional | Layout, Dibujo, Limpieza, Animación, Timing, Color, Exportar | Dibujo sin línea de tiempo; Animación entra con pincel, papel cebolla y bucle |
| Cutout | Layout, Rigging, Animación, Interpolación, Exportar | Vista previa en todas; Animación usa la línea de montaje |
| Motion graphics | Layout, Interpolación, Composición 3D, Exportar | Línea de montaje y vista previa en todas; curvas a la vista en Interpolación |
| Stop Motion | Stop Motion, Timing, Exportar | Tira de fotos abajo en Timing y Exportar |

Los cuadros de diálogo llevan el encabezado y el botón principal en naranja, y las herramientas tienen un juego de iconos coherente. Mientras hay uno abierto, el resto del programa queda bloqueado y Tab recorre solo sus opciones.

El selector de cada hueco agrupa los editores por familia, con su icono:

![Selector de editores](docs/img/10-selector-de-editores-v2.png)

## Montaje y motion graphics

La **línea de tiempo de montaje** es un editor propio para motion graphics: una fila por capa con barra de duración,
interruptores (visible, solo, bloqueo, tímida), etiqueta de color y, al desplegar la capa, una pista por propiedad
(punto de anclaje, posición, escala, rotación y opacidad; en las capas 3D, con x·y·z y rotaciones X, Y y Z como en el software profesional de motion graphics) con sus propias claves.

![Línea de tiempo de montaje con las pistas de transformación](docs/img/11-linea-de-tiempo-de-montaje-v2.png)

**Fusión y vínculo.** Cada capa tiene modo de fusión (Multiplicar, Diferencia y otros ocho modos), mate y un *primario*:
una capa puede heredar la transformación de otra. En la imagen, las Montañas y las Nubes están en Multiplicar y los Arbustos tienen a las Montañas como primario.

![Modo de fusión y vínculo entre capas](docs/img/12-fusion-y-vinculo-v2.png)

**Colecciones.** Las capas se agrupan en colecciones anidables sin límite, arrastrando capas dentro de ellas, y la vista 3D
dibuja cada colección como un cubo de líneas punteadas.

![Colecciones anidadas y cubo 3D](docs/img/13-colecciones-y-cubo-3d-v2.png)

**Propiedades de capa y espacio 2D/3D.** La selección múltiple (Ctrl y Mayús) permite agrupar varias capas. Cada capa puede
ser 2D o 3D, con profundidad animable, y se coloca en fondo, medio o primer plano. En la lista de capas, cada fila tiene un botón de **cubo** (pasar a 3D) y un botón de **papel cebolla por capa**, que permite ver el papel cebolla de varias capas a la vez.

![Panel de propiedades: claves, capa, espacio 2D/3D, etiqueta y barra](docs/img/14-propiedades-y-espacio-2d-3d-v2.png)

**Capas 3D y cámara.** Las capas 3D tienen **perspectiva real**: alejarlas de la cámara las achica y acercarlas las agranda, en el visor, en la vista de cámara y en la exportación. Sus propiedades se muestran como en el software de composición usado por la industria: Punto de anclaje, Posición, Escala y Orientación con x·y·z en una sola fila, y Rotación X, Y y Z en filas separadas; las rotaciones X e Y **inclinan la capa en perspectiva**. La capa **Cámara** (Mayús+A) es de **un nodo** (Orientación y rotaciones) o de **dos nodos** (mira a un Punto de interés animable), a elegir en su fila del montaje o en el panel de la capa; su posición, su giro y su punto de interés se aplican a lo que ve. Las capas 2D siguen fijas a la cámara, como una interfaz pegada a ella.

![Cámara 3D, su tipo y sus propiedades en el montaje](docs/img/22-camara-3d-y-propiedades.png)

![La vista de cámara](docs/img/23-vista-de-camara.png)

**Visor al estilo Blender.** En la vista 3D, **clic central** (o clic izquierdo) orbita, **Mayús + clic central** desplaza y **Ctrl + clic central** acerca; **Num 1, 3, 7 y 0** cambian de vista y **Num 9** va al lado contrario. En el visor, **G** mueve, **S** escala y **R** gira la capa activa (en modo edición, lo seleccionado): el ratón controla el valor, **X, Y o Z** bloquean un eje, **Mayús + eje** bloquea los otros dos, se puede escribir el valor exacto (G, X, 200, Intro), clic o Intro confirma y Esc o clic derecho cancela. Para dejar libres esas teclas, **Relleno** pasó a **F**, **Rotar vista** a **Ctrl+R** y Zoom queda en la rueda. **F3** abre un buscador de comandos cuya lista cambia entre modo objeto y modo edición. La herramienta **Cámara** (C) orbita, desplaza (Mayús) y acerca (Ctrl o rueda) la cámara activa y escribe sus claves.

**Punto de anclaje y rotar vista.** La herramienta **Punto de anclaje** (Y) mueve el centro de giro y de escala de la capa sin moverla. **Rotar vista** (Ctrl+R) gira la mesa de luz como una hoja real, sin cambiar el dibujo (Mayús: de 15° en 15°; doble clic la endereza).

**Precomposición.** Un grupo de capas se convierte en su propia composición; se entra en ella para editarla y se sale con
*Salir*, y la ruta (Escena › Precomp 1) queda a la vista.

![Entrar y salir de una precomposición](docs/img/15-precomposicion-v2.png)

**Código de tiempo.** Todos los contadores y reglas de las líneas de tiempo muestran `HH:MM:SS:FF` por defecto; un clic en el contador alterna entre código de tiempo, fotogramas y segundos. La línea de tiempo de montaje trae el transporte completo (primero, anterior, reproducir, siguiente, último y bucle), y el zoom horizontal se centra en la cabeza de reproducción.

## Video

**Archivo → Importar video…** (o Mayús+A → *Video*) abre un MP4 o MOV y crea dos capas **enlazadas**: la del video y la de su sonido.
Se mueven, recortan y cortan juntas, con un solo Deshacer, y «Separar video y audio» las suelta. La capa de video admite posición,
escala, rotación y opacidad, y se exporta con el resto de la escena; no se dibuja dentro de ella.

- Necesita [ffmpeg](https://ffmpeg.org/) aparte (`winget install Gyan.FFmpeg`). Se busca en el PATH, junto al programa y en la instalación de winget; si está en otra carpeta, el programa pide señalarlo.
- Si los cuadros por segundo del video no son los del proyecto, pregunta: **conservar la duración** o usar el video **cuadro por cuadro** (el sonido se estira sin cambiar el tono).
- El proyecto guarda la referencia al archivo, no el video. Los cuadros se preparan en una caché local (máximo 5 minutos por video y 5 GB en total); «Localizar video…» reconecta un archivo movido y «Vaciar caché de video…» libera espacio.

## Stop Motion

Desde la pantalla de inicio se abre **«Ejemplo: Stop Motion con plastilina»**, una secuencia real de 91 fotos que viene dentro del programa (se copia a la carpeta de datos la primera vez). La sala de Stop Motion se parece a un programa de captura: el escenario con su *Live View* arriba, controles de reproducción,
y alrededor las hojas de exposición y la tira de fotos.

![Sala de Stop Motion](docs/img/17-sala-stop-motion-v2.png)

- **Cámara y captura**: elegir cámara, brillo, *animación directa*, foto anterior encima con opacidad, y herramientas del Live View (ajustar, 2×, 4×, cuadrícula de tercios, cruz de centro, enfoque asistido, ver foto anterior con L).
- **Capturar y avanzar** con Intro o F5, o capturar y revisar.

![Live View, controles y panel de cámara y captura](docs/img/18-live-view-y-camara-v2.png)

**X-Sheet**: la hoja de exposición muestra posición, cuadros, foto y exposición (cuántos cuadros dura cada foto).

![X-Sheet de Stop Motion](docs/img/19-x-sheet-de-stop-motion-v2.png)

**Tira de fotos** con secuencia y *Frame Browser*; duplicar, eliminar, vaciar, congelar, ocultar y poses o marcadores.

![Tira de fotos](docs/img/20-tira-de-fotos-v2.png)

## Storyboard y animatic

El **storyboard** muestra los planos como miniaturas con nombre y duración; se reordenan arrastrando el número, y se puede dibujar directamente sobre ellas.
El panel **Vista previa** de la sala Storyboard muestra el plano bajo el cabezal, con su número y, en las transiciones, el resultado y su nombre. En todas las líneas de tiempo el zoom horizontal baja hasta ver todo el contenido; el botón **Ajustar** lo deja todo a la vista, y las barras de desplazamiento tienen asas en los extremos para cambiar el zoom (el centro desplaza y el doble clic ajusta).

La línea de tiempo del storyboard da la duración de cada plano y su cámara, y *Crear animatic* arma con ellos la composición del animatic.
Cada plano lleva su escena y su número (editables, con «Renumerar de 10 en 10» para poder intercalar planos), y el storyboard se exporta a **PDF** con la miniatura de cada plano y sus textos, eligiendo planos por hoja (1 a 12), tamaño (A4, Carta, Oficio o A3), orientación y textos completos. Con Mayús (rango) o Ctrl (sueltos) se eligen varios planos para moverlos, duplicarlos, borrarlos o ajustarlos juntos. Al exportar video sin haber creado el animatic, los planos se montan solos.
La línea de tiempo del storyboard se **reproduce con la barra espaciadora** y con sus botones de transporte: la cabeza avanza, el visor del plano muestra el plano que va debajo y el audio suena sincronizado. El título del **PDF** es el nombre del proyecto por defecto y se edita en el panel «Datos del plano» y en el diálogo de exportar.
El **audio** (WAV, MP3, FLAC, OGG y AAC/M4A) se importa como una capa de audio («+ Audio» en la línea de tiempo del storyboard, «Importar audio…» en el panel del animatic o Mayús+A): su barra muestra la onda y se mueve y recorta como cualquier capa (en la línea de tiempo del storyboard cada audio tiene su propia fila: se arrastra para moverlo, se recortan sus bordes, «Dividir audio» lo corta en el cabezal y Mayús pega a los bordes de los planos), suena al reproducir con la imagen siguiendo al sonido, y se mezcla en el MP4 al exportar (hace falta ffmpeg). Una capa de audio tiene **sus propias propiedades**, no las de imagen: **Ganancia** en dB (la onda de la barra la refleja), **Paneo**, **ecualizador** de tres bandas (agudos, medios, graves), **Mute (M)** y **Solo (S)**, y **FX** de reverberación y eco. Todos los valores se pueden animar con claves (cronómetro y ◆, también en las filas de propiedades de la línea de tiempo). El ejemplo del animatic trae una mezcla breve con sonidos reales: música ambiental, ambiente de escena y los «boings» de A y B recortados al cuadro exacto del bote, con la música bajando mientras hablan.

Desde la pantalla de inicio se abre **«Ejemplo: Animatic con bocetos (A y B)»**: la historia de la pelota en seis planos dibujados como bocetos en mapa de bits (lápiz y marcador), con el Personaje A (roja) y el Personaje B (azul), sus textos, fundidos, cámara y el animatic ya creado.

![Storyboard](docs/img/21-storyboard-v2.png)

El **animatic** es una composición con un clip vivo por plano, en el orden y con la duración de la línea de tiempo del storyboard,
con sus transiciones (corte, fundido, fundido a negro, deslizar y empujar) y su cámara. La sala Animatic trae el visor estándar y la línea de tiempo de montaje; la línea de tiempo del storyboard (transporte, cabeza de reproducción en la regla, bordes de cada plano arrastrables y selector de transición) se puede elegir en su selector de editor; el animatic se rehace solo al cambiar duraciones, transiciones, cámara u orden, y si cambias un plano, el animatic lo refleja.

Al crear el animatic se añaden dos tipos de capa de texto sobre los clips. La capa **Time Code** imprime el tiempo exacto en el visor y en el MP4, con las fuentes y los colores de la marca (Space Grotesk, crema sobre ink translúcido y naranja); en el panel N (Ítem) se elige el formato (`HH:MM:SS:FF`, `MM:SS:FF`, `SS:FF`, cuadros o segundos), si el tiempo es el de todo el animatic o el de dentro de cada plano, si las horas y los cuadros empiezan en 0 o en 1, el inicio (por ejemplo `01:00:00:00`), la duración total y el número de plano opcionales, la fuente, el tamaño, el anclaje, el margen y los colores. Los **subtítulos** salen del «Diálogo» de cada plano: una capa de Texto por plano, de toda su duración; si editas uno a mano, el animatic lo conserva y solo lo sigue en el tiempo.

![El animatic como composición de planos](docs/img/16-animatic-como-composicion-v2.png)

## Exportar

PNG, GIF y MP4 (para MP4 hace falta [ffmpeg](https://ffmpeg.org/) aparte). Los proyectos se guardan como `.ltoon`; uno que tenga capas de video no se abre con versiones anteriores a la 0.8.0.

**Con el look de la mesa.** Si la hoja tiene un papel de estudio, la exportación puede llevar su grano y la luz de la mesa, y «Cambiar el papel con cada dibujo nuevo» renueva la fibra cada vez que cambia un dibujo (también se ve al reproducir). La escala y la intensidad del grano se ajustan en la mesa de luz. Con el grano, los archivos pesan bastante más, sobre todo el GIF.

## Guardado y recuperación

El programa pregunta antes de descartar cambios, guarda una copia de recuperación por cada ventana (conserva las anteriores) y, si un proyecto está dañado, ofrece abrir su versión anterior.

## Descargar

Las versiones para Windows están en [Releases](https://github.com/jonathanleongonzalez87/LeonToon/releases): descarga el `.zip`,
descomprímelo y abre `LeonToon.exe`. Como el programa aún no está firmado, Windows puede mostrar un aviso de SmartScreen:
pulsa «Más información» y luego «Ejecutar de todos modos».

Al abrirlo, **F1** muestra la guía rápida. Atajos principales: **V** Selección, **L** Lápiz vectorial, **P** Pluma,
**B** Pincel, **F** Relleno, **T** barra de herramientas, **N** barra lateral, **Mayús+A** agregar capa, **F3** buscador de comandos (escribes y eliges; la lista cambia entre modo objeto y modo edición).

## Compilar

Hace falta [Rust](https://www.rust-lang.org/tools/install) estable.

```powershell
cargo run --release --manifest-path app/Cargo.toml
```

Para las pruebas: `cargo test --manifest-path app/Cargo.toml`. El icono del `.exe` lo incrusta `app/build.rs` con
`windres`; si no está disponible, el programa se compila igual, sin icono de archivo.

## Estado y límites

LeonToon está en construcción. Entre lo que todavía falta o no se ha probado a fondo:

- La inclinación del lápiz de la **tableta gráfica** no está disponible.
- Los `.abr` exportados no se han abierto todavía en otro programa de ilustración.
- La captura con **cámara real** en Stop Motion depende del dispositivo; las imágenes de este README usan una secuencia de fotos de referencia (`referencia/Sec_Ref_Stop_Motion`) en lugar de la cámara.
- El video se probó con clips cortos MP4 y MOV; los videos HDR no se han probado.
- Pendientes: herramienta Texto en el visor (las capas de Texto se editan en el panel N), [rigging con huesos y las siguientes fases de las salas](docs/planes/salas-por-tipo-de-trabajo.md), luz y profundidad de campo en 3D. Las capas hijas y las colecciones aún no heredan la inclinación 3D, y el papel cebolla no se ve en capas inclinadas.

## Documentación y desarrollo

Notas de diseño en [`docs/`](docs): [arquitectura de editores](docs/arquitectura-editores.md),
[editor de tiempo de montaje](docs/editor-de-tiempo-montaje.md) y [Stop Motion de estudio](docs/stop-motion-estudio.md).

El trabajo se organiza con [Issues](https://github.com/jonathanleongonzalez87/LeonToon/issues) (con etiquetas de área, tipo y
prioridad, y hitos por versión) y se entrega con Pull Requests. Para publicar una versión, ver [RELEASING.md](RELEASING.md).
Las plantillas de Issue y de PR están en `.github/`.
