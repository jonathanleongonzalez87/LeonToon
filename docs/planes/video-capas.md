# video-capas — Capas de video con su audio

**Decisión (usuario, 2026-12-25):** en «cuadro por cuadro» con fps distintos, el audio se estira o encoge para seguir a la imagen sin cambiar el tono (`atempo` de ffmpeg, argumentos en array).

## Objetivo
Al importar un video MP4 o MOV, aparece una capa de video que se puede mover, recortar, cortar, posicionar, escalar y hacer transparente, y otra capa de audio con su sonido. Se ve, se oye y sale en las exportaciones. No se dibuja dentro del video.

## Fases
| Fase | Qué entrega | Depende de |
|---|---|---|
| **V1 (primera)** | Importar, las dos capas (todavía independientes), ver, reproducir, editar, guardar y exportar | — |
| **V2** | Capas enlazadas y «Separar»; «Localizar video…»; tamaño y vaciado de la caché | V1 |

Cada fase es un ciclo. El pedido queda completo con V2: no publicar el release con solo V1.

## Criterios de aceptación

Las pruebas con ffmpeg se corren en este equipo con su carpeta `bin` en el `PATH` (ver `docs/pendientes.md`), y su salida no debe decir «se omite».

### V1
- [ ] `cargo test` (desde `app/`) pasa completo; `cargo build --release` sin avisos nuevos.
- [ ] Mayús+A → Video (o «Video» en el buscador F3) con un MP4 1080p con sonido crea una capa de video y, debajo, una de audio «<nombre> (audio)», ambas desde el cabezal y con la misma duración (±1 cuadro). El proyecto se alarga si hace falta.
- [ ] Un video sin pista de audio crea solo la capa de video y avisa «El video no tiene sonido».
- [ ] Sin ffmpeg o ffprobe: se ofrece indicar la ruta; si se cancela, aviso con cómo instalarlo y el proyecto no cambia.
- [ ] Con fps distintos (30 en proyecto de 24) pregunta «Conservar duración», «Cuadro por cuadro» o «Cancelar». Con 2 s a 30 fps: conservar da 48 cuadros; cuadro por cuadro da 60. Con fps iguales no pregunta.
- [ ] La importación muestra barra de avance y «Cancelar», la interfaz sigue respondiendo y, al cancelar, no quedan capas, procesos `ffmpeg` ni carpetas `.parcial`.
- [ ] Importar dos veces el mismo archivo con el mismo modo no vuelve a extraer (prueba: la segunda devuelve «en caché» sin lanzar ffmpeg).
- [ ] Posición, escala, rotación y opacidad (con claves) afectan al video en el visor y en la exportación.
- [ ] Con un pincel, relleno o pluma sobre la capa de video sale «Esta capa no contiene dibujos».
- [ ] Recortar la entrada 24 cuadros hace que la capa empiece mostrando el cuadro 25 del video; cortar con la cuchilla da dos capas que juntas muestran lo mismo que antes; la salida no se alarga más allá del último cuadro del video. Vale en la línea de tiempo de montaje, en la horizontal y en el panel «Capa».
- [ ] Reproducir 30 s de un 1080p en `--release`: el sonido no se corta, la imagen no se separa más de 2 cuadros del audio y arrastrar el cabezal nunca congela la ventana (se muestra el último cuadro disponible mientras carga).
- [ ] Exportar PNG, secuencia, GIF y MP4 incluye el video; el MP4 trae su sonido.
- [ ] Guardar, cerrar y abrir conserva ambas capas. Un `.ltoon` sin video se guarda sin campos nuevos.
- [ ] Si se borra la caché y el original sigue ahí, al abrir se regenera en segundo plano. Si se mueve el original y la caché está, se ve igual y lo avisa. Si faltan los dos, el visor muestra un recuadro «Video no encontrado» y exportar se niega nombrando la capa.
- [ ] Rehacer el animatic no borra capas de video puestas en su composición.

