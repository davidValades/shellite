# Escritorios virtuales

Shellite agrupa las ventanas de la barra de tareas cuando ocupa el lugar de Explorer. Con Explorer como escritorio, los cuatro atajos siguen en manos de Windows. Win+Tab conserva su vista de ventanas del escritorio actual.

| Atajo | Resultado |
| --- | --- |
| Win+Ctrl+D | Añade un escritorio vacío al final y lo activa. |
| Win+Ctrl+← o → | Pasa al vecino sin dar la vuelta en los extremos. |
| Win+Ctrl+F4 | Une las ventanas al vecino de la izquierda, o al de la derecha si se cierra el primero. El último escritorio se conserva. |

Una ventana nueva o que vuelve a mostrarse por iniciativa de su aplicación pertenece al escritorio activo. Al cambiar se consulta la lista actual, incluso si aún no llegó el aviso de creación o cierre. Las ventanas cerradas se descartan. Las minimizadas conservan ese estado. Los diálogos abiertos de una ventana, que la barra no enseña, se ocultan y vuelven con ella. Un menú abierto se cierra, porque se quedaría delante del otro escritorio. Si una aplicación bloqueada o con más permisos impide marcar u ocultar su ventana, esta puede seguir visible al cambiar.

## Comprobación sin Explorer

En el escritorio Win32 aislado, sin ventana de shell, se pudo instanciar `IVirtualDesktopManager`. Para una ventana de prueba, `IsWindowOnCurrentVirtualDesktop` respondió verdadero pero `GetWindowDesktopId` devolvió `0x8002802B` (elemento no encontrado). La [interfaz pública de Windows](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-ivirtualdesktopmanager) permite consultar y mover ventanas, pero carece de operaciones para crear, activar o cerrar escritorios. Los grupos de Shellite son locales a la sesión del programa.

## Recuperación

Antes de ocultar se guarda de forma atómica la unión de las ventanas ya ocultas y las candidatas en `hidden-windows-<sesión>.json` dentro del directorio de datos de Shellite. Cada entrada contiene el identificador de ventana y el PID real de su propietario. No se guardan títulos ni capturas. Cada ventana recibe también una propiedad Win32 que desaparece al destruirse la ventana. Un identificador reutilizado, incluso en el mismo proceso, no basta para mostrarla.

Si falla la escritura se cancela la operación y se intenta devolver lo que ya estaba oculto. La salida normal, el inicio de la siguiente instancia y el supervisor después de la salida del proceso recuperan las ventanas. El supervisor lo hace antes de reintentar o devolver el escritorio a Explorer. Si Explorer se hace cargo mientras Shellite sigue abierto, se comprueba su identidad al recibir avisos de la barra. Si falta el archivo se buscan las marcas en el escritorio Win32 actual. No hay sondeo periódico.

Después de una recuperación se empieza con un solo escritorio. Si una aplicación está bloqueada, el aviso de mostrar puede quedar pendiente hasta que responda. Si se terminan a la vez Shellite y su supervisor, hace falta otro arranque de Shellite para ejecutar la recuperación.

## Datos para la futura vista

La apariencia queda pendiente de los dibujos de David. La vista necesitará una instantánea coherente al abrirse y tras cada cambio.

- Lista ordenada de escritorios, incluidos los vacíos, índice activo y número de ventanas por escritorio. Los índices de `Desktops::groups()` y `current()` empiezan en cero y cambian al cerrar un grupo.
- Por ventana, identificador vigente, escritorio, aplicación, título, icono, monitor, estado minimizado y si tiene el foco. La lista visible de la barra solo contiene el grupo activo. Para los demás habrá que conservar o consultar esos datos mientras la ventana siga existiendo.
- Acciones disponibles según la posición y el número de grupos. Para mover una ventana sin cambiar de escritorio existe `Command::Move(ventana, destino)`. Habrá que validar el destino y la ventana con la instantánea vigente.
- Actualizaciones al aparecer, cerrarse o reaparecer una ventana y al crear, activar, cerrar o mover. Se pueden usar los avisos de ventanas que ya recibe Shellite y refrescar los grupos mientras la vista esté abierta.

## Prueba aislada

`cargo +1.101.0 run --locked -p smooth-platform --example isolated -- --virtual-desktops` crea únicamente ventanas de prueba en el escritorio aislado. No necesita ejecutar Shellite. Comprueba los cambios de grupo, el fallo de escritura, la salida normal, la terminación de otro proceso sin limpieza, un registro obsoleto y la recuperación sin archivo. Mide también el tiempo de cambio y la memoria privada del ejemplo con 24 ventanas. Estas cifras no miden el rendimiento de la sesión de escritorio completa.

En cinco ejecuciones locales con Rust 1.101, la mediana de 40 cambios por ejecución osciló entre 16,6 y 18,7 ms. La memoria privada varió entre un 0 y un 1,61 % respecto al control que oculta y muestra las mismas ventanas sin agruparlas. El ejemplo informa también del arranque en frío. En una medición inicial sin control el incremento fue del 11,93 %. En la serie con control se observó que la memoria podía pasar de 5,367 a 5,785 MiB antes de crear los grupos.

En una comparación local de la función pura `Machine::step` con `1f4f6b4`, las medianas de tres series de 41 tandas de un millón de eventos sintéticos tardaron entre un 1,39 y un 2,48 % más. El tipo `Key` mantuvo sus 16 bytes. Queda por comprobar el límite global del 5 % en una sesión completa.
