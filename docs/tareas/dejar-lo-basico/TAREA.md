# Tarea: botón «Dejar lo básico»

Encargo de David, escrito por Claude el 27 de diciembre de 2026, para Codex trabajando sobre este repositorio en GitHub. No hace falta el PC de David.

- Parte de la rama `claude/project-thread-kucgxf`, que es `main` más esta carpeta. Trabaja en una rama tuya. No hagas push a `main`.
- Los menús propios y los escritorios virtuales de la 0.2.0 no están en `main` y se unirán después. Este cambio va detrás de la 0.2.0.
- Esta carpeta es solo el encargo: bórrala en tu último commit.

Lee antes `docs/DESIGN.md` y `CONTRIBUTING.md`.

## Qué quiere David

Un botón que libere memoria y deje el PC con lo básico. David ha elegido que cierre solo los programas que él marque. No vacía cachés: eso no acelera el PC y pide administrador.

El aspecto está aprobado. Son los tres paneles de [dibujo.png](dibujo.png), con programas y cifras inventados.

### 1. El panel Memoria

Como hoy, con un botón nuevo abajo, a todo el ancho y con el color de acento: «Dejar lo básico…».

### 2. La lista

El panel cambia a «Dejar lo básico», con «Marca lo que se cierra» a la derecha. Una fila por programa: casilla, icono, nombre, nota si la hay y memoria. Debajo, una tarjeta: «Siempre se queda: Windows, Shellite, el antivirus, el sonido y los iconos junto al reloj». Al pie, «Cancelar» y «Cerrar 2 programas», con el número real. Sin nada marcado, ese botón está apagado y no hace nada.

### 3. El resultado

El panel Memoria con la cifra nueva y una tarjeta: «0,9 GB más libres. Antes había 9,8 GB libres. Ahora hay 10,7 GB». Si un programa no se ha cerrado, otra tarjeta: «Editor de texto sigue abierto», con el botón «Ver la pregunta» o «Ver el programa», que lo trae delante. Al pie, «Hecho».

## Reglas

1. **Nunca se fuerza un cierre.** Usa `wins::close`, que equivale a pulsar la X. No uses `end_task`, `end`, `TerminateProcess` ni `Act::EndTask` en ningún caso, tampoco si el programa no responde.
2. **Nada se cierra sin ver la lista y pulsar el botón.** Tampoco cuando ya hay programas recordados.
3. **La primera vez no hay nada marcado.** Al pulsar «Cerrar», se recuerda qué programas estaban marcados y cuáles no de entre los que se veían. Los recordados que hoy no estén abiertos no se olvidan.
4. **Se cierra lo que se vio.** La lista no cambia de orden ni gana filas mientras está abierta. Justo antes de cerrar, comprueba que cada ventana existe y sigue siendo del mismo proceso. Una ventana nueva no se cierra.
5. **Quedan fuera de la lista:** Shellite, sus carpetas (puede haber una copia en marcha), el escritorio, los procesos de Windows y los programas que solo tienen icono junto al reloj.
6. **Programas abiertos como administrador:** Windows no deja cerrarlos desde aquí. Salen apagados, con «Abierto como administrador». `wins::elevated` lo dice.
7. **Varias ventanas de un programa** son una sola fila. Se cierran todas, también las de otros monitores. No uses `windows_on`, que puede dejar fuera las de otro monitor.
8. **Escritorios virtuales:** en `main` no existen todavía. Al unir, habrá que decidir qué pasa con las ventanas ocultas en otro escritorio. Deja en un solo sitio el código que reúne las ventanas de un programa, para que ese cambio sea pequeño.

## Notas de las filas

Una tabla corta por nombre de ejecutable, en `core` y con pruebas. No intentes cubrirlo todo; un programa desconocido va sin nota.

| Tipo | Nota |
| --- | --- |
| Navegadores | Un formulario a medias se puede perder |
| Terminales | Se corta lo que esté ejecutando |
| Editores y ofimática | Suele preguntar si hay algo sin guardar |
| Chats y tiendas de juegos | Puede seguir abierto junto al reloj |
| Juegos (`wins::listed_game`) | Lo que no hayas guardado se pierde |

El dibujo dice «Te preguntará si hay algo sin guardar». Se cambia por «Suele preguntar…» porque Shellite no puede garantizarlo. Las notas no pueden prometer que algo es seguro.

## La cifra

- La lista enseña la memoria privada de cada programa, sumando sus procesos, como ya hace `Sampler::top`. Esa función devuelve solo los primeros: hace falta la de todos los programas de la lista, sin repetir el recorrido de procesos.
- El resultado no es esa suma. Es la diferencia de memoria disponible (`mem_total - mem_used`), medida justo antes de cerrar y otra vez cuando los programas se han ido.
- Si la diferencia es menor de 50 MB, o negativa, di «La memoria libre apenas ha cambiado». Nunca digas que el PC va más rápido, ni «limpiar», ni «optimizar».

