# Controles del implementador de la 037

El 19 de diciembre de 2026 en `codex/disenos-guardados`, base `27789ce`, se usó PostgreSQL 18 desechable con los dos roles de `scripts/bd-prueba.sh`. Las compilaciones y pruebas pasaron por `~/.config/renaser-e2e/herramientas/pesado.sh` con `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`. Se exigió acceso a la base mediante `EXIGIR_BD=1`.

| Comando o referencia | Resultado local |
| --- | --- |
| `cargo build --locked -p crm-api` | Salida 0 en `fda352e`. SHA-256 del binario para Maestro `b4fbaca4fac9bc53cfe7d0ec50aca492ebb6f91c99893b95164eae218da8c4da`. El cambio posterior `ff1a356` solo amplía pruebas. |
| `cargo test --locked -p crm-api --test campanas --test campanas_seguridad --test contrato -- --nocapture` | Salida 0. Ocho de campañas, nueve de seguridad y siete de contrato. |
| `cargo test --locked -p crm-api --test campanas generador_local -- --nocapture` | Salida 0 al repetir con comprobación de bytes y titular. Antes de corregir la reutilización de la aprobación, la prueba falló con paso 6 en lugar de 5. |
| `cargo test --locked -p architecture-tests` | Salida 0. Pasaron 52 pruebas, incluida la de ciclos de la 024. |
| `scripts/verificar.sh --rapido` | Salida 0. El manifiesto avisa de dos dependencias de workspace sin uso y cargo deny de una excepción de aviso que ya no coincide. |
| `apps/api/tests/campanas_seguridad.rs:485` | Unicidad, inmutabilidad, aislamiento de empresa y privilegios del rol de aplicación. |
| `apps/api/tests/campanas/disenos.rs:13` y `:108` | Dos capturas simultáneas, nombre, permisos, descarga exacta y conflicto al cambiar la edición con la misma versión. |
| `apps/api/tests/campanas/disenos.rs:130` | La recuperación de la misma página aprobada mantiene los bytes públicos, sube una vez la versión, exige revisar y después exige aprobar. |
| `apps/api/tests/campanas/disenos.rs:210` y `:221` | Foto con permiso vencido y otra campaña del mismo nombre con página subida a mano. |
| `apps/api/tests/campanas/disenos.rs:289`, `:322` y `:334` | Auditoría sin textos del formulario, fecha pasada bajo el mismo identificador y revisión inválida al cambiar el titular. |

## Viajes a PostgreSQL

Los topes de `apps/api/tests/campanas/disenos.rs:130` incluyen las transacciones de autenticación con la cuenta ya enlazada, el trabajador parado y la selección del ensayo. Las escrituras vuelven a consultar el material al generador. Las lecturas se comprueban sin escrituras de negocio.

| Operación | Tope medido |
| --- | ---: |
| Listar diseños | 27 |
| Guardar con fotos | 78 |
| Descargar HTML o ZIP | 31 |
| Recuperar el diseño inicial con ponente | 76 |

Quedan a cargo de la revisión y la verificación independientes el contraste de las ramas integradas, el recorrido de Maestro, la verificación completa y el E2E. Los límites específicos de los borradores antiguos se detallan en [el contrato](contrato.md).

## Segunda pasada tras la revisión independiente

La prueba en `apps/api/tests/campanas/disenos.rs:351` reveló que el archivo seguía siendo el mismo al recuperar un diseño y se aceptaba una revisión tardía. Antes del cambio, el recorrido `generador_local` devolvió 101 en la aserción de la línea 388. La escritura toma el candado de campaña y compara la versión observada al revisar y al aprobar en `modules/campanas/outbound/src/escritura.rs:531` y `:570`. Si la revisión terminó primero, la nueva elección la invalida. Si la elección terminó primero, la revisión antigua se rechaza.

Los controles de `modules/campanas/application/src/use_cases/comandos.rs:753` y `:793` vuelven a contrastar el material de la generación con los datos actuales. La prueba cambia por separado el permiso del ponente, el precio y la hora de la sesión antes de revisar y antes de aprobar. Comprueba seis conflictos y que cada paso funciona al restaurar los datos.

En `f91b20c` se repitió `cargo test --locked -p crm-api --test campanas --test campanas_seguridad --test contrato -- --nocapture` con salida 0. Pasaron las 24 pruebas.

También devolvieron 0 `cargo build --locked -p crm-api` y `scripts/verificar.sh --rapido`. El binario de esta segunda pasada tiene SHA-256 `4c66bd45741a1661054c5e21a37ec09cf9c8cb11784e6ea781f5c7192e406342`.
