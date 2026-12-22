# 020 · Fase 5: eventos, inscripciones y ventas

**Pedido por:** el dueño (vía la sesión «crm backend», 2026-12-16) · **Estado:** aclarada · Sin código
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

## Aclarado (respuestas del dueño, 2026-12-16)
1. **Cobro manual primero:** Yape y transferencia con captura que valida Atención al cliente; el enlace de pago se registra
   a mano. La pasarela (Niubiz u otra) va en una spec aparte, con su visto bueno.
2. **Manda el diseño aprobado:** producto + evento + fechas_evento (moneda PEN o USD); la API también da la vista simple
   que usa hoy el frontend.
3. **Recordatorios:** se programan y se registra cada envío; el envío real lo hace el módulo de chats cuando exista, sin
   WhatsApp real hasta su visto bueno.
4. **Permisos iniciales:** Gerencia crea y edita eventos y productos; Atención al cliente inscribe, valida o rechaza pagos,
   hace check-in y ofrece cupos; Administrador todo eso; un reembolso lo registra Atención al cliente y lo aprueba
   Gerencia o Administrador. Ajustables por el Administrador (permisos de la fase 2).
5. **Dos módulos:** `ventas` (productos, pedidos, ítems, enlaces, pagos, reembolsos) y `eventos` (eventos, fechas,
   inscripciones, lista de espera, recordatorios y sus envíos).
6. **Lista de espera:** la oferta de un cupo dura **12 horas**; si no paga, vence y se ofrece al siguiente.
7. **Estados:** pedido abierto → confirmado (pagó la separación) → anulado; pago por revisar → aprobado | rechazado;
   inscripción registrada → confirmada (primer pago aprobado, o al instante si es gratis) → cancelada. Parcial, vencido y
   cobrado se calculan, no se guardan.
8. **Orden:** el plan se aprueba ahora; el código empieza cuando contactos y seguimiento estén en main (chats solo para
   enviar recordatorios).
9. **Devoluciones (2026-12-16, al cerrar T1):** la alerta de pago duplicado desaparece apenas se **registra** la devolución,
   aunque todavía no esté aprobada. Lo pagado recién baja cuando se **aprueba**, porque ahí se devuelve el dinero. La
   aprueba siempre una persona distinta de la que la registró, también si es Administrador.
10. **Anular sin pagos:** un pedido abierto también se puede anular (abierto → anulado).
11. **Monto distinto:** una captura validada por un monto que no es ni el total ni la separación también sale como excepción,
    no solo los pagos de pasarela.
12. **Código de entrada (2026-12-16, al cerrar T2):** las letras salen solas de las 3 primeras letras del nombre del evento, sin
    tildes («Taller de liderazgo» → `TAL`); Gerencia no las cambia. Dos eventos con las mismas letras siguen la numeración.
13. **Recordatorios con la hora ya pasada:** se mandan de inmediato, no se saltan.
14. **Oferta vencida:** la persona vuelve a entrar al **final de la cola** y se le puede ofrecer otra vez.
15. **Cancelar sin pagar** (consecuencia de 10): una inscripción registrada también se puede cancelar, y libera su cupo.
16. **El chatbot va aparte:** lo lleva el dueño por su lado; nada de esta fase lo construye ni depende de él.
17. **Acompañantes (2026-12-17):** cada persona paga. El ítem del pedido lleva cantidad = 1 + acompañantes; en el prototipo solo
    pagaba el inscrito.
18. **Recordatorio sin plantilla:** el evento se crea igual. `recordatorios.plantilla_id` pasa a ser opcional (diferencia con el
    diseño) y la vista dice que falta la plantilla.
19. **A la venta:** un evento recién creado ya admite inscripciones. Un producto cerrado o en borrador no.
20. **Código de entrada:** único dentro de cada empresa, `UNIQUE (empresa_id, codigo)` (diferencia con el diseño, que lo pedía
    global). Cada empresa empieza en 0001.
21. **Identificadores:** UUID v7 siempre: `uuidv7()` en la base y nada de v4 en el código que no es de prueba.
22. **Cancelar una inscripción con pedido anula el pedido (2026-12-17)**, en la misma transacción. Lo pagado aparece como excepción
    («anulado») para devolverlo con un reembolso, y ningún pago de un pedido anulado se puede aprobar (la captura que quedó por
    revisar sí se rechaza). Las vistas de pagos siguen mostrando lo pagado de una inscripción cancelada, como excepción y en
    confirmados; la cobranza no la muestra.
23. **Sin confirmación manual (2026-12-17):** se quita `POST inscripciones/{id}/confirmacion`. Una inscripción se confirma solo con
    un pago aprobado o porque es gratis.
