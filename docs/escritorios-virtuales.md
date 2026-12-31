# Escritorios virtuales

Shellite agrupa las ventanas de la barra de tareas cuando ocupa el lugar de Explorer. Con Explorer como escritorio, los atajos siguen en manos de Windows.

| Atajo | Resultado |
| --- | --- |
| Win+Tab | Abre o cierra la vista de ventanas y escritorios de Shellite. |
| Win+Ctrl+D | Añade un escritorio vacío al final y lo activa. |
| Win+Ctrl+← o → | Pasa al vecino sin dar la vuelta en los extremos. |
| Win+Ctrl+F4 | Une las ventanas al vecino de la izquierda, o al de la derecha si se cierra el primero. El último escritorio se conserva. |

Una ventana nueva o que vuelve a mostrarse por iniciativa de su aplicación pertenece al escritorio activo. Al cambiar se consulta la lista actual, incluso si aún no llegó el aviso de creación o cierre. Las ventanas cerradas se descartan. Las minimizadas conservan ese estado. Los diálogos abiertos de una ventana, que la barra no enseña, se ocultan y vuelven con ella. Un menú abierto se cierra, porque se quedaría delante del otro escritorio. Si una aplicación bloqueada o con más permisos impide marcar u ocultar su ventana, esta puede seguir visible al cambiar.

## Comprobación sin Explorer

En el escritorio Win32 aislado, sin ventana de shell, se pudo instanciar `IVirtualDesktopManager`. Para una ventana de prueba, `IsWindowOnCurrentVirtualDesktop` respondió verdadero pero `GetWindowDesktopId` devolvió `0x8002802B` (elemento no encontrado). La [interfaz pública de Windows](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-ivirtualdesktopmanager) permite consultar y mover ventanas, pero carece de operaciones para crear, activar o cerrar escritorios. Los grupos de Shellite son locales a la sesión del programa.

## Recuperación

Antes de ocultar se guarda de forma atómica la unión de las ventanas ya ocultas y las candidatas en `hidden-windows-<sesión>.json` dentro del directorio de datos de Shellite. Cada entrada contiene el identificador de ventana y el PID real de su propietario. No se guardan títulos ni capturas. Cada ventana recibe también una propiedad Win32 que desaparece al destruirse la ventana. Un identificador reutilizado, incluso en el mismo proceso, no basta para mostrarla.

Si falla la escritura se cancela la operación y se intenta devolver lo que ya estaba oculto. La salida normal, el inicio de la siguiente instancia y el supervisor después de la salida del proceso recuperan las ventanas. El supervisor lo hace antes de reintentar o devolver el escritorio a Explorer. Si Explorer se hace cargo mientras Shellite sigue abierto, se comprueba su identidad al recibir avisos de la barra. Si falta el archivo se buscan las marcas en el escritorio Win32 actual. No hay sondeo periódico.

La recuperación comprueba también las marcas cuando el archivo existe pero está incompleto. Si encuentra ventanas ocultas, registra el motivo y el resultado en `recovery.log`. Después de una recuperación se empieza con un solo escritorio. Si una aplicación está bloqueada, el aviso de mostrar puede quedar pendiente hasta que responda. Si se terminan a la vez Shellite y su supervisor, hace falta otro arranque de Shellite para ejecutar la recuperación.

## Win+Tab

La vista nativa sigue la [maqueta interactiva](win-tab.html). Muestra primero las ventanas del escritorio activo y luego las de los demás escritorios, identificadas por número, título e icono. La búsqueda abarca todos los grupos. Solo se piden miniaturas en directo para el escritorio activo. La franja inferior muestra hasta tres iconos por escritorio. Un escritorio vacío también se puede seleccionar.

