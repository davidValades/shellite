# Guía de Shellite

[English](GUIDE.md) · [Volver al README](../README.es.md)

El detalle de lo que el README solo resume: [repositorios](#tus-repositorios), [Administrador de tareas](#administrador-de-tareas), [widgets en el escritorio](#widgets-en-el-escritorio) y [barra](#la-barra).

## Tus repositorios

![La lista de proyectos, con las ramas del elegido al lado](images/repositories-es.png)

*Repositorios* muestra los proyectos de `C:\repos`. Los que tienen cambios o commits por subir o bajar aparecen primero.
Con un clic ves el README o las ramas del proyecto. Con dos entras en la carpeta. También puedes abrirlo en tu editor o en un terminal.

![Un README con títulos, una lista y una tabla en el panel lateral](images/repository-readme-es.png)

El mismo panel aparece dentro de la carpeta del proyecto. Shellite recuerda tu elección y muestra las ramas si no hay README. Puedes arrastrar su borde izquierdo para cambiar el ancho y hacer doble clic para volver al tamaño automático.
Puedes seguir enlaces a otros archivos Markdown y volver. Las imágenes se leen del proyecto y nunca se descargan de Internet.

![El historial de un proyecto, con las líneas de sus ramas](images/history-es.png)

En *Ramas*, elige *Cambios* para ver lo que tienes pendiente o un commit para ver qué cambió.
La cruz oculta el panel y *… → Panel de Git* lo recupera. Git lee los datos en segundo plano.
Mirar no cambia nada, y no ejecuta ningún hook ni filtro que venga con un repositorio.

![Lo que ha cambiado en un archivo, línea a línea](images/changes-es.png)

En el grafo de *Ramas* o en *Historial*, **Fetch** actualiza las referencias, **Pull** avanza la rama sin crear una fusión y **Push** publica la rama sin forzar.
Usa **Ctrl+Mayús+F**, **Ctrl+Mayús+L** o **Ctrl+Mayús+P**, respectivamente. Pull y Push requieren una rama con seguimiento remoto.
Comprueba el destino antes de confirmar. Estas operaciones usan la configuración y los hooks de Git del proyecto.
Para dejar los iconos estáticos, desactiva *Configuración → Apariencia → Animar los iconos*.

Abre **Ramas, etiquetas y stashes** para explorar el historial por referencia. La marca ✓ identifica la rama activa.
En una ventana estrecha, pulsa *Todas las ramas* o el nombre del filtro para desplegar el panel.
Con **Ctrl+B** puedes buscar por nombre, moverte con las flechas y elegir con **Intro**. **Esc** limpia la búsqueda y después devuelve el foco al grafo.
Elegir una referencia solo filtra la vista. No cambia la rama activa, no aplica stashes y no cambia el destino de Pull o Push.
**F5** vuelve a leer las referencias locales. Para actualizar las ramas remotas usa **Fetch**.

En *Cambios*, pulsa **+** para preparar un archivo o **−** para sacarlo del índice conservando tus ediciones.
También puedes seleccionar una fila y pulsar **Espacio**. Con **Tab** alternas entre la lista y el mensaje.
**Commit** (**Ctrl+Intro**) guarda solo lo preparado. Si sigues editando un archivo preparado, verás las dos versiones en filas distintas.
**Commit & Push** (**Ctrl+Mayús+Intro**) crea el commit local y te pide confirmar el destino antes de publicar.
Si cancelas el envío o falla, el commit queda en tu rama.

### Revisar y comparar

Abre un archivo en *Cambios* o un commit en *Historial*. Pulsa **D** para alternar entre la vista unificada y dos columnas.
**W** ignora los espacios al comparar. **F3** y **Mayús+F3** saltan al bloque siguiente o anterior. Usa **←** y **→** para leer líneas largas.
En un commit, **Tab** activa la lista de archivos. Elige uno con las flechas e **Intro** o vuelve a *Todos los archivos*.
En *Cambios*, **Espacio** prepara o retira el archivo completo, incluso si has ocultado diferencias de espacios.

Haz clic derecho en un commit del grafo y elige *Marcar para comparar*. En otro commit, abre el menú y elige *Diff* con los dos identificadores.
El primero es la base y el segundo, el destino. En *Historial* también puedes usar **M** para marcar o desmarcar y **C** para comparar.
**Mayús+F10** abre el menú del commit seleccionado. Desde ahí puedes copiar el SHA, crear una rama local (**B**) o una etiqueta ligera (**T**).
Escribe el nombre, pulsa **Intro** y confirma, o cancela con **Esc**. La rama activa y tus archivos se mantienen como estaban.

> ¿Tienes los proyectos en otro sitio? Pon su carpeta en la variable de entorno `SHELLITE_REPOS`.

## Administrador de tareas

El Administrador de tareas tiene su propio icono en la ventana, en la barra y en el selector de ventanas. Arrastra un borde y verás cómo se ajustan la lista y las gráficas sin soltar el ratón. Cuando hay poco ancho, las cuatro gráficas forman una cuadrícula de 2 × 2 y las velocidades de lectura y escritura aparecen debajo de cada nombre.

![Resumen en una ventana estrecha con cuatro gráficas en dos filas](images/tasks-es.png)

![Gráficas de rendimiento del Administrador de tareas en tema claro](images/tasks-performance-es.png)

Se abre desde el menú contextual de la barra, la búsqueda de Inicio, los paneles de CPU o memoria, el menú `Win`+`X` de Shellite o con `shellite --tasks`. `Ctrl`+`Mayús`+`Esc` sigue abriendo el Administrador de tareas de Windows aunque Shellite no esté abierto.

- **Resumen** agrupa las aplicaciones del escritorio actual y solicita un cierre normal para que puedan pedir guardar los cambios.
- **Procesos** permite filtrar por nombre o PID (`Ctrl`+`F`), ordenar por consumo de CPU, memoria privada o E/S e inspeccionar un proceso antes de forzar su cierre (con confirmación previa; los procesos elevados, críticos o protegidos no se fuerzan).
- **Rendimiento** muestra el último minuto de CPU, memoria física, disco más activo y tráfico de red. `F5` pausa o reanuda el muestreo, y la recogida de datos se detiene automáticamente al minimizar u ocultar la ventana.

## Widgets en el escritorio

![Widget opcional de Correo abierto junto a los iconos del escritorio en tema oscuro](images/desktop-mail-es.png)

![Widget opcional de GitHub mostrando repositorios recientes en tema claro](images/desktop-github-es.png)

Activa *Configuración → General → Windows → Widgets en el escritorio* para colocar iconos de cuenta en modo lectura sobre el escritorio (desactivado por defecto):

- **Correo** (Gmail y Outlook): los últimos 4 mensajes en texto plano y vista de lectura integrada.
- **GitHub**: repositorios recientes y revisiones solicitadas, con enlace para abrir el repositorio o la PR en GitHub.
- **Calendario** (Google Calendar y Microsoft Graph): las próximas 4 citas y su detalle.

Cada widget ocupa una celda de una cuadrícula invisible sin tarjetas fijas, intercambia su posición al arrastrarlo (`Esc` cancela) y un doble clic en el fondo oculta o recupera los iconos. Tanto *Mostrar escritorio* (`Win`+`D`) como pasar el puntero por encima para previsualizar el escritorio mantienen visibles la barra y los widgets. Junto a Explorer se muestran en una capa anclada al fondo y recortada exactamente a sus iconos para no interferir con los clics ni los archivos de Explorer, sin inyección ni hooks.

Las cuentas se vinculan mediante el flujo OAuth oficial en el navegador con permisos estrictamente de solo lectura. Shellite no recoge contraseñas, cifra los tokens en local con DPAPI de Windows, solo carga datos al abrir el panel y cancela el trabajo al cerrarlo (sin sondeo en segundo plano). *Quitar del escritorio* oculta el icono conservando la cuenta vinculada; *Desvincular cuenta* pide confirmación y borra las credenciales locales. Puedes probarlos sin conexión con `shellite --desktop-demo` o consultar la configuración OAuth y el diseño en [ESCRITORIO.md](ESCRITORIO.md).

## La barra

Los iconos se animan suavemente al pasar el puntero y los botones de cierre se iluminan en rojo con una cruz giratoria; *Configuración → Apariencia → Animar los iconos* desactiva el movimiento. El modo juego puede priorizar el rendimiento mientras juegas.

En *Configuración → Barra → Islas* puedes unir las métricas de rendimiento arrastrando una sobre otra.

Shellite consulta directamente a Windows el uso del motor gráfico más ocupado y la temperatura de GPU más alta disponible. Shellite usa la zona térmica de CPU si el firmware la identifica.

En procesadores compatibles, *Configuración → Barra → Islas → Temperatura CPU* permite instalar un servicio opcional para todo el equipo. La instalación requiere permisos de administrador e incluye el instalador oficial de PawnIO si falta el controlador. Después, las cuentas normales pueden leer la temperatura sin avisos de administrador. Quitar el lector afecta a todas las cuentas y conserva PawnIO. [Módulos y licencias](../crates/platform/pawnio/README.md).
