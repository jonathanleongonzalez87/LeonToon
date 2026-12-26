# Salas Storyboard y Animatic: diseño inspirado en el software profesional de storyboard

Documento de diseño. Nace de comparar la sala Storyboard de LeonToon con un programa profesional de storyboard y de la petición de resolver los Issues **en orden de experiencia de usuario**. Aún no cambia el programa.

## 1. Punto de partida

| En un programa profesional de storyboard | En LeonToon hoy |
|---|---|
| Cada plano tiene **capas** (personaje, atrezo, fondo…) con transformaciones | `Panel.drawing`: un dibujo plano, sin capas |
| Se dibuja con todas las herramientas del programa | Un editor propio con pincel y borrador básicos (`sb_detail_view`), aparte del Visor, los pinceles vectoriales y las paletas |
| **Línea de tiempo** con tira de planos, pista de cámara, pistas de capa y audio | Sin línea de tiempo: cuadrícula, y una tira de miniaturas solo en el detalle |
| Cámara con claves por plano | No existe (Issue #11) |
| Datos del plano (escena, plano, acción, diálogo, notas) | Cinco campos de texto, sin numeración por escena y plano |
| Exportar a PDF | Botón deshabilitado (#14) |
| Animatic: reproducir con sonido y transiciones | «Animatic > línea de tiempo» crea una composición con una capa-clip por plano y fundidos (M7); sin sonido |

## 2. Idea central: el plano es una composición

Cada plano pasa a ser una **composición** (el mismo modelo de las precomposiciones: capas, pistas de claves, duración). Consecuencias:

- El plano se edita con los editores que ya existen: **Visor**, **Capas**, **Propiedades de la herramienta**, **Paletas** y la **línea de tiempo de montaje** (para animar capas y cámara dentro del plano). No hay que mantener un segundo editor de dibujo.
- Los pinceles vectoriales, la Pluma, los pinceles de píxeles, la mesa de luz y los papeles funcionan en el storyboard sin trabajo extra.
- El **animatic** es una composición que coloca los planos uno tras otro (cada uno una capa de precomposición con su barra). `animatic.rs` ya hace algo muy parecido con dibujos planos.
- La **cámara** de un plano es una capa de cámara de esa composición, con claves de posición y escala (conecta con el Issue #11).

### Cambio de formato

`Panel` gana una referencia a su composición (`comp`) y conserva sus campos de texto. Al abrir un archivo antiguo, el `drawing` plano de cada plano se convierte en una composición con una capa «Dibujo». Se mantiene la lectura de archivos anteriores, como en M1 y M6, y hay pruebas de apertura de versiones viejas.

## 3. Qué se reutiliza, qué se crea, qué se termina

| | Piezas |
|---|---|
| **Reutilizar** | Visor y sus herramientas, Capas, Propiedades de la herramienta, Paletas, línea de tiempo de montaje, modelo `Composition`, `animatic.rs`, cuadrícula de planos (`sb_grid`), `paint_thumb` |
| **Crear** | Migración de `Panel.drawing` a composición · editor **«Línea de tiempo del storyboard»** (tira de planos con miniaturas y duración arrastrable, pista de cámara, pista de audio) · editor **«Datos del plano»** con numeración escena/plano · operaciones de plano (dividir, copiar y pegar, desplazar los siguientes, ir al plano anterior y siguiente) · caché de miniaturas |
| **Terminar** | Exportar a PDF (#14) · transiciones entre planos (#17) · cámara y punto de anclaje (#11) · sonido (#15 y M8a, ver `decodificadores-video-audio.md`) |

## 4. Las dos salas

Ambas comparten el Visor, las Capas y la línea de tiempo del storyboard. Cambia el énfasis y el modo del editor de la tira.

| | **Storyboard** | **Animatic** |
|---|---|---|
| Objetivo | Dibujar y anotar | Dar tiempo y sonido |
| Hueco principal | Visor del plano (o cuadrícula, a elegir) | Visor con la reproducción |
| Hueco de tiempo | Tira de planos con duraciones y pista de cámara | Tira de planos con **bordes arrastrables**, transiciones, pista de audio y cabeza de reproducción |
| Panel derecho | Datos del plano, herramientas, paleta | Duración y transición del plano, audio |
| Exportar | **PDF** (cuadrícula con textos) | **MP4 con sonido** |

Salas del conjunto de archivo «Storyboard»: Storyboard y Exportar. Del conjunto «Animatic»: Storyboard, Animatic y Exportar (igual que hoy).

## 5. Fases, cada una con su Issue

El orden sigue la **experiencia de usuario**: primero lo que más se nota al dibujar, después el tiempo, después el sonido.

| Fase | Qué se hace | Depende de |
|---|---|---|
| **S1. Plano como composición** (#132) | Modelo y migración del formato; el plano se abre en el Visor con las herramientas, las capas y las paletas reales; la cuadrícula se mantiene y entrar en un plano es un doble clic | Composiciones (M6, hecha) |
| **S2. Línea de tiempo del storyboard** (#133) | Editor nuevo con tira de planos (miniaturas y duración arrastrable) y pista de cámara con claves; operaciones de plano; **editor «Miniaturas» en vertical**, como el del software profesional de storyboard (columna de planos junto al visor, con el mismo dibujo sobre miniaturas), para armar una disposición Visor grande + miniaturas verticales + línea de tiempo | S1 |
| **S3. Datos del plano y PDF** (#134) | Numeración escena/plano editable, panel «Datos del plano», exportar el storyboard a PDF | S1 (S2 no hace falta) |
| **A1. Sala Animatic** (#135) | Reproducción de los planos con sus duraciones, edición de bordes en la tira, transiciones elegibles (corte, fundido, otros) | S2 |
| **A2. Audio del animatic** (#136, hecho; propiedades de audio con claves, mezcla de ejemplo y barra de progreso al exportar) | Pista de audio, onda y reproducción sincronizada; exportar el MP4 con sonido | A1 y M8a (Issue de estudio #100) |

### Riesgos

- **Formato**: el cambio de `Panel` toca el guardado; hay que migrar y probar con archivos antiguos.
- **Deshacer**: las composiciones de los planos deben compartirse (`Arc`) para que deshacer no copie todo el proyecto, igual que en M6.
- **Rendimiento**: muchas miniaturas de composiciones obligan a una caché que se invalida solo al cambiar el plano.
- **Dos líneas de tiempo**: la tira del storyboard y la línea de tiempo de montaje conviven; hay que dejar claro cuál es cuál (la tira edita planos; la de montaje edita las capas del plano elegido).

## 6. Decisiones

Tomadas en la conversación:

1. **El plano es una composición**: sí.
2. **Una línea de tiempo del storyboard con dos modos** (Storyboard y Animatic): sí.

Valores por defecto asumidos, a corregir si no convienen:

3. **Numeración**: como en el software profesional de storyboard, escena y plano (por ejemplo «Escena 2 · Plano 30»), editable; el número simple (1, 2, 3) sigue visible en la cuadrícula.
4. **Audio**: el audio del animatic (A2) sigue a M8a y no se adelanta; el resto de fases no depende del sonido.

## 7. Estado de las fases

| Fase | Estado |
|---|---|
| S1. Plano como composición | Hecha en el Issue #132: Panel.comp y Composition.panel; doble clic abre el plano en el visor con sus capas, las herramientas y las paletas; «< Cuadrícula», plano anterior y siguiente; la miniatura y el animatic se rehacen al salir; duplicar y borrar planos llevan su composición; los archivos antiguos conservan sus dibujos (capa «Dibujo»). La miniatura solo muestra capas vectoriales |
| S2. Línea de tiempo del storyboard | Hecha en el Issue #133: la sala Storyboard tiene hueco de tiempo con el editor **«Línea de tiempo del storyboard»** (regla en segundos con cabeza de reproducción; tira de planos con miniatura, número, título y duración; borde derecho arrastrable para cambiar la duración, ajustada a cuadros; arrastrar el cuerpo para reordenar; doble clic abre el plano) y la **pista de cámara** (doble clic en la barra de un plano añade o quita un movimiento de cámara con claves al principio y al final: zoom y desplazamiento, con arranque suave opcional, que se edita en el panel «Plano» y se aplica en el animatic y al exportarlo). Operaciones: + Plano, Duplicar, **Dividir** por la cabeza de reproducción, Eliminar y Mover. Editor nuevo **«Miniaturas»** en columna vertical (se dibuja sobre ellas como en la cuadrícula), elegible desde el selector de cualquier hueco. La cámara no se ve todavía en el visor del plano, solo en el animatic |
| S3. Datos del plano y PDF | Hecha en el Issue #134: el panel derecho de la sala se llama **«Datos del plano»** y trae *Escena* y *Plano* (texto libre; el número que se ve es «escena·plano», o el de orden si está vacío) junto a título, duración, acción, diálogo, cámara, transición y notas; «Renumerar de 10 en 10» y «De 1 en 1»; la numeración sale en las miniaturas, la tira y la columna. **Exportar a PDF** (botón en el panel, en la barra del Storyboard y en la sala Exportar): hojas A4 en vertical, seis planos por hoja, con la miniatura de cada plano (con todas sus capas), número, título, duración y sus textos, escritas a mano en Helvetica sin dependencias nuevas. Duplicar un plano le quita el número propio para no repetirlo |
| A1. Sala Animatic | Hecha en el Issue #135 (con el #17). Tras probarla, la sala Animatic trae por defecto el **visor estándar y la línea de tiempo de montaje** (con las capas-clip del animatic); la **línea de tiempo del storyboard** en modo animatic se elige en el selector de su hueco de tiempo y ofrece: transporte (primer cuadro, anterior, reproducir y pausa, siguiente, último, bucle) con el contador en segundos y cuadros, regla en segundos cuya cabeza de reproducción es el cuadro actual (clic y arrastre mueven; al reproducir, la tira acompaña), bordes de cada plano arrastrables (la duración se ajusta a cuadros y los siguientes se desplazan), reordenar arrastrando, dividir, duplicar, y la pista de **transiciones** con un selector por plano: Corte, Fundido, Fundido a negro (capa negra solo durante la transición), Deslizar y Empujar (con movimiento de cámara en alguno de los dos planos se hace un fundido, porque comparten la posición). El animatic se **rehace solo** cuando cambian duraciones, transiciones, cámara, orden o composiciones de los planos (un proyecto recién abierto solo anota cómo está: no pisa lo que la persona hizo en la composición). Efecto colateral: la exportación y el visor dibujan ya las capas de color sólido (Issue #65) |
| A2. Audio del animatic | Hecha en el Issue #136 (con el M8a, Issue #15): **capa de audio** (LayerKind::Audio, referencia al archivo, nunca dentro del .ltoon) con WAV, MP3, FLAC, OGG y AAC/M4A leídos con symphonia; onda dibujada en la barra de la capa (línea de tiempo de montaje) y en una pista de audio de la línea de tiempo del storyboard; reproducción por cpal con el **reloj del audio** como maestro (la imagen se corrige si se separa más de dos cuadros y el sonido reinicia con el bucle); la opacidad es el volumen y el ojo silencia; la mezcla (de la composición principal y las precomposiciones, con su tiempo) se une al MP4 como AAC. El animatic de ejemplo trae los «boings» de A y B, y los audios sobreviven a rehacer el animatic. Límites: la mezcla se calcula entera al reproducir (hasta 8 minutos), no hay edición de ganancia por tramo ni recorte del inicio del clip, y el MP4 con sonido se probó con ffmpeg 9.1 (Gyan, instalado con `winget install Gyan.FFmpeg`): el MP4 del animatic de ejemplo sale con imagen y audio y con la duración esperada |

**Ajuste tras probar S1 (Issue #139)**: la cuadrícula es ahora un lienzo para hacer *thumbnails*. Con el Lápiz, el Pincel, las formas, el Borrador o el Bote se dibuja directamente sobre cada miniatura; el número del plano es su asa (clic abre el plano, arrastrar reordena); el tamaño se ajusta a la medida con el deslizador, Ctrl+rueda o «Ajustar» (que haga caber todos los planos). Mientras dura el trazo el plano se abre por dentro y se cierra al soltar; Deshacer vuelve a la escena sin entrar en el plano.

**Ajuste tras probar S2 (Issue #142)**: «Animatic > Xsheet» creaba una sola capa con dibujos aplanados. Ahora hay un único botón, **«Crear animatic»** (en la barra del Storyboard y en el panel de la sala Animatic), que crea o actualiza la composición «Animatic»: un clip por plano, en el orden y con la duración de la línea de tiempo del storyboard, con sus fundidos y su cámara. Cada clip es la **composición viva del plano** (una precomposición), así que si se cambia un plano el animatic lo refleja; los planos sin composición usan su dibujo aplanado. Se quita la columna aplanada.

**Ejemplo para el animatic (Issue #145)**: la pantalla de inicio ofrece «Ejemplo: Animatic con bocetos (A y B)», con la historia de la pelota en seis planos dibujados en mapa de bits (módulo demo_animatic.rs): cada plano es una composición con las capas «Personaje B» (azul), «Personaje A» (roja) y «Fondo», numerados 1·10 a 1·60, con textos, fundidos y cámara, y el animatic creado y abierto. Con esto la **miniatura de un plano** incluye ya los píxeles de sus capas de mapa de bits (antes solo los trazos vectoriales).

## Capa de audio: propiedades propias

Una capa de audio no tiene transformación, opacidad ni modo 3D. Sus propiedades son: **Ganancia** (−60 a +12 dB, reflejada en la onda), **Paneo** (−1 a 1), **EQ** de agudos, medios y graves (±15 dB), **Reverb** y **Eco** (0 a 1), y los interruptores **M** (mute) y **S** (solo). Todas llevan cronómetro y claves (`Prop::AUDIO` en `tracks.rs`) y se editan en el panel de la capa o en las filas de propiedades del montaje. El motor (`audio.rs`) procesa en bloques de 10 ms: EQ, luego FX, luego ganancia y paneo con rampas, para que las claves no produzcan chasquidos. El mismo procesado se usa al reproducir y al exportar el MP4.

## Exportación con progreso

Las exportaciones corren en un hilo aparte (`exportjob.rs`) con `render::Progress`: la sala Exportar muestra una barra con la fase (dibujando los fotogramas, codificando), un botón para cancelar y, al terminar, un mensaje claro de éxito (con la ruta del archivo) o de error. `LEONTOON_EXPORT_ESTADO` fuerza un estado para las capturas.

## Mezcla de ejemplo

`demo_animatic.rs` incluye cuatro MP3 ligeros (`app/assets/audio_demo/`, recortes de la carpeta de referencia de sonido): dos boings, ambiente y música. Al abrir el ejemplo se extraen a `%APPDATA%\LeonToon\muestras\animatic` y se crean las capas: música con fundidos y bajada durante el diálogo, ambiente con agudos recortados y algo de reverb, y ocho boings recortados (con `offset` y duración) en el cuadro de cada bote, A a la izquierda y B a la derecha, agrupados en la colección «Boings de A y B».
