# Spec 014 · Aviso por correo cuando la IA de una empresa se queda sin cupo

**Estado:** aprobada por el dueño el 2026-12-15 (destinatarios: Coordinación de marketing) · **Fecha:** 2026-12-15 · **Módulo:** `notificaciones` (y una consulta en `usuarios-api`)

## Por qué
Cada empresa genera contenido con su suscripción de ChatGPT (spec 012, sesión del agente de publicaciones). Cuando se
le acaba el cupo o vence la sesión, el agente se detiene. Decisión del dueño, transmitida por esa sesión: **se avisa por
correo a Coordinación de marketing** de esa empresa.

## Qué se construye
1. **`notificaciones-api`**: un aviso nuevo, `Aviso::IaSinCupo`, con:
   - la empresa y su nombre;
   - la persona que lo recibe (id, correo y nombre);
   - el motivo: `SinCupo` o `SesionVencida`;
   - desde cuándo pasa (`desde`) y, si se sabe, cuándo vuelve (`vuelve_en`).
2. **Redacción**: un correo de texto plano. El asunto es «La IA de {empresa} se quedó sin cupo» o «La sesión de ChatGPT
   de {empresa} venció». El cuerpo dice qué pasó, cuándo vuelve (si se sabe) y qué hacer (renovar o volver a conectar la
   cuenta). Las horas van en hora de Lima (UTC-5). Los nombres se limpian de caracteres de control, como en el aviso
   existente.
3. **Idempotencia**: la clave es `ia-sin-cupo:{empresa}:{usuario}:{desde}`. El mismo corte encolado dos veces manda un
   solo correo; un corte nuevo vuelve a avisar.
4. **Destinatarios** (pieza aparte, después de la pieza A de la spec 013): `usuarios-api` suma
   `ConsultaPersonas::miembros_con_rol(empresa, rol)`, que devuelve los miembros **activos** con ese rol.
5. **Orquestación**: la hace la sesión del agente de publicaciones en `apps/api`, con el patrón de
   `apps/api/src/avisos.rs`: un aviso por persona de Coordinación. Si falla, deja solo una traza con ids.

## Fuera de alcance
- Detectar el cupo agotado (lo hace el módulo `ia`).
- Avisar por otros canales (WhatsApp, panel).

## Requisitos
- **014-R1** El aviso se redacta con su asunto y su cuerpo, con la hora de Lima, y queda pendiente en la cola.
- **014-R2** El mismo corte dos veces deja un solo envío; otro `desde` u otra persona dejan otro.
- **014-R3** Un correo inválido no se encola y se dice por qué; los caracteres de control no llegan al asunto.
- **014-R4** `miembros_con_rol` devuelve solo miembros activos de esa empresa con ese rol (la seguridad por fila
  impide ver otra empresa).

## Aceptación
1. **[014-A1]** Dado un aviso `IaSinCupo` con `SinCupo` y `vuelve_en`, cuando se encola, entonces queda un correo
   pendiente cuyo asunto nombra a la empresa y cuyo cuerpo dice la hora de vuelta en hora de Lima.
2. **[014-A2]** Dado el mismo aviso dos veces, cuando se encola, entonces la segunda vez responde `YaEstaba`.
3. **[014-A3]** Dado `SesionVencida` sin `vuelve_en`, cuando se encola, entonces el cuerpo pide volver a conectar la cuenta
   y no menciona una hora de vuelta.
4. **[014-A4]** Dado una empresa con personas de varios roles, algunas inactivas, y otra empresa con el mismo rol, cuando se
   piden los `miembros_con_rol` de uno de ellos, entonces vuelven solo las personas activas de esa empresa con ese rol.

## Terminado
`scripts/verificar.sh` en 0 y `scripts/e2e.sh` en 0, con las pruebas 014-A1 a A3 en `modules/notificaciones`.
