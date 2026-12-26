# Salas y paneles por tipo de trabajo

Decisiones tomadas con la persona el 2026-12-25. Todavía no hay código.

«Vista previa» = panel nuevo arriba a la derecha, encima de Capas y del panel de la sala (no reemplaza ninguno).

| Tipo | Salas | Cambios |
|---|---|---|
| Storyboard | Storyboard, Exportar | Vista previa en las dos. Exportar usa la línea de tiempo del storyboard. |
| Animatic | Animatic, Exportar (se quita Storyboard) | Vista previa en la sala Animatic. Exportar queda como está. |
| Animación tradicional | Layout, Dibujo, Limpieza, Animación, Timing, Color, Exportar | Ver abajo. Layout y Exportar sin cambios. |
| Cutout o rigging 2D | Layout, Rigging, Animación, Interpolación, Exportar | Vista previa en todas. Animación = poses (línea de montaje con claves). Rigging: jerarquía de piezas, puntos de giro y sustitución de dibujos a la vista. |
| Motion graphics | Layout, Interpolación, Composición 3D, Exportar | Vista previa en todas. Línea de montaje en todas. Editor de curvas visible en Interpolación. |
| Stop Motion | Stop Motion, Timing, Exportar (se quita Layout) | Vista previa en Timing y Exportar; abajo, tira de fotos o X-Sheet de Stop Motion. |

## Animación tradicional, sala por sala

- **Animación (en bruto):** lápiz de boceto azul o rojo con suavizado bajo; papel cebolla encendido; hoja de exposición al lado y tira de miniaturas abajo; vista previa en bucle.
- **Limpieza:** boceto atenuado, teñido y bloqueado, con una capa nueva de línea; herramienta vectorial; panel de línea (grosor, color, nodos); vista previa.
- **Color:** colores administrados como materiales (con nombre, personalizables, asignables entre objetos); cubo con cierre de huecos; paletas grandes; capa de color aparte bajo la línea; vista previa.
- **Dibujo:** biblioteca de pinceles y ajustes a la derecha; selector de color grande con recientes; capas con fusión y opacidad; sin línea de tiempo.
- **Timing:** trazar la trayectoria (guía que no se exporta); marcas de espaciado arrastrables; curvas de entrada y salida suave; la capa sigue la trayectoria al reproducir.

## Fases

1. **Disposición:** salas de cada tipo, vista previa, línea de tiempo que corresponde y valores de entrada con lo que ya existe (herramienta, papel cebolla). Una sala compartida puede verse distinta según el tipo: la disposición pasa a depender de (tipo, sala).
2. **Salas de dibujo:** Dibujo, Animación, Limpieza.
3. **Color como materiales.**
4. **Timing con trayectorias.**
5. **Rigging más completo.**

Antes de cada fase: revisar qué de lo pedido ya existe en el programa.

## Estado de la fase 1 (2026-12-25)

Hecho: salas de cada tipo, vista previa encima de Capas (hueco `monitor`), línea de tiempo según (tipo, sala), curvas en Interpolación de Motion graphics y, al entrar en Animación tradicional, pincel, papel cebolla y reproducción en bucle. Lo que un proyecto ya tenía guardado (pestañas y editores elegidos) se respeta.

### Qué ya existe y qué falta (para las fases siguientes)

| Sala | Ya existe | Falta |
|---|---|---|
| Animación | Hoja de exposición al lado, pincel, suavizado y color ajustables, papel cebolla, bucle, vista previa | Entrar con lápiz azul o rojo y suavizado bajo sin pisar el color y el suavizado de las otras salas; tira de miniaturas abajo |
| Limpieza | Lápiz y pluma vectoriales, edición de nodos, paleta «Limpieza» | Boceto atenuado, teñido y bloqueado con capa de línea nueva; panel de línea propio |
| Color | Cubo, paletas con nombre, vista previa | Colores como materiales asignables; cierre de huecos; capa de color aparte automática; paletas grandes |
| Dibujo | Sin línea de tiempo, capas con fusión y opacidad | Biblioteca de pinceles a la derecha; selector de color grande con recientes |
| Timing | Claves, curvas de posición, interpolación por clave | Trayectorias, marcas de espaciado, curvas de entrada y salida, mover la capa por la trayectoria |
| Rigging | Sustitución de dibujo, claves por capa | Jerarquía de piezas y puntos de giro a la vista (hoy, punto de anclaje y vínculo entre capas) |

Deuda: en 960×620 la sala Animación tradicional deja el visor muy angosto (hoja de exposición y barra lateral; ya pasaba antes).

## Fase 5: sala de rigging para Cutout (decisiones del 2026-12-25)

Sala nueva de huesos, controladores y jerarquías; probablemente necesita paneles nuevos.

- **Deformación:** primero piezas rígidas (cada pieza es un dibujo que gira con su hueso); deformar el dibujo, en una fase posterior.
- **Controladores:** cinemática inversa; controles con forma sobre el personaje (no se exportan); selector de dibujos por miniaturas (ojos, bocas, manos) animable; límites de giro.
- **Líneas de tiempo:** montaje (huesos y claves) y convencional (cambios de dibujo), una a la vez con un interruptor.
