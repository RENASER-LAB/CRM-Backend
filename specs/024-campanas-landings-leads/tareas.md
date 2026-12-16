# 024 · Tareas

Arrancan cuando el dueño apruebe el plan y conteste las preguntas bloqueantes de `spec.md` (1, 2, 3, 5, 12 y 13) y, si la
pregunta 1 es (a), cuando `ventas` y `eventos` (spec 020) estén en `main`. Cada tarea es una pieza completa (código y
pruebas) con un solo responsable. Hasta 3 implementadores a la vez, cada uno en su carpeta de trabajo y con su base de
prueba; lo pesado, uno a la vez con `pesado.sh`. Las migraciones de cada módulo las escribe una sola tarea. Los commits se
hacen con índice propio y solo con archivos (lección de los incidentes I-002 e I-003 de la spec 012), uno por función
terminada.

| # | Pieza | Responsable | Depende de | Termina cuando |
|---|---|---|---|---|
| T0 | Esqueletos de `anuncios`, `campanas`, `webhooks` y `captacion` en el workspace; `hmac`, `sha2` y `hex` directos (si se aprueban); ids y permisos al final de `kernel::Permiso`; `config` (App Secret, verify token, URL base de Meta, orígenes, topes); `get_json` en `cliente_http`; contratos de las cuatro `*-api`; avisos a la sesión «crm backend» | agente principal | aprobación | `verificar.sh --rapido` en 0 y las migraciones de permisos de `usuarios` pedidas |
| T1 | `anuncios`: dominio (cuenta, estado, referencia al secreto), migración (`integraciones`, `cuentas_anuncios`, `cuentas_externas`), repos, casos de uso y `anuncios-api` (conectada, ubicar empresa, token) | implementador A | T0 | unitarias, integración con RLS rota a propósito y `crm_app` sin `DELETE` salvo el índice |
| T2 | `campanas`: dominio (campaña, pasos en orden, qué falta para publicar, código, preguntas), migración (seis tablas), repos, casos de uso, `codigos_publicos` y `campanas-api` (`nombres`, `landing_publica`, formularios de Meta) | implementador B | T0, T1 (solo `anuncios-api`) | unitarias con los casos del frontend, integración con RLS, orden de pasos con dos pedidos a la vez |
| T3 | `webhooks`: dominio (firma, aviso, id externo), migración, receptor idempotente, trabajador supervisado con reintentos, purga y `webhooks-api` (`ProcesadorDeAvisos`) | implementador C | T0, aprobación de la pregunta 2 | firma ausente, mala y alterada fallan; cinco avisos iguales a la vez dejan una fila; reintento con espera creciente |
| T4 | **De la sesión «crm backend»:** `seguimiento-api::RegistrarLeadDeAnuncio` y `ResumenDeLeadsPorCampana`, claves foráneas de `campana_id`, `canal_id` y `pregunta_id`, nombre de la campaña en bandeja y ficha; `contactos-api::RegistrarConsentimiento` y `BuscarOCrearContactoPorWhatsapp` (si se aprueban) | sesión «crm backend» | T0 (contratos) | A9 a A11 y A24 pasan en seguimiento; hasta entonces `captacion` usa un doble del puerto |
| T5 | `captacion`: landing pública y registro, anti-spam, procesador de `leadgen` y de WhatsApp (leyendo antes la referencia oficial de Meta), atribución y consentimiento | implementador A | T1, T2, T3, T4 (o su doble) | A7 a A24 con Graph API falsa; seguridad demostrada fallando |
| T6 | Rutas con sesión de campañas y cuentas, rutas públicas fuera de `exigir_sesion`, composición en `apps/api` (trabajador y migraciones en orden), OpenAPI, `sentencias.rs`, `architecture-tests` (`MODULOS_CQRS`, ciclos) | implementador B | T2, T5 | pruebas HTTP con 401, 403 y 404; contrato al día; topes medidos |
| T7 | Servicio falso de Meta (`servicios_falsos`) y sección «Campañas y leads» de `scripts/e2e.sh` | agente principal | T6 | `e2e.sh` en 0 sin red externa y sin secretos reales en el registro |
| T8 | `PROGRESO.md`, `funcionalidades.json` (F24), fila en la tabla «Piezas que ya existen» de `AGENTS.md`, rama al día con `main` | agente principal | T7 | `verificar.sh` y `e2e.sh` en 0 |

Después: revisor (otro modelo que el implementador), verificador independiente, registros y PR con los archivos compartidos
que toca (se avisa por mensaje: número, rama base y archivos).

**Si el dueño elige otra opción:** pregunta 1 (b) quita la espera de `ventas` y `eventos` y agrega una migración posterior de
claves foráneas (la escribe quien lleve spec 020); pregunta 13 (b) deja el procesador de WhatsApp fuera de T5 y agrega la ruta
del bot; pregunta 19 (b) o (c) une T1 con T2 o T3 con T5.
