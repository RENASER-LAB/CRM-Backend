# Evidencia local del 19 de diciembre de 2026

Rama `feature/b4-revision`, base `27789ce`. La prueba del último código de la pieza incluye `18ddcff`. [Guía de reproducción](quickstart.md) y [script](probar.sh). Se usaron `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` y `CARGO_INCREMENTAL=0`. Las pruebas de módulos, la integración y la verificación rápida se ejecutaron en serie con `~/.config/renaser-e2e/herramientas/pesado.sh`.

| Comprobación | Resultado observado |
| --- | --- |
| `scripts/aceptacion.sh` y `scripts/aceptacion.sh --seguridad` | 413 de 413 escenarios marcados y 310 pruebas de seguridad marcadas. Estos recuentos corresponden a la rama. |
| `cargo test --locked -p generador-domain -p generador-application -p generador-outbound -p campanas-outbound` | Salida 0. Pasaron 4 del dominio, 2 de aplicación, 17 del adaptador del generador y 3 de campañas. |
| `cargo test --locked -p crm-api --test campanas generador_local` | Salida 0. Una prueba pasó en 6,05 s con PostgreSQL 18 desechable y `EXIGIR_BD=1`. Siete pruebas fuera del filtro. |
| `scripts/verificar.sh --rapido` | Salida 0. `advisories ok, bans ok, licenses ok, sources ok`. Permanecen avisos de dependencias de manifiesto sin uso y una excepción de `deny.toml` para un aviso que no apareció. |
| Muestras del [contrato](contrato.md) | Se leyeron los dos bloques con `json.loads`. Rondas `r1` y `r2` con dos vistas cada una. |

## Recorridos y fallos ejercitados

- El HTML de prueba altera datos del evento, consentimiento, kit, accesibilidad, ruta, peso y relleno. Los cambios bloquean la entrega. Un selector del editor sin destino solo avisa. Ver `modules/generador/outbound/src/revision/html.rs:160` y `modules/generador/domain/src/revision/mod.rs:218`.
- En `modules/generador/outbound/src/revision/registro.rs:340` y `:363` se contrastan los identificadores de dos parciales tras corregir el teléfono, el reintento tras 409 y el envío final aceptado. Se rechaza reutilizar el primer identificador o responder con el teléfono anterior.
- `apps/api/tests/campanas.rs:1233` comprueba autorización, molde y capturas, cambios concurrentes, cancelación, reversión de permisos y archivo privado. El pedido de cambios con molde midió primero 88 viajes a PostgreSQL frente al tope de 84. Unificar la lectura de medios y ponentes permitió pasar sin aumentar el límite. Si el molde autorizado no devuelve capturas, se entrega con aviso y sin sustituirlo por una comparación de parecido.
- El juez de ensayo comprueba uniformidad de píxeles y medidas del navegador, entre ellas secciones vacías, superposiciones y animaciones rotas. Las correcciones se limitan a dos y se conserva la última versión válida. El diseñador de ensayo prueba corte y espera sin usar otra conexión. Ver `modules/generador/outbound/src/revision/ronda.rs:182`, `modules/generador/application/src/revision.rs:112` y `modules/generador/application/src/diseno.rs:64`.
- El MP4 de ensayo tiene una pista de audio y 1080p. FFmpeg produjo el video ligero sin sonido, su aviso y un póster de 1280 × 720. La prueba también simula conversor ausente y archivo ilegible. Las capturas privadas y rutas manipuladas no se sirven. Ver `modules/generador/outbound/src/videos.rs:206`, `modules/generador/outbound/src/kit/pruebas.rs:165` y `modules/campanas/outbound/src/paquete.rs:58`.
- La comparación rechaza un tramo ausente y un cambio de color en las dos vistas. Ver `modules/generador/outbound/src/revision/paridad.rs:117` y `:139`. Los PNG de estas pruebas se generaron en memoria.

## Pendiente de integración

Las pruebas usan un doble HTTP para el navegador y simuladores del diseñador y juez, sin proveedor de IA. Las tres referencias del ensayo PostgreSQL son datos de prueba. No acreditan capturas reales de escritorio de la marca. Falta la comprobación con el navegador de 036, la comparación visual de todos los estados del ejemplo original, las decisiones fechadas de Ricardo, la revisión final independiente, la verificación completa y E2E. Ni la entrada única ni el consentimiento de 031 autorizan otras diferencias.

## Integración del 19 de diciembre de 2026

El apartado pendiente anterior describe la entrega inicial de la pieza. La comprobación conjunta, los resultados de los ensayos con Chromium y Maestro, el intento rechazado y la verificación independiente están en el [pedido de cambios de B4](pedido-de-cambios.md). La aceptación visual corresponde a Ricardo.