## Saber qué sigue abierto

- `wins::watch` ya avisa cuando una ventana se va. Usa eso, no un sondeo.
- Pasados unos 5 segundos, lo que siga abierto sale en la tarjeta. Si se cierra después con el panel abierto, la tarjeta y la cifra se actualizan.
- «Pregunta si quieres guardar» solo si se ve de verdad una ventana de diálogo del programa. Si no se sabe, basta con «sigue abierto». Si no responde (`wins::hung`), dilo.
- Si David cierra el panel, no queda nada en marcha.

## Cómo está hoy

- `crates/shell/src/views/widgets.rs`: `draw` pinta `Island::Memory` con `big` y `top`; `size` fija el alto del panel; `body` es la parte con desplazamiento.
- `crates/shell/src/views/mod.rs`: `topics`, `size`, `radius`, `draw` y `body` de cada `What`.
- `crates/shell/src/state.rs`: `What`, `Act`, `wins`, `owner`, `app_name`. `crates/shell/src/acts.rs`: `CloseApp` ya cierra las ventanas de un programa.
- `crates/shell/src/app.rs`: `Tick::Stats` pide las medidas solo con el panel o la isla a la vista. `jobs.rs`: `stats`, en su propio hilo.
- `crates/platform/src/stats.rs`: `Sampler::sample` y `top`. `crates/platform/src/wins.rs`: `Lister::list`, `close`, `elevated`, `hung`, `watch`, `activate`.
- `crates/core/src/config.rs`: `Config`. Una configuración antigua sin el dato nuevo debe seguir leyéndose.

Lo que se pueda decidir sin Windows va en un archivo nuevo de `crates/core`, con pruebas: qué filas salen, qué está marcado, qué se recuerda, la nota de cada programa y el texto del resultado.

## Detalles que se olvidan

- Todo se maneja también con el teclado y con lector de pantalla: las casillas son `Role::Toggle`. Escape cierra sin cerrar programas.
- Con muchos programas, la lista se desplaza y los botones siguen a la vista. Con ninguno: «No hay programas que cerrar».
- Claro y oscuro, 100 % y 200 %, y textos largos en alemán y ruso.
- Los textos pasan por `tr("…")`, con la clave en inglés y una línea en cada idioma de `crates/core/src/lang/`. Ponlas junto a `Takes the most memory`, no al final. Una prueba comprueba que no falte ninguna.
- Añade las tres vistas a `--render` (`crates/shell/src/render.rs`), con datos inventados.

## Archivos que no se tocan

- `install.ps1`, `.github/`, los README, `CHANGELOG.md` y `files/`. Escribe en el resumen la línea que pondrías en `CHANGELOG.md`.
- En `crates/shell/src`: `install.rs`, `entry.rs`, `update.rs`, `companion.rs`, `alone.rs`, `guard.rs` y `main.rs`.
- En `crates/platform/src`: `desk_*.rs`, `desktop.rs`, `keys.rs`, `folders.rs`, `apps.rs` y `lib.rs`.

Hay más trabajo sin unir que cambia `crates/shell/src/app.rs`, `input.rs`, `crates/core/src/config.rs` y los idiomas. Ahí haz el cambio mínimo.

## Límites

- Sin administrador, servicios, tareas programadas, registro nuevo ni inyección. Nada de `EmptyWorkingSet`, `SetProcessWorkingSetSize` ni `NtSetSystemInformation`.
- Sin dependencias nuevas.
- Con el panel cerrado, esto no cuesta nada: ni temporizadores ni recorridos de procesos.
- No unas nada a `main`, no publiques versiones y no quites ni saltes pruebas para que pasen.

## Comprobar sin Windows

Shellite solo funciona en Windows, pero desde Linux se puede comprobar casi todo menos ejecutarlo:

    rustup target add x86_64-pc-windows-msvc
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc
    cargo test -p smooth-core --locked

Si clippy avisa de que falta el icono, es normal fuera de Windows. Si algo falla, repite solo lo que falló.

Las pruebas completas se pasan en Windows con `.github/workflows/ci.yml`, que arranca al abrir un PR. Abre uno en borrador contra `main`, llamado «Dejar lo básico», y arregla lo que falle. No lo marques como listo.

## Al terminar

Escribe en el PR, en español y corto: qué funciona, qué commits hay, la línea para `CHANGELOG.md` y qué no has probado. Di claramente que no se ha visto en un Windows real. Queda para después, en el PC de David: las capturas con `--render`, cerrar programas de verdad y las medidas de velocidad y memoria, que no pueden empeorar más de un 5 %.
