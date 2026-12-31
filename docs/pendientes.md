# Pendientes (14 de diciembre de 2026)

Estado: versión **0.12.0** preparada, `main` al día. Reglas de trabajo en `CLAUDE.md`/memoria: cada cambio = Issue + PR (`Refs #N`), no cerrar Issues sin que la persona lo diga, respuestas en español.

Hecho en 0.5.0: pegar imágenes y selección de píxeles (mover, escalar, girar), capa sólida, reproducción y código de tiempo en las líneas de tiempo, capa Time Code, subtítulos del animatic, título del PDF.

Hecho en 0.6.0: VU de audio (#159), compilación más ligera (#195), muestras y buscador en los pinceles (#198), tamaño por defecto al importar .abr (#200), punto al final del trazo con tableta (#204), aportes de MorionTutoriales (punto de anclaje, papel cebolla y 3D por capa, rotar vista), perspectiva real (#209), propiedades 3D como en el software profesional, cámara de uno y dos nodos y capas sólidas que se transforman (#208).

Hecho en 0.7.1: pistas de audio del storyboard que se mueven, recortan y dividen, una fila por audio; vista previa que sigue al cabezal con sus transiciones; zoom de las líneas de tiempo hasta ver todo, botón Ajustar y scrollbars con asas de zoom (#223).

Hecho en 0.7.0: visor al estilo Blender (orbitar con el ratón, Mayús y Ctrl + clic central, Num 9), G, S y R modales con ejes y valores, Relleno en F y Rotar vista en Ctrl+R, menú F3 (#217), herramienta Cámara con el ratón (#208).

Hecho en 0.8.0: capas de video con su audio enlazado, salas por tipo de trabajo (fase 1), diálogos en naranja, iconos de herramientas y arreglo del cabezal en el montaje.

Hecho en 0.9.0: cinco casos de pérdida de trabajo (#28), menos memoria al guardar y deshacer (#30) y exportar con el look de la mesa (#32).

Hecho en 0.10.0: menos memoria y carga al exportar (#36), storyboard en la sala Exportar y opciones del PDF (#37), botones y diálogos modales (#38) y selección múltiple de planos (#39). Pendiente: decodificar los dibujos bajo demanda al abrir proyectos.

Hecho en 0.12.0: un dibujo reutilizado se edita en todos sus usos, sigue unido al reabrir y se puede separar con «Hacer único».

Hecho en 0.11.1: pulido de la sala Animación (Supr borra todo lo elegido y el dibujo visible, arrastrar selecciona o mueve, línea de destino y Esc, aviso al alargar la escena y encabezado de tiempo sin encimarse).

Hecho en 0.11.0: sala Animación (lápiz de boceto, tira de dibujos, mover, copiar y pegar fotogramas, y rango de reproducción a la vista) y el ejemplo del saco de harina en la pantalla de inicio.

## Siguiente
0. **3D**: heredar la inclinación en hijas y colecciones, papel cebolla y trazo en vivo en capas inclinadas, medir el rendimiento en release; desplazar y acercar en las vistas 3D que no son la de Cámara con la dirección real de la vista.
1. ~~VU de audio (#159)~~ hecho en 0.6.0.
2. ~~Compilación~~ hecho: `debug = 0` e `incremental = false` en `[profile.dev]` (el debug pasó de ~10 GB a ~750 MB). `target` va a `C:/cargo-target/leontoon` con un `.cargo/config.toml` local en la carpeta `V2` (fuera del repositorio, para no romper el CI ni a otras personas); el .exe queda en `C:\cargo-target\leontoon
elease\leontoon.exe`. `app/target` (~5,9 GB) ya no se usa y se puede borrar.
3. ~~Video en el montaje~~ hecho en 0.8.0 (deuda en `docs/planes/video-capas.md`). Siguen las fases 2 a 5 de `docs/planes/salas-por-tipo-de-trabajo.md`.
4. Limpieza opcional: `tools/prueba-webcam/target` (~225 MB), `app/shots`, `git gc`, carpeta vacía `app/src_backup_2026-11-19`.

## Datos útiles
- ffmpeg: `%LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg*\bin` (no está en el PATH de la sesión).
- Ganchos de captura (`--screenshot ruta`): `LEONTOON_MUESTRA=animatic`, `LEONTOON_SALA`, `LEONTOON_TAM=1500x900`, `LEONTOON_HUECO=animatic/props=audio_vu`, `LEONTOON_VU=izq,der`, `LEONTOON_EXPORT_ESTADO`.
- Atajos del montaje: Ctrl+Mayús+D corta en el cabezal, Ctrl+D duplica, botón ✂ Cuchilla.
- Si la cuota semanal está baja, abrir sesión nueva en vez de seguir en una conversación larga.