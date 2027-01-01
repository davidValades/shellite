# Entrada de texto sin Explorer

Windows reparte la escritura entre varios procesos. Este documento dice qué hace ya Shellite, qué sigue dependiendo de
`TextInputHost.exe` y qué merecería la pena sustituir. Las observaciones son de Windows 11, compilación 26300, con Shellite
como escritorio y sin `explorer.exe`.

## Qué hace Shellite

| Atajo | Sin Explorer | Con Explorer |
|---|---|---|
| `Win+.` y `Win+;` | Panel propio de emojis, kaomojis y símbolos | El de Windows |
| `Win+V` | Historial propio, aunque esté desactivado: entonces dice dónde activarlo | El propio si el historial está activado; si no, el de Windows |
| `Win+Espacio` y `Win+Mayús+Espacio` | Cambia a la distribución siguiente o a la anterior y dice cuál es | Lo hace Windows |

El panel de emojis también se abre desde la búsqueda de Inicio, con «emojis y símbolos».

**Cómo escribe.** El programa de destino conserva el foco, el cursor y la selección. Mientras el panel está abierto, el
enganche de teclado de Shellite se queda con las teclas y se las pasa al panel. Lo elegido se escribe con `SendInput` y
`KEYEVENTF_UNICODE`, sin tocar el portapapeles. Solo si no se puede escribir allí, por ejemplo en un programa de administrador,
se copia y un aviso lo dice. Si el panel no responde a 32 teclas seguidas, el enganche le devuelve el teclado al programa.

**Límites.**

- Un método de entrada chino, japonés o coreano no puede componer en la búsqueda del panel, porque el foco no es suyo. Los nombres en inglés sí se encuentran.
- En un teclado español, `Win+;` es la tecla que Windows llama `VK_OEM_1`, no la que escribe `;`. Windows hace lo mismo.
- Las banderas de países salen como dos letras, como en todo Windows.
- No hay GIF.
- El historial de `Win+V` guarda texto sin formato, archivos e imágenes. El de Windows conserva además el formato y se sincroniza entre equipos.

## Qué depende de `TextInputHost.exe`

Lo que sigue sale de leer los binarios y los procesos en marcha, sin cambiar nada. No se ha probado a quitar el proceso.

| Pieza | Dónde está | Papel |
|---|---|---|
| Servicio de entrada | `InputService.dll`, servicio `TextInputManagementService`, inicio automático | Motores de escritura, predicción y reparto de teclas |
| `ctfmon.exe` | Lo inicia el servicio | Marco de servicios de texto (TSF) en la sesión |
| `TextInputHost.exe` | Paquete `MicrosoftWindows.Client.CBS`, con `TextInput.dll` e `InputApp.dll` | Las ventanas: emojis, teclado táctil, escritura a mano, dictado y candidatos |
| Gestor del teclado táctil | `twinui.pcshell.dll`, dentro de Explorer o de `ShellAppRuntime.exe` | Decide cuándo y dónde aparece el teclado, y precarga la aplicación |
| `TabTip.exe` | `Common Files\microsoft shared\ink` | Puerta de entrada antigua: recibe las peticiones de mostrarlo u ocultarlo |

El proceso sigue en marcha sin Explorer, con `svchost.exe` como proceso padre. En una lectura ocupaba 34,7 MB privados.
No se ha comprobado qué componente pide que arranque ni si vuelve solo después de cerrarlo.

### Teclado táctil

`TextInput.dll` contiene el teclado y `twinui.pcshell.dll` lo coloca y lo muestra. Sin `TextInputHost` no hay teclado táctil,
y los programas que esperan `InputPane` no reciben su posición. `osk.exe`, el teclado en pantalla de accesibilidad, es un programa
aparte y sirve de alternativa.

**¿Rehacerlo?** No ahora. Dibujar teclas y enviarlas con `SendInput` es sencillo. Lo caro es el resto: saber cuándo un campo de
texto recibe un toque, apartar el contenido tapado, las distribuciones de cada idioma, la predicción y la pantalla de inicio de sesión,
a la que Shellite no llega. Solo tiene sentido si Shellite se usa en tabletas. Un primer paso barato sería un botón en la barra que
pida el teclado de Windows; habría que probar en una pantalla táctil que responde sin Explorer.

### Escritura a mano

El lienzo está en `TextInput.dll`. El reconocimiento tiene una API pública, `Windows.UI.Input.Inking`, y depende de los paquetes de
escritura a mano de cada idioma. Sin `TextInputHost` se pierden el lienzo y la escritura directa en los campos.

**¿Rehacerlo?** No. Un lienzo propio que reconozca y escriba es posible, pero la escritura directa sobre un campo necesita que
colaboren los programas y Windows. El uso previsto en un equipo de escritorio no lo justifica.

### Candidatos de chino, japonés y coreano

El motor y la ventana están separados. Los motores (`ChsIME.exe`, `ChxEM.DLL`, `InputService.dll`) mandan la lista a través de un
cliente interno, `CandidateWindowClient`, y `TextInput.dll` la dibuja, con paneles distintos para chino y japonés. Sin esa ventana
el motor puede seguir componiendo, pero quien escribe no ve las opciones. Para chino y japonés eso deja la escritura casi inútil.
En coreano afecta sobre todo a la conversión a hanja, porque las sílabas se componen sin elegir. Los programas que dibujan sus propios
candidatos mediante TSF, como algunos juegos, y los métodos de entrada de otros fabricantes con ventana propia no dependen de esto.

**¿Rehacerlo?** No. El canal entre el motor y la ventana es privado y puede cambiar con cada actualización. La vía pública
obliga a estar dentro de cada programa o a escribir un método de entrada completo, con su diccionario. Un fallo dejaría sin escribir
a quien depende de ello.

## Conclusión

`TextInputHost.exe` debe quedarse. Shellite sustituye lo que dejaba de responder sin Explorer: los emojis y el cambio de
idioma. El teclado táctil, la escritura a mano y los candidatos siguen siendo de Windows.

Queda por comprobar en una sesión real, con esos idiomas y una pantalla táctil, que los tres aparecen sin Explorer.
