# 023 · Tareas

**Estado** · En implementación en `feature/spec-023`. El dueño aprobó el plan el 2026-12-17 con la corrección de P13 documentada en `spec.md`.

El agente de publicaciones retoma T1–T12 en el mismo worktree. Quedan pendientes la autorización técnica para reescribir una pieza devuelta (P3-A), la revisión y la verificación independientes.

Cada tarea es una pieza completa (código y pruebas) con **un solo responsable**. Hasta 3 implementadores a la vez, cada uno en su
carpeta de trabajo y con su base de prueba; lo pesado pasa por `pesado.sh`. Las migraciones de cada módulo las escribe una sola
tarea. Un commit por cada función terminada, a nombre del dueño, con el mensaje en español (qué hace, a qué afecta y por qué).
Si una tarea se detiene sin entregar, el agente principal la reasigna.

| # | Pieza | Responsable | Depende de | Termina cuando |
|---|---|---|---|---|
| T0 | Respuestas del dueño a P1-P17 y aprobación del plan (artifact); la spec y el plan se actualizan con lo decidido | dueño + agente principal | — | `spec.md` sin «Por aclarar» abiertas; plan aprobado |
| T1 | Permisos: se suman al final de `kernel::Permiso` (aprobar, programar, reglas); `permisos_iniciales` y la migración de `usuarios` (la siguiente libre, que calca 0007 y 0009); pruebas del catálogo | agente de publicaciones | T0 (P4, P13) | el enum y la tabla no se separan; los roles base tienen lo del plan §7; Atención al cliente, nada; **aviso previo a «crm backend»** |
| T1.1 | Regresión #93 al añadir el permiso de programar a Gerencia | agente de permisos | T1 | La prueba de auditoría compara el rol completo antes y después del fallo. El E2E comprueba los tres permisos de publicaciones retirados. |
| T2 | Canales de conversaciones por `conversaciones_api::ConsultaCanales` y migración `integraciones/0001` | agente de publicaciones | T0 (P13), T1 | integración con RLS y GRANT, sin lectura de secretos por el simulador |
| T3 | `publicaciones-domain`: `Estado` (aprobar, devolver, reabrir), `Nota`, `Revision`, `Destino` y su máquina de estados, `ReglasAprobacion`, `LimitesRed`, `PoliticaDeReintento`, `validar_salida` | agente de publicaciones | T0 | unitarias: cada transición válida y cada inválida, y una prueba por cada falta de `validar_salida`; sin dependencia de infraestructura (ARCH-01) |
| T4 | `publicaciones-application`, **primer commit: solo los puertos** (entrada, escritura, lectura y los tres de red) con sus tipos; después, los casos de uso de aprobar, devolver, fijar y cancelar destinos, reintentar y fijar reglas, con dobles | agente de publicaciones | T3 | casos de uso con dobles: permiso negado con su traza, 404 ajeno, 409 doble decisión, 422 con las faltas, nota vacía; **los puertos se publican antes que lo demás para que T5, T7 y T8 arranquen** |
| T5 | `publicaciones-outbound`, escritura: migraciones `0006_aprobacion.sql` y `0007_destinos.sql`, `DecidirPublicacion` (atómico), destinos, `ColaSalidas` (reclamo con `app.trabajador`), intentos, métricas, reglas, auditoría | agente de publicaciones | T3, T4 (puertos), T2 | integración: RLS entre dos empresas; CHECK, UNIQUE y GRANT; dos aprobaciones a la vez, gana una; dos reclamos a la vez, un solo destino; aprobar es atómico |
| T6 | `publicaciones-outbound`, lectura (CQRS): bandeja, revisiones, destinos, calendario con `choques`, reglas, métricas y `LeerCanales` sobre `conversaciones_api` | agente de publicaciones | T4, T5 (migraciones), T2 | integración de cada vista; `architecture-tests/tests/consultas.rs` en verde; topes de viajes |
| T7 | `red_simulada.rs`: `PublicarEnRed`, `VerificarEnRed` y `MedirEnRed` con ids derivados de la clave, fallos provocados (rechazar, incierta, límite, lenta; «falla N veces»), límites de cada red y métricas deterministas | agente de publicaciones | T4 (puertos) | contrato del simulador probado (mismo resultado al repetir la clave; cada fallo; el tope de TikTok); **prueba de arquitectura: ninguna dirección de Meta ni de TikTok, con su caso negativo** |
| T8 | El publicador: `publicar_siguiente`, `verificar_pendientes` y `medir_pendientes` (reclamo, relectura con empresa fijada, llamada **sin transacción abierta**, guardado del intento y del estado, arriendo vencido → `sin_confirmar`) | agente de publicaciones | T4, T5, T7 | casos de uso con el simulador: rechazo, incierta que salió, incierta que no, tope de intentos, canal desconectado, modo `pausado`, publicación no aprobada, entrega repetida sin duplicar |
| T9 | `publicaciones-inbound`: rutas, DTO y errores del plan §8; `docs/api/openapi.json`; topes de `sentencias.rs`; `aprobar_publicar.rs` (una prueba por `023-R`) | agente de publicaciones | T4, T6 | pruebas HTTP: 200, 401, 403, 404, 409 y 422 de cada ruta; el contrato OpenAPI en verde |
| T10 | Composición: `Config` (`PUBLICAR_*`), `trabajador_salidas.rs` (patrón de publicaciones), `apps/api`, `architecture-tests` (crate nuevo y pruebas del §12) | agente de publicaciones | T2, T8, T9 | el servicio arranca en `simulado`; en `en_vivo` falla con un error claro; pruebas del trabajador (apagado, pánico, error de cola) |
| T11 | Seguridad: RLS y GRANT demostrados fallando, entradas hostiles, tokens en trazas y base, y la prueba de que quitar el permiso a Coordinación la deja sin aprobar | agente de publicaciones | T9 | cada regla de seguridad tiene su prueba que falla sin la regla |
| T12 | E2E: sección «Aprobar y publicar» en `scripts/e2e.sh` (recorrido completo, fallida, incierta con verificación, entrega repetida y el escaneo de ZAP sin 500); `PROGRESO.md` y `funcionalidades.json` | agente de publicaciones | T10, T11 | `scripts/verificar.sh` en 0 y `scripts/e2e.sh` en 0 **sin red real**; revisor y verificador en «ok» |
| T12.1 | Regresión #100 de los topes al aprobar en varias redes | agente de permisos | T12 | Las piezas se identifican por pedido, el flyer incompatible recibe 422 y la imagen apta sale en las tres redes simuladas. |

