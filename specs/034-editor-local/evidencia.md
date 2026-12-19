# Evidencia local de la 034

19 de diciembre de 2026 · Rama `feature/b4-editor` · Base `27789ce`. Pruebas focalizadas hasta `cf915a7`, anteriores a integrar 033 y 035. Se usó `pesado.sh`, perfiles de desarrollo y pruebas sin depuración, compilación incremental desactivada, PostgreSQL 18 desechable y `EXIGIR_BD=1`. El simulador genera tarjetas PNG de prueba con FFmpeg. No llama a un modelo ni usa retratos reales.

## Comprobaciones del implementador

| Comando | Salida |
| --- | --- |
| `cargo test --locked -p generador-domain -p generador-application -p architecture-tests` | 56 pruebas pasaron, código 0. |
| `cargo test --locked -p crm-api --test campanas_seguridad fotos_de_campana` | 1 pasó, código 0. La restricción conserva el solicitante y excluye las láminas. |
| `cargo test --locked -p crm-api --test campanas generador_local -- --nocapture` | 1 pasó, código 0. Incluye las llamadas del editor en `apps/api/tests/campanas.rs:1233`, la revocación durante la espera en la línea 1409 y la devolución del mismo recurso ante dos aprobaciones concurrentes. |
| `cargo test --locked -p crm-api --test contrato` | 7 pasaron, código 0. |
| `scripts/aceptacion.sh` y `scripts/aceptacion.sh --seguridad` | 409 de 409 escenarios con prueba y 307 pruebas de seguridad marcadas, ambos en 0. |
| `scripts/verificar.sh --rapido` | Código 0. Formato, compilación, Clippy, auditoría y licencias pasaron. Cargo informó dependencias sin uso y cargo-deny señaló una excepción previa de RustSec que no coincide. |
| `bash -n scripts/e2e/editor_local.sh` y `bash -n scripts/e2e/campanas.sh` | Sintaxis válida, ambos en 0. La ejecución real queda para el verificador. |

Se reutiliza el registro de consultas del generador con el trabajador detenido. En `apps/api/tests/campanas/editor_local.rs:297`, GET ajustes midió 27 viajes y PUT 21. POST proponer midió 18, copiar 67, fotos 80 y aprobar 82. Se fijaron esos topes. La prueba confirmó que las operaciones de la 031 respetan sus topes previos.

## Pruebas de seguridad con fallos inducidos

Se retiró una protección por vez en esta copia o su base de prueba. Cada prueba terminó en 101 por la aserción indicada. Se restauraron los archivos y la restricción, y las mismas pruebas terminaron en 0 en los comandos anteriores.

| Cambio deliberado | Prueba y observación |
| --- | --- |
| Permitir la función CSS `URL` | `modules/generador/domain/src/ajustes.rs:225` aceptó `URL(a)`. |
| Desactivar el filtro de información sensible | `modules/generador/application/src/cuestionario.rs:143` obtuvo cero avisos en lugar de uno. |
| Retirar `ia_trabajos_destino` de la base desechable | `apps/api/tests/campanas_seguridad.rs:484` insertó una imagen sin solicitante. Se revirtió la transacción y se repuso la restricción de 0007. |
| Autorizar PUT con permiso de lectura | `apps/api/tests/campanas/editor_local.rs:5` obtuvo 200 en lugar de 403. |
| Omitir pertenencia del archivo al trabajo | `apps/api/tests/campanas/editor_local.rs:38` obtuvo 500 en lugar de 404. |
| Autorizar propuestas con permiso de lectura | `apps/api/tests/campanas/editor_local.rs:182` obtuvo 200 en lugar de 403. |

## Pendiente de integración y revisión

El ensayo del editor comprueba el CSS del borrador, la huella pública sin cambios y la retirada de las reglas. El render en dos pantallas y los avisos de destino dependen de 033. La copia usa el guardado normal de preguntas. El historial tras dos copias en una campaña publicada se comprobó en la segunda ronda. Los reintentos concurrentes ejercitan la recuperación del recurso existente, sin provocar una caída real entre módulos. Quedan la revisión independiente, la verificación completa, el E2E y la aprobación visual de Ricardo.

## Segunda ronda de revisión

Tras los hallazgos del revisor se repitieron las comprobaciones sobre los cambios de `72813c2`, `86c0135`, `0a1abcf` y `4104c16`. Se usó una base nueva de PostgreSQL 18 y el mismo perfil de compilación local.

| Prueba | Fallo observado antes de aplicar o restaurar el control |
| --- | --- |
| `cargo test --locked -p generador-application revocar_antes_de_simular` | Al retirar la comprobación previa se simuló una imagen en lugar de cero. Código 101. La prueba de `modules/generador/application/src/fotos.rs:104` comprueba cinco momentos de revocación en un lote de dos imágenes. |
| `cargo test --locked -p crm-api --test campanas la_campana_recorre -- --nocapture` | La respuesta «No» se calificó como `(true, 0)` en vez de `(false, 0)`. Código 101. En `apps/api/tests/campanas/editor_local.rs:357` se hacen dos copias sin volver a publicar, se comprueba el umbral anterior, el contenido público y la revisión obsoleta, y se rechazan preguntas mezcladas. |
| `cargo test --locked -p generador-application el_filtro_se_aplica` | Se obtuvieron cero avisos por alergias en lugar de uno. Código 101. La prueba de `modules/generador/application/src/cuestionario.rs:172` acepta las tarjetas de presentación y bloquea datos de crédito y débito. |

