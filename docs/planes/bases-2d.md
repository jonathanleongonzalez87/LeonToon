# Bases de LeonToon como programa de animación 2D

**Estado: en marcha.** La fase 1 está hecha en la rama `feat/dibujos-reutilizados`, sin fusionar; las fases 0, 2 y 3, sin empezar. Fecha: 2026-12-31 (sobre la versión 0.11.1).

## Objetivo

Que LeonToon sirva como programa 2D completo (tradicional, cut-out, motion graphics y Stop Motion, con el 3D como herramienta) corrigiendo ahora lo que toca el formato del proyecto, sin rehacer lo que ya funciona.

Las bases que se conservan: capas por tipo, composiciones dentro de composiciones, pistas de animación por propiedad, capas madre e hija, salas según la técnica y el catálogo de editores.

## Reglas para todas las fases

1. Un proyecto de cualquier versión anterior se abre y se ve igual. Cada fase lleva una prueba con un proyecto del formato viejo.
2. Antes de guardar por primera vez un proyecto viejo en formato nuevo, se deja una copia del original que no se sobrescribe (el `.bak` actual se pisa en el guardado siguiente, así que no basta).
3. Una fase, una rama y un PR. No se empieza la siguiente sin probar la anterior.
4. Ninguna fase cambia la disposición de las salas.

## Fase 0. Versión del formato

**Hoy:** el archivo `.ltoon` no lleva número de versión, y al leerlo se ignoran los campos desconocidos. Un programa viejo que abra un proyecto más nuevo puede perder datos al guardarlo, sin avisar.

**Cambio:** campo `format` en el proyecto. Sin campo = formato 1. Si el número es mayor que el que el programa conoce, avisa y no deja guardar encima.

**Límite:** las versiones ya publicadas (0.11.1 y anteriores) no van a avisar.

**Listo cuando:** un proyecto sin `format` abre igual; uno con un número mayor muestra el aviso y el archivo no cambia.

## Fase 1. Dibujos con identidad propia

**Hoy:**
- Cada fotograma clave apunta a un dibujo en memoria. Si se reutiliza uno (sustitución de dibujo, bocas, ciclos), al guardar se escribe una copia por cada uso y al reabrir son dibujos distintos. Comprobado con una prueba temporal: 1 dibujo antes de guardar, 2 después.
- Al editar un dibujo reutilizado solo cambia el fotograma que se está editando, también antes de guardar (`Layer::drawing_at_mut` usa `Arc::make_mut`). Deducido del código; no probado en pantalla.

**Cambio (como se hizo):** cada dibujo reutilizado lleva un número (`Drawing::share`). Al editarlo cambian todos sus usos y al abrir se vuelven a unir si siguen idénticos. El archivo aún escribe una copia por uso: así los programas anteriores lo siguen abriendo y por eso esta fase no necesitó la fase 0. Reutilizan: sustitución de dibujo e ida y vuelta. Duplicar y copiar y pegar hacen copias sueltas.

**Decidido (2026-12-31):** al editar un dibujo usado en varios fotogramas cambian todos sus usos. Un botón «hacer único» lo separa cuando se quiera una variante.

**Proyectos viejos:** cada copia guardada pasa a ser un dibujo propio. No se unen solas, porque dos dibujos iguales pueden ser distintos a propósito.

**Pendiente:** escribir cada dibujo una sola vez (archivos más pequeños), junto con la fase 0.

## Fase 2. Colores como materiales

**Hoy:** cada trazo guarda su color. «Cambiar en la escena» reemplaza en los trazos vectoriales los que tengan exactamente ese color, así que dos partes distintas con el mismo color cambian juntas. Por el código, recorre las capas de la composición abierta, no las de otras composiciones, y no toca mapas de bits.

**Cambio:** el trazo y el relleno pueden apuntar a un color de la paleta por identificador. Cambiar ese color actualiza todo lo que apunta a él, en todas las composiciones. El color libre sigue existiendo.

**Proyectos viejos:** quedan como color libre.

**Listo cuando:** dos colores de paleta con el mismo valor se pueden cambiar por separado.

## Fase 3. Efectos y máscaras

**Hoy:** las capas tienen modo de fusión y opacidad, pero no máscaras ni efectos.

**Cambio:** una lista ordenada de efectos por capa, con parámetros animables con las mismas pistas de claves. Se empieza por dos: máscara con la capa de arriba y desenfoque.

**Toca:** modelo, `render.rs`, visor y exportación.

**Listo cuando:** lo exportado coincide con lo que se ve y un proyecto sin efectos se dibuja igual que antes, sin ir más lento.

## Para después (se añade encima, sin migrar)

Huesos, cinemática inversa y deformación para cut-out; trayectorias y espaciado; estado de vista por área (hoy zoom, desplazamiento, papel cebolla y herramienta son globales); dividir y unir áreas; ordenar el código, que se concentra en `LeonApp` y `model.rs`.
