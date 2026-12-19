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

El ensayo del editor comprueba el CSS del borrador, la huella pública sin cambios y la retirada de las reglas. El render en dos pantallas y los avisos de destino dependen de 033. La copia usa el guardado normal de preguntas y comprueba identificadores y consentimiento en un borrador. Falta comprobar en conjunto el historial con respuestas previas. Los reintentos concurrentes ejercitan la recuperación del recurso existente, sin provocar una caída real entre módulos. Quedan la revisión independiente, la verificación completa, el E2E y la aprobación visual de Ricardo.