### V2
- [ ] Al importar, las dos capas quedan enlazadas (icono en la fila). Mover, recortar o cortar cualquiera deja ambas con la misma entrada, salida y recorte; tras cortar hay dos parejas independientes. Deshacer restaura las dos de una vez.
- [ ] «Separar video y audio» rompe el enlace. Borrar una capa deja la otra, sin enlace. Duplicar una crea una copia sin enlace.
- [ ] «Localizar video…» vuelve a enlazar un archivo movido; si no es el mismo (huella distinta), pide confirmación y regenera.
- [ ] «Vaciar caché de video…» muestra cuánto ocupa, pide confirmación, no toca lo que usa el proyecto abierto ni archivos ajenos (prueba con un archivo extraño dentro de la carpeta) y mueve a `_papelera`.

## Diseño

### Modelo (`model.rs`)
```rust
LayerKind::Video                               // nombre "Video", letra "Vi"
pub struct VideoRef {
    pub path: String, pub rel: Option<String>, pub name: String,
    pub key: String,      // huella: nombre de su carpeta en la caché (32 hex)
    pub per_frame: bool,  // true = cuadro por cuadro
    pub rate: f32,        // cuadros en caché por segundo de video
    pub frames: u32,      // cuadros en caché
    pub start: u32,       // cuadro en caché que se ve en in_f (recorte del principio)
    pub audio: bool,      // ¿traía sonido?
}
Layer.video: Option<VideoRef>                  // serde default + skip_serializing_if
Layer.link: Option<u64>                        // V2; ídem
AudioRef.video_key: Option<String>             // el WAV sale de la caché; path/rel apuntan al video original
```
- Cuadro en caché para el cuadro `f`: `start + (f - in_f)` si `per_frame`; si no, `start + floor((f - in_f) * rate / fps_proyecto)`. Todo entero salvo esa división.
- `trim_in` y `split_layer` avanzan `start` con la misma fórmula; el audio sigue usando `offset` en segundos como hoy. La salida se topa con `frames` en todos los sitios que la cambian.
- `AudioRef::resolve`: con `video_key`, devuelve `<caché>/<key>/audio.wav` si existe. Así la mezcla, la onda, el storyboard y la exportación de audio no cambian.
- Compatibilidad: los `.ltoon` viejos abren igual. Uno **con** video no abre en 0.7.1 (tipo de capa desconocido); anotarlo en las notas del release.
- `sanitize`: `key` y `video_key` deben ser hex; si no, se descarta la referencia. `rate` entre 1 y 120, `frames` ≤ 9000, `start < frames`.

### Módulo `media.rs` (sin interfaz)
1. `probe(ffprobe, path)`: `-print_format json -show_entries format=duration:stream=codec_type,avg_frame_rate` → duración, fps, si hay audio.
2. Huella: SHA-256 de tamaño + primer y último MiB + `per_frame` + `rate` + versión del formato. No depende de la ruta.
3. Cuadros: `ffmpeg -nostdin -v error -protocol_whitelist file -f mov -i file:<ruta> -map 0:v:0 -an (-vf fps=<fps_proyecto> | -fps_mode passthrough) + escala a 1920 de lado mayor como máximo -q:v 3 -progress pipe:1 <dir>/f_%06d.jpg`.
4. Audio: `... -map 0:a:0 -vn -ac 2 -ar 48000 -c:a pcm_s16le [-af atempo=<fps_proyecto/fps_video>] audio.wav`.
5. Ancho y alto salen del primer JPEG (ffmpeg ya aplica el giro de los videos de teléfono).

Probado el 2026-12-25 con ffmpeg 9.1 (el instalado): 2 s 1080p30 dan 48 cuadros con `fps=24` y 60 con `-fps_mode passthrough`; `atempo=0.8` da 2,5 s de WAV.

