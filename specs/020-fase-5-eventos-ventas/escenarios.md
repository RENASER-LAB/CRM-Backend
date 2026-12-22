# 020 · Escenarios de aceptación

Lo que se comprueba, acordado antes del código. `scripts/aceptacion.sh` solo lee los ids de `spec.md` y falla si uno no
tiene prueba, así que **cada tarea pasa sus ids a la sección «Escenarios» de `spec.md` en el mismo commit que sus
pruebas** (forma `1. **[020-V1]** …`). Al cerrar T7 no debe quedar ninguno solo aquí. `V` = ventas, `E` = eventos.

## T1 · ventas-domain
- **020-V1** El total es la suma de precio × cantidad − descuento de los ítems; un descuento mayor que el ítem, una cantidad de 0
  o una moneda que no sea PEN o USD no se pueden construir.
- **020-V2** Pagado suma solo los pagos aprobados y descuenta los reembolsos aprobados; un pago por revisar o rechazado no cuenta, ni un reembolso aún sin aprobar. El saldo nunca es negativo.
- **020-V3** Estado del cobro: pagado, parcial (llegó a la separación y por eso no vence), vencido o pendiente, con los casos del
  frontend y sus bordes (justo en la separación, justo en la fecha límite).
- **020-V4** Etapa de cobranza: por enviar, enlace enviado, parcial, vencido o cobrado.
- **020-V5** Excepciones: duplicado y monto distinto, con los casos del frontend (también una captura validada); un pago normal no es excepción, y registrar la devolución del pago repetido apaga la alerta sin esperar su aprobación ni dejar un falso «monto distinto».
- **020-V6** Transiciones: pedido abierto → confirmado → anulado, y también abierto → anulado; pago por revisar → aprobado | rechazado; producto borrador → a la venta → cerrado; cualquier otra falla.
- **020-V7** Un reembolso es mayor que 0, la suma de los reembolsos no pasa del pago y solo se reembolsa un pago aprobado; se
  aprueba una sola vez y nunca por quien lo registró, tampoco un Administrador.

## T2 · eventos-domain
- **020-E1** El código de entrada es `PREFIJO-0001`: las letras salen solas de las 3 primeras del nombre del evento, sin tildes («Taller de liderazgo» → `TAL`; sin letras, `EVE`), y lo escrito a mano se normaliza («tal 1» → «TAL-0001»); uno mal formado no se construye.
- **020-E2** Check-in: «pasa», «debe» (pasa y se cobra ahí) o «ya ingresó»; repetirlo no cambia la hora de llegada y se puede
  deshacer. Una inscripción cancelada no pasa.
- **020-E3** Cupos libres = cupos − Σ(1 + acompañantes) de las no canceladas − ofertas vigentes; sin cupos definidos no hay
  límite; nunca es negativo.
- **020-E4** Lista de espera: se ofrece al más antiguo sin oferta y solo con cupo libre; la oferta dura 12 horas y, vencida (justo a las 12 horas ya venció), la persona vuelve al final de la cola, después de los que nunca tuvieron oferta, y se le puede ofrecer otra vez; nadie con una oferta vigente recibe otra.
- **020-E5** Inscripción registrada → confirmada; se cancela desde registrada o confirmada, si la persona no llegó (y libera su cupo); la gratuita nace confirmada; cualquier otra transición falla.
- **020-E6** Un evento nuevo nace con 3 recordatorios (confirmación, 24 h antes con el QR y 2 h antes), con su hora según la fecha; uno con la hora ya pasada se manda de inmediato, y al cambiar la fecha se reprograman los no enviados de 24 h y 2 h (la confirmación no se mueve).
- **020-E7** Una fecha que termina antes de empezar o unos acompañantes negativos no se construyen.

## T3 · ventas con PostgreSQL
- **020-V8** Crear un pedido, registrar un pago con captura y validarlo o rechazarlo queda guardado y auditado en la misma transacción.
- **020-V9** La misma operación externa no se registra dos veces, tampoco con dos pedidos a la vez.
- **020-V10** El reembolso lo registra una persona y lo aprueba otra con permiso; dos reembolsos a la vez no pasan del pago.
- **020-V11** Seguridad: ninguna tabla de ventas deja ver ni escribir lo de otra empresa (RLS rota a propósito).
- **020-V15** Una oportunidad solo apunta a un producto de su empresa y de su marca (migración 0004 de ventas, aclarado 26); una
  oportunidad vieja con un producto huérfano detiene la migración a la vista, sin perder datos ni dejar tablas sin FORCE.

## T4 · eventos con PostgreSQL
- **020-E8** Crear un evento guarda producto, evento, fecha y 3 recordatorios; si algo falla, no queda nada a medias.
- **020-E9** Dos inscripciones a la vez no pasan de los cupos y nunca repiten código; dos ofertas a la vez no ofrecen el mismo cupo.
- **020-E10** Cada recordatorio programado registra su envío una sola vez por inscripción.
- **020-E11** Seguridad: ninguna tabla de eventos deja ver ni escribir lo de otra empresa (RLS rota a propósito).

## T5 · juntar los dos
- **020-V12** Aprobar el pago confirma la inscripción en la misma transacción; si la confirmación falla, el pago no queda aprobado.
- **020-E12** El trabajo supervisado vence las ofertas de más de 12 horas y ofrece al siguiente; con dos servicios a la vez no
  ofrece dos veces el mismo cupo.

- **020-V13** Cancelar una inscripción con pedido anula el pedido en la misma transacción (aclarado 22): ningún pago suyo se
  aprueba y lo cobrado sale como excepción «anulado» hasta registrar su devolución.
- **020-V14** Una devolución pendiente se rechaza una vez, con motivo, por quien puede aprobarla y nunca por quien la registró;
  libera su monto y queda auditada (aclarado 24).
- **020-E13** Desde que la fecha empieza, el trabajo de ofertas no ofrece más cupos (aclarado 25).

## T6 · HTTP
- **020-H1** Cada ruta responde 401 sin sesión, 403 sin el permiso y 404 para lo de otra empresa.
- **020-H2** Las tres pantallas del frontend reciben lo que hoy muestran: eventos con embudo, pagos por evento, excepciones,
  cobranza y puerta.

## T7 · E2E
- **020-H3** Crear evento, inscribir, subir captura, validar (confirma la inscripción), hacer check-in con deuda y deshacerlo.
- **020-H4** Pago duplicado con reembolso aprobado por Gerencia, y lista de espera con una oferta vencida.
