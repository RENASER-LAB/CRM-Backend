# Evidencia local de 038 dominio

19 de diciembre de 2026. Rama `codex/dominio-038`, base `27789ce`. Se usó PostgreSQL 18 desechable con el rol de aplicación y `EXIGIR_BD=1`. Los comandos pesados se ejecutaron por turno con `~/.config/renaser-e2e/herramientas/pesado.sh`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` y `CARGO_INCREMENTAL=0`.

| Comando | Salida y alcance |
| --- | --- |
| `cargo check --locked -p crm-api --tests` | 0, comprobación del servicio y sus pruebas. |
| `cargo tree --locked -p crm-api -i tower` | 0, Tower 0.5.3 se reutiliza en la composición del servicio. `Cargo.lock` no cambió. |
| `cargo test --locked -p campanas-domain -p campanas-application -p campanas-outbound -p plataforma --lib` | 0, pasaron 23, 1, 1 y 38 pruebas respectivamente. |
| `cargo test --locked -p crm-api --test campanas dominio_asignado -- --nocapture` | 0, pasó la prueba HTTP con dos empresas. El GET de portada midió 12 viajes a PostgreSQL. |
| `scripts/aceptacion.sh` y `scripts/aceptacion.sh --seguridad` | 0 en ambos, 408 de 408 escenarios con prueba y 306 marcas de seguridad en esta rama. |
| `bash -n scripts/e2e/dominio.sh` y `bash -n scripts/e2e/campanas.sh` | 0 en ambos, sintaxis de los recorridos por HTTP real. |

## Dónde se comprueba

- D1 a D3 en [dos empresas](../../apps/api/tests/campanas/dominios.rs#L378), [aprobación y cambio de dirección](../../apps/api/tests/campanas/dominios.rs#L74) y [edición](../../apps/api/tests/campanas/dominios.rs#L312).
- D4 y D5 en [aislamiento](../../apps/api/tests/campanas/dominios.rs#L209), [configuración](../../platform/src/config/dominios.rs#L71) y [rutas](../../modules/campanas/application/src/use_cases/sitio.rs#L199).
- D6 en [paquete y huellas](../../modules/campanas/outbound/src/paquete.rs#L55) y [permisos de ensayo](../../modules/campanas/domain/src/prueba.rs#L179).
- D7 en [registro, consentimiento e idempotencia](../../apps/api/tests/campanas/dominios.rs#L274).

La prueba de [CSS y tipografías del kit](../../apps/api/tests/campanas/dominios.rs#L565) se ejecuta al integrar el ZIP de la pieza sitio-038. El generador de esta rama aún incrusta sus estilos. El verificador independiente conserva los recorridos completos, incluida la comparación por HTTP real en [dominio.sh](../../scripts/e2e/dominio.sh) y las pruebas de navegador coordinadas con sitio-038.

## Rechazos comprobados

Se retiró un control a la vez en la copia de prueba, se ejecutó el caso con `cargo test --locked` y se restauró el archivo antes del caso siguiente. Las cinco ejecuciones terminaron en 101 por la aserción indicada.

| Caso | Control retirado y resultado |
| --- | --- |
| `-p campanas-outbound --lib recurso_con_huella_fiel` | Una huella ajena llegó a aceptarse en `modules/campanas/outbound/src/paquete.rs:83`. |
| `-p campanas-domain --lib permiso_de_activos` | Se aceptó el permiso vencido en `modules/campanas/domain/src/prueba.rs:198`. |
| `-p campanas-application --lib las_rutas_son_exactas` | Se aceptó una doble barra en `modules/campanas/application/src/use_cases/sitio.rs:211`. |
| `-p plataforma --lib solo_bucle_local_y_asignaciones_unicas` | Una escucha de red fue admitida en `platform/src/config/dominios.rs:77`. |
| `-p crm-api --test campanas dominio_asignado` | El dominio llegó a la API autenticada y obtuvo 200 en lugar de 404 en `apps/api/tests/campanas/dominios.rs:234`. |

Con los controles restaurados, las 63 pruebas unitarias anteriores y `cargo test --locked -p crm-api --test campanas -- --nocapture` terminaron en 0. Pasaron las nueve pruebas de campañas con el tope de 12 viajes por portada. También terminaron en 0 `cargo test --locked -p crm-api --test contrato` (7 pruebas), `cargo test --locked -p architecture-tests` (52 pruebas) y `scripts/verificar.sh --rapido` («todo pasó», modo rápido).