El proceso se lanza con `spawn` (no `output`), sin ventana de consola; stdout da el avance, stderr se drena en otro hilo, y cancelar o cerrar la app mata el hijo.

### Caché
- Dónde: `%LOCALAPPDATA%\LeonToon\video\<key>\` (`f_000001.jpg…`, `audio.wav`, `meta.json`). Local, no Roaming ni OneDrive. En pruebas, carpeta temporal.
- Se extrae a `<key>.parcial` y se renombra al terminar; `meta.json` es el registro de que la app la creó (lista de archivos y tamaños). Sin `meta.json` válido no cuenta como caché.
- Un solo tamaño (resolución de origen, máximo 1920) para visor y exportación: con un proxy reducido, el MP4 saldría borroso.
- Límites: 5 min o 9000 cuadros por video; 5 GB en total. Si no cabe, se rechaza la importación diciendo cuánto ocupa y dónde. **Sin borrado automático.**
- Limpieza al cancelar o fallar: solo los archivos `f_*.jpg`, `audio.wav` y `meta.json` de la `.parcial` creada en esa ejecución, y luego la carpeta si quedó vacía.
- Vaciado (V2, skill `borrado-seguro`): solo carpetas con nombre hex, `meta.json` válido, dentro de la raíz y que no sean enlaces; van a `video\_papelera\<fecha>\`, se eliminan a los 7 días con el mismo re-chequeo, con log. Dry-run = la lista que se muestra antes de confirmar.

### Visor y exportación
- Visor: segundo `stopmotion::Loader` (reutilizado tal cual: cada cuadro se pide como un `SourceFrame` y la clave es `(key, número)`). Pide el actual y 8 por delante, nunca más de 8 pendientes; guarda 16 texturas (~130 MB a 1080p). Si el actual no está, deja el anterior.
- El dibujo del cuadro es el mismo cuadrilátero ajustado al lienzo de `paint_stopmotion`.
- Exportación y visor compuesto (fusión o inclinación): `draw_video` en `render.rs`, con la caché de fotos de `SmCache` generalizada a `(id, carpeta, archivo)`.
- El audio sigue siendo el reloj (sin cambios en `audio_follow`).

### Importación (interfaz)
Elegir archivo (mp4, mov, m4v) → comprobar ffmpeg → `probe` en un hilo → preguntar fps si difieren → extraer en un hilo con ventana de avance → al terminar, un solo `checkpoint` e insertar las capas. Una importación a la vez; si se abre otro proyecto, se cancela.

### Enlace (V2)
`Project::sync_link(li)` copia `in_f`, `out_f` y el recorte de `li` a su pareja (mismo `link`, misma composición). Se llama desde los puntos que ya editan barras: `montage.rs` (`BarIn`, `BarOut`, `BarShift`), `timeline.rs`, `panels.rs` y `storyboard.rs::apply_audio_edits`. `split_layer` corta las dos y da un `link` nuevo a las segundas mitades. Una capa bloqueada en la pareja impide la edición y lo avisa.

## Archivos
**Crear**
- `app/src/media.rs`: probe, huella, órdenes de ffmpeg, extracción con avance y cancelación, caché.
- `app/src/app/videoui.rs`: importar, preguntar fps, avance, pintar en el visor, aviso de ausentes.

**Modificar**
- `main.rs`, `app.rs`: módulos, estado (tarea, loader, texturas), sondeo por cuadro, limpieza en `after_load`, regeneración al abrir.
- `model.rs`: tipo, `VideoRef`, `resolve`, `trim_in`, `split_layer`, `sanitize`; incluir `Video` donde el animatic conserva solo `Audio` (dos filtros); `ALL`, `label`, `tint`.
- `render.rs`: `draw_video`; `find_ffmpeg` busca también en `%LOCALAPPDATA%\Microsoft\WinGet\Packages`; `find_ffprobe` (junto a ffmpeg).
- `stopmotion/playback.rs`: caché de fotos por carpeta.
- `app/canvas.rs`: pintar la capa. `app/catalog.rs`: `layer_block`. `app/edit.rs`: `add_layer_kind`. `app/audioui.rs`: nada salvo compartir la creación de la capa de audio.
- `app/montage.rs`, `app/timeline.rs`, `app/panels.rs`: tope de salida (V1), datos del video en el panel, `sync_link` (V2).
- `app/rooms.rs`: sacar la búsqueda y petición de ffmpeg a una función común. `app/exportjob.rs`: negar la exportación si faltan cuadros.
- `app/flow_tests.rs`: pruebas de punta a punta.

## Pasos
**V1**
1. Pruebas y código de la lógica pura: fórmula de cuadros, recorte, corte, tope, `sanitize`, serialización.
2. `media.rs`: análisis del JSON de ffprobe (respuesta grabada), huella, argumentos, rutas rechazadas.
3. `media.rs`: extracción real, caché, avance y cancelación (pruebas con ffmpeg).
4. `render.rs` y exportación.
5. Importación en la interfaz y capas.
6. Capa de audio desde el video (con `atempo` según la decisión).
7. Visor y reproducción.
8. Ausentes y regeneración; verificación con datos reales.

**V2**: enlace (pruebas primero) → separar, borrar, duplicar → localizar → vaciar caché.

## Pruebas
**Unitarias, sin ffmpeg:** cuadro en caché en los dos modos (30/24, 24/30, 29,97); recorte y corte; salida topada; `.ltoon` viejo abre y vuelve a guardarse sin campos nuevos; `key` con `..` o barras se descarta; ruta UNC o con `://` se rechaza; argumentos (lista blanca, `-f mov`, prefijo `file:`, `atempo`); ausentes detectados.

