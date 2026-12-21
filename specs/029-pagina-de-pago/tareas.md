# 029 · Tareas

Arrancan sobre la fase 5 (`origin/feature/fase-5-cierre`, o `main` cuando entre). Un responsable por tarea. Solo las tablas del
diseño, más las 2 columnas aprobadas en `integraciones`. Nada de pasarela ni dinero real sin el visto bueno del dueño.

| # | Pieza | Termina cuando |
|---|---|---|
| T1 | Migración de ventas: `via` y `integraciones.proveedor` ampliados; las 2 columnas de `integraciones` (si la 024 todavía no crea la tabla, la crea esta con la forma del diseño); código opaco del enlace en `enlaces_pago.id_externo` | pruebas con PostgreSQL, RLS rota a propósito |
| T2 | Dominio y casos de uso: medios de una marca, enlace a la página, captura desde la página pública, puerto `Pasarela` (sin adaptadores reales) | unitarias con cada regla y su caso que falla |
| T3 | Rutas: `GET /v1/pagar/{codigo}` y `POST /v1/pagar/{codigo}/captura` públicas, con tope y código que no se adivina; ajustes de cobro por marca con sesión; OpenAPI y `sentencias.rs` | pruebas HTTP con 401, 403 y 404; abuso público |
| T4 | E2E B1: inscribir, generar el enlace, abrir la página, subir la captura, validar y ver la inscripción confirmada | `e2e.sh` en 0 |
| T5 | B2: adaptador de Niubiz contra un Niubiz falso (tarjeta, Yape con código y CIP) | después de B1, con su propio PR |
Después: revisor, verificador, `verificar.sh` y `e2e.sh` en 0, y PR.

## Avance
- **T2, hecho el 2026-12-20** (commits 5ccdea9b y 1d7204e7): datos de cobro, código y estado de la página en el dominio; ver la página y
  subir la captura en `ServicioPaginaDePago`. Las pruebas de seguridad se vieron fallar al quitar el bloqueo de una sola captura en
  revisión, el rechazo de la empresa suspendida y el del medio no ofrecido.
- **T2, falta:** crear el enlace a la página (código, dirección y límite de pago). Necesita guardar `id_externo` y preguntar el límite a
  eventos, que está cambiando en `feature/integracion-landings`: se hace al unir esa rama, junto con T1 y T3.
- **El puerto `Pasarela` pasa de T2 a T5:** se define con la documentación oficial de Niubiz delante; hacerlo antes sería inventar su forma.
