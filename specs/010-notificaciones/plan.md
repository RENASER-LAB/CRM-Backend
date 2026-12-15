# Plan: notificaciones por correo

Spec: `spec.md`. Un solo agente, un commit por pieza terminada. Los enlaces a la documentación oficial están en la spec.

## Crates (los cinco hacen algo real)

| Crate | Qué tiene | Depende de |
|---|---|---|
| `notificaciones-api` | `EncolarAviso` y `Aviso`: lo único que otros módulos ven | `kernel`, `thiserror` |
| `notificaciones-domain` | `Correo`, `Asunto`, `Cuerpo`, `NuevoEnvio`, `Envio`, `PoliticaReintentos`, `FalloEnvio`, `Decision` | `kernel`, `thiserror`, `uuid` |
| `notificaciones-application` | redacción del aviso, `ServicioComandosNotificaciones` (encolar), `ServicioCola` (tomar, enviar, registrar), puertos `GuardarEnvio`, `ColaDeEnvios` y `EnviarCorreo` | `api`, `domain`, `kernel` |
| `notificaciones-inbound` | el `Trabajador` de Tokio: bucle, apagado y supervisión | `application`, `tokio`, `tracing` |
| `notificaciones-outbound` | `EnviosPg` (cola en PostgreSQL), `CorreoSmtp` y `ConfigSmtp` (lettre), migración | `application`, `domain`, `plataforma`, `sqlx`, `lettre` |

Sin lado de consultas: este módulo no expone lecturas (nada lee la cola por HTTP). Si luego hay una pantalla de envíos,
va por un puerto `Leer…` como en empresas y usuarios.

## Base de datos

`notificaciones.envios` (migración 0001). `UNIQUE (clave)` da la idempotencia. Índice parcial por `proximo_intento` de los
`pendiente`. Dos políticas de seguridad por fila: `por_empresa` (todo, por `app.empresa_id`, la que usan los pedidos) y
`del_trabajador` (`SELECT` y `UPDATE`, con `app.trabajador = 'notificaciones'`, que solo fija el trabajador; mismo patrón
que `app.usuario_id` en la spec 003). `crm_app`: `SELECT`, `INSERT`, `UPDATE`.

## Orden

1. Spec, plan y tareas.
2. `api` y `domain` con sus pruebas.
3. `application` con sus pruebas y dobles.
4. `outbound` PostgreSQL: migración, `EnviosPg` y pruebas de integración.
5. `outbound` SMTP: `lettre`, `ConfigSmtp`, `CorreoSmtp` y pruebas contra un SMTP de prueba.
6. `inbound`: `Trabajador` supervisado y sus pruebas.
7. Composición: configuración de `plataforma`, decorador de usuarios, `nombre` en la API de empresas, `apps/api`
   (trabajador y apagado), prueba de punta a punta del caso real y tope de viajes.
8. Local y E2E: Mailpit en `compose.yaml`, `scripts/mailpit-prueba.sh`, `scripts/e2e.sh`; regla de arquitectura de `lettre`;
   `PROGRESO.md` y `funcionalidades.json`.