**Con ffmpeg (se omiten si no está, como la de MP4):** el video se genera con `lavfi` (`testsrc2` + `sine`), sin binarios en el repo. Cubren: conteo de cuadros en ambos modos; video sin audio; ruta con espacios y acentos; segunda importación desde caché; cancelación sin restos; duración del WAV; PNG exportado con los colores del cuadro esperado; MP4 con pista de audio.

**Datos reales (pendiente del usuario):** 1) un MOV vertical de teléfono: que no salga girado; 2) un MP4 1080p de 30 s en proyecto de 24 fps, ambos modos: escuchar la sincronía; 3) exportar MP4 y compararlo con el original. Anotar tiempo de extracción y MB de caché, y medir en `--release` cuánto tarda en decodificarse un cuadro (objetivo < 25 ms).

## Riesgos
- **Seguridad**
  - ffmpeg y ffprobe siempre con argumentos en array, `file:` delante de la ruta, `-protocol_whitelist file` y `-f mov` (un archivo disfrazado de lista de reproducción no abre otras rutas ni la red).
  - Un `.ltoon` ajeno trae rutas: rechazar UNC y URL antes incluso de comprobar si existen (evita conexiones de red al abrir), exigir extensión de video, `rel` relativa y `key` hex. La caché nunca se toma del `.ltoon` como ruta.
  - Regenerar al abrir ejecuta ffmpeg sobre un archivo local que el `.ltoon` señala; las reglas anteriores lo acotan.
  - `find_ffmpeg` solo mira la ruta que señaló la persona, el `PATH`, junto al programa y los paquetes de winget.
- **Rendimiento y costo** (estimaciones salvo lo medido)
  - Caché: 150–350 KB por cuadro 1080p real → 30 s a 30 fps ≈ 140–320 MB; WAV ≈ 11 MB por minuto. El video sintético de prueba dio ~95 KB por cuadro.
  - Extracción: medido 8,5× tiempo real con video sintético; con video real esperar 3–10×.
  - Con fusión o inclinación, el visor compone en la CPU y lee el JPEG en el hilo de la interfaz: puede perder cuadros. Medir; si pasa de 25 ms, precargar en `SmCache` desde un hilo.
  - La mezcla de audio se corta a los 8 minutos (límite que ya existe).
