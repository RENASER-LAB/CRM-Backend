# 020 · Fase 5: eventos, inscripciones y ventas

**Pedido por:** el dueño (vía la sesión «crm backend», 2026-12-16) · **Estado:** especificada (falta aclarar) · Sin código
hasta que el dueño apruebe el plan en un artifact.

## Qué y por qué
El frontend (`../crm-prototipo`) ya tiene Eventos (Gerencia), Pagos con sus pestañas Automáticos, Por evento y Cobranza
(Atención al cliente y Gerencia) y Check-in con QR (Atención al cliente). Todo con datos de prueba que se pierden al
recargar. Esta fase los reemplaza por datos reales, con las tablas del diseño aprobado `docs/bd/modelo.txt`: productos,
eventos, fechas_evento, inscripciones, lista_espera, recordatorios, recordatorio_envios, pedidos, pedido_items,
enlaces_pago, pagos y reembolsos.

## Lo que ya está escrito (fuentes)
- **Diseño aprobado** (`docs/bd/modelo.txt` y `bd.sql`; las líneas exactas están en `plan.md`):
  - montos `numeric(12,2)` ≥ 0 y moneda en producto y pedido;
  - lo calculado no se guarda (total y saldo del pedido, cupos libres, asistencia);
  - separación con `porcentaje_separacion` y `limite_pago`;
  - código de entrada único global («va en el QR») y `llegada_en` = asistió;
  - cupos vacíos = sin límite;
  - lista de espera en orden de llegada, con oferta temporal;
  - recordatorios con plantillas de WhatsApp y su envío por inscripción;
  - pagos «por pasarela o con captura» (`via` niubiz|hotmart|yape|transferencia), con revisión manual (`revisado_por`) y
    sin repetir una operación;
  - reembolsos con motivo y quién los pidió;
  - «pago aprobado confirma la inscripción».
- **Reglas ya probadas en el frontend** (`src/modulos/pagos/reglas.ts`, 7 pruebas):
  - qué cuenta como pagado: lo de la pasarela, más Yape solo si está validado;
  - saldo;
  - estado del pago: pagado, parcial (≥ 50 %, nunca vence), vencido o pendiente;
  - duplicado y monto distinto;
  - etapas de cobranza;
  - check-in:
    - estados «pasa», «debe» (pasa y se cobra ahí) y «ya ingresó»;
    - es idempotente y se puede deshacer;
    - se busca por código, DNI, teléfono o nombre;
  - cupos libres = cupos − Σ(1 + acompañantes) − ofrecidos;
  - se ofrece al más antiguo;
  - el grupo de WhatsApp es para quien pagó todo;
  - evento nuevo con 3 recordatorios.

## Requisitos (por aprobar)
1. Gerencia crea y lista eventos (próximos y realizados) con su producto, fechas, cupos, embudo y recordatorios.
2. Inscripciones con código legible único (`PREFIJO-0001`), acompañantes, fecha límite y llegada; búsqueda en la puerta
   por código, DNI, teléfono o nombre; check-in idempotente y que se puede deshacer.
3. Lista de espera en orden de llegada: ofrecer un cupo al más antiguo, con plazo, solo si hay cupo libre.
4. Pedidos con ítems (precio y descuento del día), enlaces de pago por el total, el saldo o la diferencia, y pagos con su
   revisión manual (validar o rechazar una captura) y sin repetir una operación externa.
5. El pago aprobado confirma la inscripción; el estado del pago, el saldo, los cupos libres y la etapa de cobranza se
   calculan (no se guardan), con las mismas reglas que el frontend.
6. Excepciones de pago: duplicado (devolver uno con un reembolso registrado) y monto distinto (pedir la diferencia).
7. Recordatorios programados por fecha del evento y registro de cada envío.
8. Cada empresa ve solo lo suyo (RLS); permisos por rol; auditoría con la forma común en la misma transacción.
9. Ninguna pasarela, WhatsApp ni cobro real sin el visto bueno del dueño: todo se prueba en local.

## Criterios de éxito
1. `scripts/verificar.sh` en 0 (dominio, casos de uso, integración con PostgreSQL 18 y RLS rota a propósito).
2. `scripts/e2e.sh` en 0 con los flujos de las tres pantallas (crear evento, inscribir, pagar y validar, check-in, lista
   de espera) contra el servicio real, sin servicios externos reales.
3. Las 7 reglas probadas del frontend, portadas con sus mismos casos.
4. Revisión con otro modelo y verificador independiente en «ok».

## Por aclarar con el dueño (ver el artifact del plan)
Las preguntas, con la opción recomendada primero, están en `plan.md` §2.