Con los controles restaurados, `cargo test --locked -p generador-application -p generador-domain -p campanas-domain -p campanas-application -p architecture-tests` pasó 81 pruebas. `cargo test --locked -p crm-api --test campanas -- --nocapture` pasó las 8 pruebas con los mismos topes de la primera ronda. `cargo test --locked -p crm-api --test contrato` pasó 7 pruebas. Los tres comandos terminaron en 0. La hoja del editor se identifica con `data-rn-ajustes` para la comprobación de destinos de 033 y 036.

La segunda ejecución de `scripts/verificar.sh --rapido` terminó en 0 con los mismos avisos previos. No se ejecutó aún la verificación completa ni el recorrido E2E.

## Tercera revisión

La decisión de Ricardo para la transición reemplaza el rechazo por falta de historial de la revisión anterior. Los envíos completos sin regla comprobable quedan pendientes de revisión manual. Los identificadores incompatibles registrados siguen siendo inválidos.

Pruebas locales de la rama `feature/b4-editor` hasta `d2320e2`, con las mismas condiciones y otra base desechable. El catálogo reproduce el rechazo de datos de salud, religión, cuenta e IBAN y conserva las tarjetas de presentación en [cuestionario.rs](../../modules/generador/application/src/cuestionario.rs#L168). La primera ejecución de `cargo test --locked -p generador-application el_filtro_se_aplica` falló en 101 por devolver cero avisos ante diabetes. El mismo comando pasó en 0 con el catálogo.

[La transición HTTP](../../apps/api/tests/campanas/editor_local.rs#L442) prepara una retirada anterior a la auditoría sobre el ZIP del generador y cambia el filtro activo. El primer registro conserva la descalificación anterior y el puntaje cero. Alterar el comentario del ZIP o retirar el archivo deja una única inscripción completa con las tres respuestas y ambos resultados nulos aun tras el reintento. La calificación y el puntaje enviados por el navegador no se aplican. `cargo test --locked -p crm-api --test campanas generador_local -- --nocapture` terminó en 0 y conservó los topes medidos.

El [lector del paquete](../../modules/campanas/outbound/src/historial.rs#L158) comprueba la huella del registro de Archivos, el informe interno, la campaña y las preguntas. La [lectura de la huella](../../modules/archivos/application/tests/casos.rs#L391) rechaza un identificador de otra empresa. `cargo test --locked -p campanas-outbound --lib regla_solo` y `cargo test --locked -p archivos-application -p architecture-tests` terminaron en 0.

El commit `4ebd727` contiene la adaptación local de `Cargo.lock`. `cargo tree --offline -p campanas-outbound -i scraper` informó 0.29.0. Cada una de las 24 dependencias añadidas coincide en versión y suma de comprobación con `460356e`. En la integración se conservan las excepciones aprobadas de `5c9c134` y el árbol completo de 033 y 035.

Al retirar de una en una las comprobaciones de empresa, código y huella, los tres comandos siguientes fallaron en 101.

- `cargo test --locked -p archivos-application --test casos leer_con_huella` en `modules/archivos/application/tests/casos.rs:403`.
- `cargo test --locked -p campanas-outbound --lib regla_solo` en `modules/campanas/outbound/src/historial.rs:213`, al aceptar un código incorrecto.
- `cargo test --locked -p crm-api --test campanas generador_local` en `apps/api/tests/campanas/editor_local.rs:507`, al devolver 404 en vez de conservar el envío sin calificar al alterar el ZIP.

Con los controles restaurados pasaron en 0 la prueba de paquete, las 97 pruebas de `cargo test --locked -p archivos-application -p architecture-tests -p generador-application -p campanas-domain -p campanas-application`, las 8 de `cargo test --locked -p crm-api --test campanas -- --nocapture`, las 7 de `cargo test --locked -p crm-api --test contrato` y `scripts/verificar.sh --rapido`.

## Cuarta revisión

Al retirar la comparación con la decisión inicial, `cargo test --locked -p captacion-application --test receptor reintento_con_regla` devolvió 101 con `RegistroNuevo` en `receptor.rs:596`. Si se permite Sí o No como etiqueta, `cargo test --locked -p generador-application` falló en 101 en `cuestionario.rs:188` por faltar el aviso. Restauradas las dos correcciones pasaron las 26 pruebas de `cargo test --locked -p generador-application -p captacion-application`. También terminaron en 0 las 8 de `cargo test --locked -p crm-api --test campanas -- --nocapture` y la verificación rápida. La prueba HTTP cambia la disponibilidad del paquete entre dos intentos con un mismo UUID.

## Revisión manual en el sitio

Antes del cambio, `cargo test --locked -p crm-api --test campanas generador_local` salió en 101 al recibir `recibido` en vez de `revision` en `apps/api/tests/campanas/editor_local.rs:518`. Tras el cambio, el receptor distingue el completo manual en `modules/captacion/application/src/registro.rs:422`. El adaptador lo comunica en `modules/captacion/inbound/src/lib.rs:192`. La prueba de `apps/api/tests/campanas/editor_local.rs:522` verifica el cuerpo exacto con un teléfono nuevo y uno existente, tanto en la primera entrega como al reintentarla. Pasaron en 0 las 24 pruebas de `cargo test --locked -p captacion-application`, las 8 de campañas y 7 de contrato de `cargo test --locked -p crm-api --test campanas --test contrato` y `scripts/verificar.sh --rapido`. El agente principal integra el mensaje del sitio nativo y coordina la revisión y las verificaciones completas.