24. **Se puede rechazar una devolución pendiente (2026-12-17):** la rechaza quien puede aprobarla (`reembolsos:aprobar`), nunca quien
    la registró, con motivo, auditado, y el monto se libera (ya no cuenta como reservado). Van 3 columnas nuevas en
    `ventas.reembolsos` (no es una tabla nueva): `rechazado_por` (clave foránea compuesta a membresías, como `aprobado_por`),
    `rechazado_en` y `motivo_rechazo`, con CHECK: las tres juntas, y nunca aprobada y rechazada a la vez. Es una diferencia
    con el diseño, anotada en la migración 0003 de ventas. Ruta `POST …/reembolsos/{id}/rechazo`.
25. **La oferta automática solo para fechas futuras (2026-12-17):** desde que la fecha empieza, el trabajo no ofrece más cupos.
26. **La clave de oportunidades a productos la pone ventas (dueño, 2026-12-17):** la del diseño
    `seguimiento.oportunidades (empresa_id, marca_id, producto_id) → ventas.productos (empresa_id, marca_id, id)` la agrega la
    migración 0004 de ventas, que corre DESPUÉS de seguimiento. Es una **excepción a ARCH-04** (una migración de ventas toca una
    tabla de seguimiento): al revés no se puede, porque `ventas.pedidos` y `eventos.inscripciones` apuntan a seguimiento y se
    formaría un círculo. La migración quita FORCE solo mientras agrega la clave (patrón de seguimiento 0007), así una oportunidad
    vieja con un producto huérfano detiene el arranque a la vista en vez de pasar sin verse.
27. **Las devoluciones por aprobar se pueden listar (dueño, 2026-12-21):** hasta ahora una devolución se pedía, se aprobaba o se
    rechazaba, pero nadie podía ver cuáles esperaban. Quien puede decidirlas (`reembolsos:aprobar`) ve las de las marcas que ve,
    primero la que más espera, con su monto, su motivo, quién la pidió, cuándo, quién pagó y el evento. Es solo lectura: sin tablas
    ni migraciones. La sirve `eventos`, como a las demás listas de pagos, y ventas se la da por su API pública.
    `GET …/reembolsos/por-aprobar`.
28. **A quien ya llegó no se le cancela (dueño, 2026-12-22):** primero se deshace su llegada y recién se cancela. Responde 409
    `ya_ingreso` y no cambia nada, también si la llegada se marca mientras se cancela. Lo mismo al anular un pedido: basta con que
    una persona de ese pedido haya ingresado para que no se anule (issue 139).

## Escenarios (los de `escenarios.md` que ya tienen prueba)
### Ventas
1. **[020-V1]** El total es la suma de precio × cantidad − descuento de los ítems; un descuento mayor que el ítem, una cantidad de 0 o una moneda que no sea PEN o USD no se pueden construir.
2. **[020-V2]** Pagado suma solo los pagos aprobados y descuenta los reembolsos aprobados; un pago por revisar o rechazado no cuenta, ni un reembolso aún sin aprobar. El saldo nunca es negativo.
3. **[020-V3]** Estado del cobro: pagado, parcial (llegó a la separación y por eso no vence), vencido o pendiente, con los casos del frontend y sus bordes (justo en la separación, justo en la fecha límite).
4. **[020-V4]** Etapa de cobranza: por enviar, enlace enviado, parcial, vencido o cobrado.
5. **[020-V5]** Excepciones: duplicado y monto distinto, con los casos del frontend (también una captura validada); un pago normal no es excepción, y registrar la devolución del pago repetido apaga la alerta sin esperar su aprobación ni dejar un falso «monto distinto».
6. **[020-V6]** Transiciones: pedido abierto → confirmado → anulado, y también abierto → anulado; pago por revisar → aprobado | rechazado; producto borrador → a la venta → cerrado; cualquier otra falla.
7. **[020-V7]** Un reembolso es mayor que 0, la suma de los reembolsos no pasa del pago y solo se reembolsa un pago aprobado; se aprueba una sola vez y nunca por quien lo registró, tampoco un Administrador.
8. **[020-V8]** Crear un pedido, registrar un pago con captura y validarlo o rechazarlo queda guardado y auditado en la misma transacción.
9. **[020-V9]** La misma operación externa no se registra dos veces, tampoco con dos pedidos a la vez.
10. **[020-V10]** El reembolso lo registra una persona y lo aprueba otra con permiso; dos reembolsos a la vez no pasan del pago.
11. **[020-V11]** Seguridad: ninguna tabla de ventas deja ver ni escribir lo de otra empresa (RLS rota a propósito).
12. **[020-V12]** Aprobar el pago confirma la inscripción en la misma transacción, a nombre de quien lo aprobó; anular el pedido la cancela y libera su cupo.
13. **[020-V13]** Cancelar una inscripción con pedido anula el pedido en la misma transacción (aclarado 22): ningún pago de un pedido anulado se aprueba (la captura por revisar sí se rechaza) y lo cobrado sale como excepción «anulado» hasta que se registra su devolución.
14. **[020-V14]** Una devolución pendiente se rechaza una sola vez, con motivo, por quien puede aprobarla y nunca por quien la registró; rechazada no se aprueba, libera su monto (ni reserva el pago ni apaga una alerta) y queda auditada; la base exige las tres columnas juntas y que no esté aprobada y rechazada a la vez.
15. **[020-V15]** Una oportunidad solo apunta a un producto de su empresa y de su marca (clave de la migración 0004 de ventas, aclarado 26); una oportunidad vieja con un producto que no existe, de otra marca o de otra empresa detiene la migración sin perder datos y sin dejar tablas sin FORCE.
16. **[020-V16]** La lista de devoluciones por aprobar trae solo las que nadie aprobó ni rechazó, primero la que más espera, con la persona, el evento y quién la pidió; no muestra lo de otra empresa ni un pedido con algún producto de una marca que no se ve, y solo la ve quien puede decidirlas.