- **UX**
  - Videos HDR o HLG de teléfono pueden verse lavados.
  - Cambiar los fps del proyecto después de importar: en «cuadro por cuadro», el audio ya estirado deja de coincidir; hay que reimportar. En «conservar duración» sigue en tiempo, muestreando los cuadros que ya hay.
  - Más de 1920 px de lado se reduce a 1920.
  - Decisión del arquitecto, revisable: borrar una capa enlazada no borra la otra (no se pierde nada sin pedirlo).

## Fuera de alcance
Dibujar o rotoscopiar dentro del video; velocidad, bucle e invertir; WebM, MKV u otros formatos; empaquetar ffmpeg; video en la vista 3D y en las viñetas del storyboard; arrastrar y soltar el archivo; miniaturas dentro de la barra; README y release (tarea aparte, después).

## Notas de V1 (cambios sobre el diseño)
- `VideoRef.base_fps`: fps del proyecto al importar. La huella de «cuadro por cuadro» lo incluye (el WAV estirado depende de él) y permite rehacer la caché aunque después cambien los fps.
- La carpeta a medio extraer es `<key>.<proceso>-<n>.parcial`: dos ejecuciones no comparten ni se pisan carpeta.
- Una caché incompleta se mueve a `video\_papelera` y se vuelve a sacar.
- Al rehacer el animatic, las capas de video quedan por encima de los clips (no con los audios, al fondo).
- El sonido de un video sale solo de la caché: sin el WAV no se usa el original.

## Notas de V2
- Las barras de una pareja se cambian solo con `Project::trim_layer_in`, `trim_layer_out`, `shift_layer` y `split_layers` (en lugar del `sync_link` del diseño). Manda el video: el sonido copia su entrada, salida y recorte.
- Un gesto del ratón es un solo paso de Deshacer (antes, arrastrar una barra dejaba uno intermedio).
- La papelera de la caché es `video\_papelera\<fecha>\`; se purga al arrancar el programa.

## Deuda para los próximos ciclos
- La marca de enlace solo sale en la lista de capas, no en las filas de la línea de tiempo de montaje.
- Precomponer solo una de las dos capas enlazadas deja el enlace sin efecto mientras estén en composiciones distintas; si se vuelven a juntar, la primera edición las iguala al video.
- «Localizar video…» necesita la capa de video: un sonido cuyo video se borró no se puede volver a preparar.
- La papelera de la caché no cuenta para el límite de 5 GB: hasta que se purga (7 días), el disco puede ocupar más.
- Con fusión, inclinación o precomposición, los cuadros siguientes se precargan en otro hilo, pero la escena se compone en la CPU en el hilo de la interfaz (~14 ms por cuadro a 1080p medidos, sin contar la subida de la textura).
- Cambiar los fps del proyecto no recorta la salida de las capas de video hasta el siguiente deshacer o al abrir; se mantiene el último cuadro.
- Si la app se mata a la fuerza durante una importación, ffmpeg termina por su cuenta y queda una carpeta `.parcial`, que «Vaciar caché» retira pasado un día.
- Exportar a escala reducida muestrea los cuadros de 1920 sin reducirlos antes (puede verse algo de dentado).
- Audio en una ruta de red fuera de la carpeta del proyecto: suena en la sesión en que se importó, pero al volver a abrir el `.ltoon` no se busca (evita conectar con equipos escritos en un proyecto ajeno).
- Las rutas de las secuencias Stop Motion de un `.ltoon` pueden apuntar a la red (comportamiento anterior, sin revisar en esta tarea).
- `find_ffmpeg` ya no busca en Descargas ni en `C:\ffmpeg`: quien lo tenga ahí lo señala una vez (se guarda en `%APPDATA%\LeonToon\ffmpeg.txt`). Anotarlo en las notas del release.
