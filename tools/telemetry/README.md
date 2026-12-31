# Estadísticas opcionales de Shellite

La opción aparece en la bienvenida y en Ajustes → Privacidad cuando la compilación incluye un servidor. Las instalaciones existentes conservan el valor desactivado. No depende de la búsqueda de actualizaciones.

## Qué se comparte

Al activar las estadísticas, el cliente genera un identificador aleatorio por perfil local. En cada informe se incluyen el identificador, la versión y tres preferencias (sustitución de barra, widgets y diálogos de archivos). Las preferencias no demuestran uso. El servicio calcula un hash del identificador y guarda como máximo una fila por día UTC y perfil. Son datos seudónimos. Cloudflare procesa la IP para atender la conexión. El código de la aplicación no la guarda en la base de datos.

Hay dos opciones adicionales independientes entre sí.

- Rendimiento. CPU acumulada de shellite.exe desde el arranque en milésimas de núcleo, memoria privada del proceso en MiB y si Windows tiene una compilación 22000 o posterior. No representa toda la shell ni mide el reposo.
- Fallos. Solo un booleano según la fecha de modificación de crash.txt desde el intento previo. No se lee su contenido. Se omite en el primer informe. No detecta todos los cierres.

El cliente espera un minuto, respeta 24 horas desde el último intento incluso tras reinicios y no reintenta inmediatamente si falla. No hay un servicio residente adicional. Al desactivar, se intenta borrar el historial remoto una vez y se elimina la clave local de statistics.json. Si no hay conexión, queda la limpieza diaria de filas de 90 días o más. El borrado no es instantáneo si fallan la red, las cuotas o la tarea programada. Las copias de recuperación del proveedor pueden tener otro plazo.

## Prueba local sin cuenta ni despliegue

Desde tools/telemetry con Node 24, ejecutar `node --test test.mjs` y `node dashboard.mjs --demo`. Abrir demo.html. Los datos se generan en memoria. Para probar la compilación con opciones visibles usar SHELLITE_STATS_HOST=localhost únicamente en las pruebas, sin activar envíos en la sesión habitual.

## Despliegue opcional

Usar exclusivamente una cuenta con Workers Free verificado, sin complementos de pago. Si no se puede comprobar el plan, mantener el servicio desactivado. No hay alta ni cambio de plan automático. Consultar [cuotas D1](https://developers.cloudflare.com/d1/platform/pricing/) y [Workers](https://developers.cloudflare.com/workers/platform/limits/). Las escrituras de índices, la limpieza y las consultas consumen cuota. Al agotarse se perderán informes. Las peticiones públicas pueden falsificarse, por lo que las cifras son orientativas.

1. Autenticar Wrangler 4 y comprobar la cuenta. Crear la base con `npx wrangler@4 d1 create shellite-statistics` y sustituir el marcador database_id en wrangler.toml.
2. Ejecutar `npx wrangler@4 d1 execute shellite-statistics --remote --file schema.sql` y `npx wrangler@4 deploy`. Verificar recepción, retirada y cron con datos de prueba antes de publicar.
3. Definir la variable de repositorio SHELLITE_STATS_HOST con solo el nombre DNS del Worker, sin protocolo ni ruta. Si falta o está vacía, la versión no ofrece telemetría.
4. Generar el panel privado desde una terminal autenticada con `npx wrangler@4 d1 execute shellite-statistics --remote --command "$(cat summary.sql)" --json | node dashboard.mjs`. Abrir panel.html localmente. El Worker no ofrece ninguna ruta pública de lectura.

El panel mide perfiles participantes con señal, no personas ni instalaciones totales. No conoce rechazos ni desinstalaciones. Un perfil inactivo 90 días puede volver a contar como nuevo. La retención usa el día UTC exacto y puede infravalorar el retorno. Los cambios de versión incluyen retrocesos. No publicar los archivos HTML con datos reales.