Orden: T0 → T1 → (T2, T3) en paralelo → T4 (puertos primero) → (T5, T6, T7) en paralelo → T8 → T9 → T10 → T11 → T12 → revisor → verificador → PR.

## Qué bloquea cada pregunta
| Pregunta | Qué tareas cambian si se elige otra opción |
|---|---|
| P1 salida directa | T3 (`motivo_de_aprobacion`), T4 (quién puede dejar salir), T9 |
| P2 quién fija destinos | T4, T9 (rutas de destinos y de aprobar) |
| P3 devolver | T3 (`reabrir`), y un cambio chico en `entrega.rs` y el pedido de 012 (lo hace T4, aviso al dueño de 012) |
| P4 permisos | T1 |
| P5 autoaprobación | T4 |
| P6 horarios | T3 (`validar_salida`), T5 si hay tabla de ventanas |
| P7 reintentos | T3 (`PoliticaDeReintento`), T8 |
| P8 estados del destino | T5 (migración 0007), T3, T6 |
| P9 simulador | T7 (con B hay un servidor y un cliente HTTP: T7 crece y R13 se rediscute) |
| P10 y P11 ubicaciones y TikTok | T3 (`LimitesRed`, ubicaciones válidas), T7 |
| P12 métricas | T7, T8 (`medir_pendientes`) |
| P13 canales | T2 y T1 (si B, T2 desaparece y sus tablas pasan a T5; si C, T2 no lleva rutas) |
| P14 metas | T5, T6 y T9 solo si B |
| P15 avisos | T10 y un cambio compartido en `notificaciones-api` (aviso a «crm backend») solo si B |
| P16 revisar todo | T3, T5 (migración 0006) |
| P17 aprobador suspendido | T8 |

## Coordinación con la sesión «crm backend»
Antes de tocar un archivo compartido se le avisa qué y por qué (plan §13). Antes de cada commit se corre
`specs/012-agente-publicaciones/compartido.sh`; si sale en 1, se avisa primero. Esa lista de excepciones hoy deja pasar
`modules/(ia|publicaciones|archivos)/api/`: T2 usa la API pública existente de conversaciones. En esta spec, lo compartido es: `shared/kernel`
(permisos e ids), `modules/usuarios` (migración y permisos iniciales), `platform/src/config.rs`, `apps/api/`, `Cargo.toml` y
`Cargo.lock`, `architecture-tests/`, `docs/api/openapi.json`, `scripts/e2e.sh`, `funcionalidades.json`, `PROGRESO.md` y `AGENTS.md`.

**Commits con varios agentes en una carpeta (incidente I-002):** nunca `git commit` a secas. Siempre
`specs/012-agente-publicaciones/commit.sh [--avisado] -m "<mensaje>" -- <rutas>`: usa un índice propio. Las URL de las bases de prueba
van en variables de entorno, nunca en un archivo compartido del scratchpad.

## Cuando termine
Se abre el PR (rama `feature/spec-023`) con: qué se hizo, qué afecta, la evidencia (`verificar.sh`,
`e2e.sh`) y los archivos compartidos que toca; se corre `scripts/antes-de-fusionar.sh <PR>`. Solo el dueño aprueba y fusiona. **Las cuentas
reales de Meta y TikTok y sus adaptadores van en otra spec, con aprobación del dueño y con la documentación oficial de cada API enlazada.**
