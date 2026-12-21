# 029 · Página de pago del CRM con varias pasarelas

**Pedido por:** el dueño (2026-12-17). **Estado:** aclarada (2026-12-17); el plan espera la aprobación del dueño en un artifact.

## Qué y por qué
Cuando alguien se inscribe a un evento (fase 5, spec 020) tiene que pagar. Hoy el CRM solo sabe recibir una captura de Yape o
de transferencia que Atención al cliente sube a mano y valida en «Pagos por validar». El dueño pidió:
1. **No mandar un enlace directo a la pasarela**, porque se le hace sospechoso a la persona.
2. Ofrecer **los medios de pago que ya ofrece hoy la landing** (en el CRM del compañero: tarjeta, CIP y Yape con código, todos
   por Niubiz).
3. Que sirva **cualquier pasarela, de cualquier país** («diferentes POS»): que cada empresa elija cuáles ofrece.
4. Que la persona elija el medio en **una página de pago del CRM**, con el dominio y el diseño de la empresa, y no en el
   checkout de un tercero ni en el chat. El chatbot va aparte (regla del dueño): el bot, la landing o Atención al cliente solo
   mandan a esa página.

## Lo que ya existe (fuentes)
- **Fase 5 (spec 020):** pedidos, ítems, `enlaces_pago`, `pagos` (vía `niubiz|hotmart|yape|transferencia`, estado
  `por_revisar|aprobado|rechazado`, `comprobante_id` en archivos), reembolsos aprobados por otra persona, captura con tipo
  real por bytes, «Requieren tu revisión» y la validación, que confirma la inscripción en la misma transacción.
- **Diseño aprobado (`docs/bd/modelo.txt`):** `enlaces_pago` («enlaces de cobro enviados»: monto, url, id_externo,
  vence_en), `pagos` («por pasarela o con captura»), `integraciones` (la autorización de una empresa en un tercero, con
  `secreto_ref` y nunca el secreto), `webhooks_recibidos` (avisos de terceros, sin repetir) y `eventos_salida`.
- **CRM del compañero** (`/home/ricardo/Documentos/CRM/renaser-crm`, specs en borrador 018, 022, 023 y 042): Niubiz con
  tarjeta (Pago Link y aviso firmado), Yape sin enlace (celular + código de 6 dígitos, síncrono, con «incierto» que revisa una
  persona) y CIP de PagoEfectivo. **Nunca se probó contra Niubiz real**, solo contra uno falso. Análisis completo en el
  informe del explorador (2026-12-17).

## Requisitos (propuestos, por aprobar)
1. **[029-R1]** Página pública `GET /pagar/{codigo}`: muestra la marca, el evento, el monto que toca pagar (total, saldo o
   separación) en su moneda y los medios que ofrece la empresa. No muestra datos personales: el código es opaco, de un solo
   pedido, y vence. Sin sesión.
- **029-R2 (bloque 2, Niubiz)** Cada pasarela se conecta con un mismo **puerto** (`Pasarela`: iniciar el cobro, verificar un aviso,
   consultar el estado, devolver). Agregar una pasarela es un adaptador nuevo, sin tocar el caso de uso ni la página.
3. **[029-R3]** Primer bloque, **sin pasarela**: Yape al número de la empresa y transferencia o depósito a sus cuentas, con
   el botón «Ya pagué» para **subir la captura desde la misma página** (tipo real por bytes, tope de tamaño, una captura por
   código cada cierto tiempo). Llega a «Requieren tu revisión» como hoy.
- **029-R4 (bloque 2, Niubiz)** Bloques siguientes, **una pasarela por pieza** y siempre en modo de pruebas hasta el visto bueno del dueño:
   primero Niubiz (tarjeta, Yape con código y CIP), después las que el dueño elija.
- **029-R5 (bloque 2, Niubiz)** Un aviso de pasarela se acepta solo si su firma es válida **y** el estado se confirma consultando a la
   pasarela; nunca se registra dos veces (`webhooks_recibidos` y la clave única de `pagos`). Un pago aprobado por pasarela
   confirma la inscripción igual que una captura validada.
6. **[029-R6]** Cada empresa (o marca) elige qué medios ofrece. Las credenciales van en el gestor de secretos o en variables
   de entorno; la base guarda solo dónde están (`secreto_ref`).
7. **[029-R7]** Seguridad: lo público tiene tope de pedidos y de tamaño; el código no se adivina; nada de datos de tarjeta en
   el CRM (la pasarela los pide en su propia ventana o campo). Todo con RLS por empresa y su auditoría.
- **029-R8 (paso de proceso, sin prueba automática)** El diseño de la página se le muestra al dueño antes de darlo por hecho (regla de diseño del 2026-12-17).

9. **[029-R9]** Con la separación pagada (pedido confirmado), el mismo enlace sigue cobrando el saldo después del límite de pago, y
   se puede crear otro enlace por el saldo. Solo vence el de un pedido abierto (respuesta del dueño, 2026-12-21).

El bloque 1 (este PR) cubre R1, R3, R6, R7 y R9. R2, R4 y R5 son del bloque 2 (Niubiz) y se prueban en su PR; R8 es mostrarle el
diseño al dueño antes de darlo por hecho.

## Criterios de éxito
1. `scripts/verificar.sh` en 0.
2. `scripts/e2e.sh` en 0 con el flujo completo del primer bloque: inscribir, abrir la página, subir la captura, validarla y
   ver confirmada la inscripción. Con cada pasarela, su E2E contra un servidor falso local.
3. Ninguna pasarela real ni dinero real sin el visto bueno del dueño.

## Aclarado (respuestas del dueño, 2026-12-17)
1. **Cada empresa conecta sus propios medios de pago:** su cuenta de cada pasarela (con sus credenciales, guardadas fuera de la
   base) o su Yape directo (el número de la empresa, con captura). Por eso el CRM admite varias pasarelas: no hay una
   pasarela única del CRM.
2. **Orden de las pasarelas:** Niubiz primero, después Mercado Pago y después Stripe. Cada una en su bloque y en modo de
   pruebas hasta el visto bueno del dueño.
3. **Los datos de cobro van en `integraciones`, por marca:** se suman a esa tabla del diseño una columna con lo público (número de
   Yape, QR, cuentas bancarias) y la lista de medios que ofrece. No es una tabla nueva.
4. **La página la dibuja el frontend** (`crm-prototipo`), en una ruta pública que lee la API. El enlace dura hasta el límite
   de pago de la inscripción.
5. **Columna `marca_id` en `integraciones` (2026-12-20):** además de las 2 columnas aprobadas, se suma la marca, con clave
   foránea compuesta a `empresas.marcas`. Vacía = sirve para toda la empresa (como las conexiones de Meta). El diseño no la tenía.
7. **Separación pagada y límite vencido (2026-12-21):** el mismo enlace sigue sirviendo para pagar el saldo. Solo vence el de un
   pedido abierto; uno confirmado (ya pagó la separación) sigue cobrando, y también se le puede crear un enlace nuevo por el saldo.
8. **Quién cambia el Yape y las cuentas (2026-12-21):** quien tiene `marcas:manejar`, sin permiso nuevo y con auditoría del antes y
   el después. Lo de toda la empresa solo lo cambia quien ve todas sus marcas.
6. **Dónde se monta:** sobre `feature/integracion-landings` (023 + 024 + 025), que trae la única tabla
   `integraciones.integraciones`; en ventas, la migración 0005.
