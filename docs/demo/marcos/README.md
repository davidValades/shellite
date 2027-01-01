# Marcos de otros programas: pruebas y maqueta

[`index.html`](index.html) es la maqueta interactiva. No usa la red y no cambia nada en Windows. La opción A ya está en el programa, apagada de fábrica. B y C solo están en la maqueta.

La regla fija: nada entra en otros programas, no se cambia el estilo de sus ventanas y no hay casos especiales para ninguno. Solo se pide a Windows lo que ofrece desde fuera, con `DwmSetWindowAttribute`.

## Qué deja cambiar Windows

Probado en Windows 10.0.26300 con `probe_frames`, desde otro proceso y en un escritorio privado. «Aceptado» quiere decir que Windows no da error, pero el efecto no se pudo ver.

| Ventanas | Borde | Esquinas | Color del título | Texto del título | Modo oscuro | Material |
|---|---|---|---|---|---|---|
| Win32 clásica, cuadro de diálogo, Mapa de caracteres, consola | Aceptado | Aceptado, se puede leer | Funciona, visto | Funciona, visto | Cambia el título | Aceptado; en algunas cambia el aspecto |
| Chromium, Firefox, WinUI 3, ventanas con marco propio | Aceptado | Aceptado | Aceptado, sin efecto: dibujan su barra | Sin efecto | Sin efecto visible | Cambia el fondo de las ventanas vacías. Chromium pone los suyos |
| Con más permisos que Shellite (simulado) | Rechazado | Rechazado | Rechazado | Rechazado | Rechazado | Rechazado |

- Cada cambio tarda entre 1 y 24 µs.
- Duran tras maximizar, minimizar, restaurar y los mensajes simulados de foco, tema y color. No hace falta repetirlos.
- Las esquinas, el modo oscuro y el material se pueden leer. Los colores del borde, del título y del texto, no.
- Windows solo ofrece sus propias esquinas. El radio exacto de Shellite no es posible.

**Sin probar:** aplicaciones de la Tienda (UWP), porque se abrirían en la sesión real. Electron tampoco; Chromium sirve de referencia. Las ventanas de administrador se simularon con un proceso de menos permisos. El borde y las esquinas no aparecen en las imágenes de un escritorio que nadie ve, así que falta mirarlos en la pantalla, igual que el foco y el cambio de tema reales.

## Qué hace el programa

Borde, esquinas y colores del título. El modo oscuro y el material son de cada programa y no se tocan.

Un color de título que haya puesto el programa se respeta: se mira un punto de la barra antes de cambiarla. Las esquinas que haya elegido, también. **El color del borde no se puede saber.** Si un programa tenía el suyo, se pierde hasta que lo ponga otra vez.

## Cristal alrededor: cuánto retraso lleva

Haría falta una ventana nuestra detrás de la otra. Windows avisa cuando la ventana ya se ha movido, así que la nuestra siempre llega después. `probe_halo` mueve una ventana 600 veces y mide cuánto tarda la nuestra.

| Ventanas con cristal | Qué se hace | Mediana | 99 % | Peor | Mal en 60 Hz | Mal en 144 Hz | Procesador, 600 pasos |
|---|---|---|---|---|---|---|---|
| 1 | Mover | 0,23 ms | 0,46 ms | 0,62 ms | 1,4 % | 3,4 % | 141 ms |
| 1 | Estirar | 0,42 ms | 1,52 ms | 2,54 ms | 2,6 % | 6,2 % | 234 ms |
| 20 | Mover | 0,35 ms | 0,68 ms | 1,12 ms | 2,2 % | 5,2 % | 234 ms |
| 20 | Estirar | 0,46 ms | 0,94 ms | 2,58 ms | 2,9 % | 6,9 % | 250 ms |

«Mal» es la probabilidad, en cada paso, de que una imagen salga con la ventana ya en su sitio y el cristal todavía en el anterior. Está calculada a partir del retraso, no vista. En esos casos el retraso es de una imagen. En una pasada anterior, un paso tardó 26 ms: dos imágenes a 60 Hz y cuatro a 144 Hz.

A 144 Hz, con un paso por imagen, son entre 5 y 10 imágenes malas por segundo. El cristal tiembla al mover deprisa. **No está bien para dejarlo siempre puesto.**

Es además el mejor caso. La ventana seguidora estaba vacía y su proceso no hacía otra cosa. Falta sumar el dibujo del cristal con el tamaño nuevo, y no se pudo medir lo que cuesta difuminar, porque Windows no compone un escritorio que nadie ve.

El orden sí aguanta. Con 1 ventana, la nuestra vuelve a estar justo detrás en 0,05 ms; con 20, en menos de 0,6 ms. Hasta entonces puede verse un instante fuera de orden.

## Las tres opciones

| | A · Línea | B · Cristal en reposo | C · Cristal que sigue |
|---|---|---|---|
| Qué se ve | Borde, esquinas y título | Lo de A y cristal en la ventana activa, menos al mover o estirar | Lo de A y cristal siempre |
| Retraso | Ninguno: lo pinta Windows | No se ve, porque no está mientras se mueve | Se ve |
| Ventanas nuestras de más | Ninguna | Una | Una, o una por ventana |
| Riesgo | Bajo | Medio. Los programas que mueven su ventana a su manera no avisan al empezar | Alto |
| Tamaño | Hecho | M | L |

## Recomendación

**A** ahora. Si David quiere cristal, **B** y solo en la ventana activa. C queda descartada por el retraso.
