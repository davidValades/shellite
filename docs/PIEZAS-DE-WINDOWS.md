# Piezas de la shell de Windows que usa Shellite

Inventario del código del escritorio, los menús y Files. Parte de la versión 0.3.9 (`034c74f1`) más los cambios del escritorio descritos en [Escritorio](ESCRITORIO.md#vista-nativa-de-archivos). Las DLL son las que se vieron cargar con un depurador en un escritorio privado, o en los módulos de los procesos abiertos. Las que solo entran al abrir un menú, un cuadro o una carpeta virtual no se han medido.

## Inventario

| Pieza de Windows | Dónde | Qué hace | Qué carga | ¿Hacerlo propio? |
| --- | --- | --- | --- | --- |
| `IShellView` | Escritorio | Dibujaba los iconos | `windows.storage`, y por cada elemento lo mismo que la lista propia | **Hecho.** Solo queda como último recurso |
| `IShellItemImageFactory` para apps de la Tienda | Barra | Daba su logotipo | `windows.ui.xaml` (17,9 MB), `starttiledata`, `windowsudk.shellcommon`, `windows.ui.immersive` y otras | **Hecho.** Se lee del paquete. La shell solo responde si no hay un archivo adecuado |
| `IShellItemImageFactory` para miniaturas e iconos | Escritorio, barra y Files | Miniaturas e iconos de archivos | `thumbcache`, `edputil` y el generador de cada formato | No. Los generadores son de otros programas |
| `IContextMenu` | Escritorio, listas de salto y Files | Menú con lo que añaden otros programas | Las DLL de cada programa, al abrir el menú | **No.** Es la única vía para esos menús. Shellite ya los dibuja y hace suyas las órdenes de abrir carpetas, renombrar, borrar, pegar y crear carpeta |
| `IFileOperation` | Escritorio y Files | Copiar, mover, borrar y pedir permiso de administrador | `windows.storage` | No. La papelera, los permisos y la nube dependen de ella. Las preguntas y el historial para deshacer ya son propios |
| `IShellFolder`, `EnumObjects` | Escritorio y Files | Nombres y elementos como Este equipo, la papelera o la red | `windows.storage`, `propsys` y proveedores | No del todo. En el escritorio hace falta para los elementos que no son archivos |
| `SHGetImageList`, `SHGetFileInfo` | Escritorio y Files | Iconos por tipo | `windows.storage`, `windowscodecs`. La primera llamada reserva la lista de iconos del sistema, con un mapa de bits de 1 MiB que cuenta como memoria privada | Posible, con una lista propia pequeña. Ahorraría cerca de 1 MiB, pero hay que rehacer la caché y la resolución de iconos por tipo |
| `IShellIconOverlay` | Escritorio | Flecha de acceso directo y estado de sincronización | `filesyncshell64`, `ehstorshell`, `cscui`, `wininet`, `setupapi` | No, los estados son de otros programas |
| Pintado de la lista con iconos de Windows (`comctl32`) | Escritorio | Carga cada icono al pintarlo | `gdiplus`, `policymanager` | Posible si la lista usa siempre imágenes propias. Ahorro sin medir |
| `IDropTarget`, `DoDragDrop`, ayudantes de arrastre | Escritorio, barra y Files | Arrastrar entre programas | `ole32`, `dataexchange`, `twinapi.appcore` | No, es el protocolo común de Windows |
| `IShellLinkW`, `IPropertyStore` | Barra, listas de salto y Files | Leer y escribir accesos directos | `linkinfo`, `apphelp`, `appresolver` | No compensa. Leer el formato a mano perdería la reparación de destinos movidos |
| `FOLDERID_AppsFolder` | Barra, buscador y Files | Lista de aplicaciones | `appresolver`, `windows.staterepository*` | No. Es la lista oficial de apps de la Tienda |
| `IAutomaticDestinationList` y afines | Listas de salto | Recientes y fijados | Sin medir | La lectura y el dibujo ya son propios. Windows sigue escribiendo el archivo |
| `IExplorerBrowser` | Files | Panel de control y otras carpetas virtuales | La extensión abierta, al entrar en ella | No. Cada extensión trae su propia vista |
| `IShellWindows` | Escritorio y Files | Que otros programas encuentren las ventanas de carpetas | Sin medir | No, es un contrato con otros programas |
| Dispositivos portátiles (WPD) | Files | Móviles y cámaras | `wpdshext`, `portabledeviceapi`, `playtodevice`, `dlnashext`, `mmdevapi` | Retrasarlo hasta que haga falta. Lo lleva el hilo de Files |
| `IFileOpenDialog` | Ajustes y Files | Elegir un archivo | El cuadro completo, al abrirlo | Posible con el selector de Shellite Files |
| `SHQueryRecycleBin`, `SHEmptyRecycleBin` | Menú del escritorio y Files | Contar y vaciar la papelera | Nada propio que se haya visto | No compensa |
| `ShellExecuteEx`, `IApplicationActivationManager` | Todo | Abrir programas y documentos | Sin medir | No. Aplica asociaciones, permisos y el filtro de SmartScreen |

## Bibliotecas presentes en todos los procesos de `shellite-files.exe`

También las tienen los que no muestran ventana: `gdiplus` (1,9 MB), `dbghelp` y `dbgcore` (2,6 MB), `winmm`, `rstrtmgr`, `ncrypt` y `ntasn1`. `dbghelp` y `rstrtmgr` parecen las mejores candidatas a carga diferida, porque sirven para fallos y para archivos en uso. No se ha cambiado ni medido nada en `files/`.

## Medidas

`shellite.exe --shell` en un escritorio privado, con 11 iconos, compilación `release`, 8 rondas por columna (4 para el número de DLL) y el monitor de entrada de texto activo. Se lanzaron cuatro mediciones a la vez, por lo que la CPU tiene ruido. Mediana y, entre corchetes, mínimo y máximo.

| | 0.3.9 | Nueva, vista de Windows | Nueva, vista propia |
| --- | --- | --- | --- |
| DLL cargadas | 137 | 129 | 128 |
| Memoria privada (MiB) | 25,3 [24,0–26,0] | 27,1 [25,6–27,9] | 25,2 [24,3–26,4] |
| Memoria privada residente (MiB) | 16,2 [15,7–16,6] | 16,0 [15,6–16,4] | 15,2 [15,0–15,4] |
| Datos propios de las DLL (MiB) | 1,74 | 1,55 | 1,54 |
| Identificadores abiertos | 1056 [1033–1105] | 1029 [1002–1060] | 902 [899–914] |
| Objetos GDI | 55 | 55 | 52 |
| CPU hasta los 12 s (ms) | 1773 [1594–1938] | 1898 [1453–2375] | 1547 [1438–1813] |
| CPU en 8 s de reposo (ms) | 109 [47–172] | 78 [31–94] | 94 [63–94] |
| Lecturas y escrituras en reposo | 0 | 0 | 0 |

La memoria privada total no mejora: la diferencia con 0.3.9 cabe en la variación entre rondas. Sí bajan la residente, los identificadores y las DLL. `windows.ui.xaml.dll` deja de cargarse. La columna de la vista propia incluye las miniaturas.