- Haz clic en una ventana o pulsa Intro para activarla. Esc o Win+Tab cierra la vista. Las flechas y Tab recorren las ventanas. Escribe para filtrar por título o aplicación.
- Selecciona un escritorio en la franja o pulsa Mayús+← o Mayús+→. «Nuevo escritorio» crea uno vacío y lo activa.
- Arrastra una ventana a otro escritorio o a «Nuevo escritorio» para moverla con sus diálogos sin cambiar de grupo. También puedes usar los tres puntos, el botón derecho o Mayús+F10. Esc cancela el arrastre. Al activar una ventana de otro grupo o solicitar su cierre, Shellite cambia primero a ese escritorio para que los diálogos sean visibles.
- La cruz de un escritorio reúne sus ventanas con las del vecino. La cruz de una ventana o Supr solicita su cierre a la aplicación, que puede pedir guardar los cambios.

La vista se actualiza al recibir avisos de ventanas. Si una ventana deja de aparecer en los resultados o su identificador pasa a otro proceso, Shellite cancela el arrastre y cierra el menú de esa ventana. Solo pide miniaturas para la página visible, con un máximo de 24. Al cerrarla deja de solicitarlas. Quedan pendientes la comprobación visual en una sesión real con varias pantallas y la comparación de rendimiento con la versión anterior.

## Prueba aislada

`cargo run --locked -p smooth-platform --example isolated -- --workspace-actions` comprueba la recuperación y las operaciones de Win+Tab con ventanas Win32 de prueba y diálogos anidados. Omite las mediciones y las pruebas de menús.

`cargo test --locked -p smooth-shell overview_` comprueba que la pérdida de foco de otra pantalla no cierre Win+Tab y que un gesto no pase a otro proceso si Windows reutiliza un identificador. También prueba la acción del menú para mover una ventana con dos diálogos de A a C mientras B sigue activo. Un PID obsoleto cancela el traslado.

La prueba `overview_on_private_desktop_with_mixed_dpi` usa un escritorio Win32 oculto con dos monitores simulados al 100 % y al 150 %. Cambia el foco entre sus ventanas de entrada. Comprueba los destinos de arrastre en el monitor izquierdo, con coordenadas negativas. Envía a la ventana de prueba un movimiento sobre el otro monitor y comprueba que Windows libera la captura del ratón al cancelar. También registra una miniatura en DWM, la retira para mostrar el menú, la recupera y comprueba su liberación al cerrar la vista. No envía pulsaciones ni mueve el puntero. Falta validar el foco y el arrastre con pantallas físicas.

El proveedor de UI Automation expone el foco, la selección y el rectángulo de la ventana elegida. La prueba consulta esas propiedades con una ventana local y otra de un grupo inactivo. El nombre accesible de esta última incluye el número de escritorio. Queda por probar con Narrador en una sesión real.

Desde la raíz del repositorio, `shellite --render overview out.png es previews=docs/images` dibuja la vista con imágenes de ejemplo. Añade `light` para el tema claro o usa `overview-empty` para el escritorio vacío. Los textos de los controles caben en las comprobaciones en español al 100 % y alemán al 150 %.

`cargo +1.101.0 run --locked -p smooth-platform --example isolated -- --virtual-desktops` crea únicamente ventanas de prueba en el escritorio aislado. No necesita ejecutar Shellite. Comprueba los cambios de grupo, el fallo de escritura, la salida normal, la terminación de otro proceso sin limpieza, un registro obsoleto y la recuperación sin archivo. Mide también el tiempo de cambio y la memoria privada del ejemplo con 24 ventanas. Estas cifras no miden el rendimiento de la sesión de escritorio completa.

En cinco ejecuciones locales con Rust 1.101, la mediana de 40 cambios por ejecución osciló entre 16,6 y 18,7 ms. La memoria privada varió entre un 0 y un 1,61 % respecto al control que oculta y muestra las mismas ventanas sin agruparlas. El ejemplo informa también del arranque en frío. En una medición inicial sin control el incremento fue del 11,93 %. En la serie con control se observó que la memoria podía pasar de 5,367 a 5,785 MiB antes de crear los grupos.

En una comparación local de la función pura `Machine::step` con `1f4f6b4`, las medianas de tres series de 41 tandas de un millón de eventos sintéticos tardaron entre un 1,39 y un 2,48 % más. El tipo `Key` mantuvo sus 16 bytes. Queda por comprobar el límite global del 5 % en una sesión completa.