### Eventos
1. **[020-E1]** El código de entrada es `PREFIJO-0001`: las letras salen solas de las 3 primeras del nombre del evento, sin tildes («Taller de liderazgo» → `TAL`; sin letras, `EVE`), y lo escrito a mano se normaliza («tal 1» → «TAL-0001»); uno mal formado no se construye.
2. **[020-E2]** Check-in: «pasa», «debe» (pasa y se cobra ahí) o «ya ingresó»; repetirlo no cambia la hora de llegada y se puede deshacer. Una inscripción cancelada no pasa.
3. **[020-E3]** Cupos libres = cupos − Σ(1 + acompañantes) de las no canceladas − ofertas vigentes; sin cupos definidos no hay límite; nunca es negativo.
4. **[020-E4]** Lista de espera: se ofrece al más antiguo sin oferta y solo con cupo libre; la oferta dura 12 horas y, vencida (justo a las 12 horas ya venció), la persona vuelve al final de la cola, después de los que nunca tuvieron oferta, y se le puede ofrecer otra vez; nadie con una oferta vigente recibe otra.
5. **[020-E5]** Inscripción registrada → confirmada; se cancela desde registrada o confirmada, si la persona no llegó (y libera su cupo); la gratuita nace confirmada; cualquier otra transición falla.
6. **[020-E6]** Un evento nuevo nace con 3 recordatorios (confirmación, 24 h antes con el QR y 2 h antes), con su hora según la fecha; uno con la hora ya pasada se manda de inmediato, y al cambiar la fecha se reprograman los no enviados de 24 h y 2 h (la confirmación no se mueve).
7. **[020-E7]** Una fecha que termina antes de empezar o unos acompañantes negativos no se construyen.
8. **[020-E8]** Crear un evento guarda producto, evento, fecha y 3 recordatorios; si algo falla, no queda nada a medias.
9. **[020-E9]** Dos inscripciones a la vez no pasan de los cupos y nunca repiten código; dos ofertas a la vez no ofrecen el mismo cupo.
10. **[020-E10]** Cada recordatorio programado registra su envío una sola vez por inscripción.
11. **[020-E11]** Seguridad: ninguna tabla de eventos deja ver ni escribir lo de otra empresa (RLS rota a propósito).
12. **[020-E12]** El trabajo supervisado encuentra en todas las empresas las ofertas vencidas y ofrece al siguiente sin que nadie lo pida, auditado como sistema; dos servicios a la vez no ofrecen dos veces el mismo cupo, solo ve la lista de espera (no la escribe) y cada cambio va por la transacción de su empresa.
13. **[020-E13]** Desde que la fecha empieza, el trabajo de ofertas no ofrece más cupos (aclarado 25).
14. **[020-E14]** Cancelar a quien ya llegó responde 409 `ya_ingreso` y no toca la inscripción, su pedido ni la auditoría; tras deshacer su llegada se cancela. Si la llegada y la cancelación se cruzan gana una sola, comprobado en la base.
15. **[020-E15]** Anular un pedido con alguien que ya llegó responde 409 `ya_ingreso` y no toca el pedido, ninguna de sus inscripciones, los cupos ni la auditoría; tras deshacer la llegada se anula. Si la llegada y la anulación se cruzan gana una sola, comprobado en la base.

### HTTP y E2E
1. **[020-H1]** Cada ruta de eventos responde 401 sin sesión, 403 sin el permiso y 404 para lo de otra empresa (las de ventas, en su propia prueba).
2. **[020-H2]** Las tres pantallas del frontend reciben lo que hoy muestran: eventos con embudo y recordatorios, pagos por evento, excepciones, confirmados, cobranza y puerta.
3. **[020-H3]** E2E: crear evento, inscribir, subir captura, validar (confirma la inscripción), hacer check-in con deuda y deshacerlo.
4. **[020-H4]** E2E: pago duplicado con su devolución registrada por Atención y aprobada por Gerencia, y una oferta vencida de la lista de espera que pasa sola al siguiente.
