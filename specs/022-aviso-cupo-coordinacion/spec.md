# 022 · Correo a Coordinación cuando la IA se detiene

**Pedido por:** el dueño (spec 012, «Aclarado» 20: «aviso a Coordinación por cupo agotado o sesión vencida: lo suma la
sesión «crm backend» a notificaciones; mientras, queda en trazas») · **Fecha:** 2026-12-16 · **Estado:** aclarada (sin
reglas nuevas)

## Qué y por qué
El agente de publicaciones ya detecta cuándo se acaba el cupo de ChatGPT de una empresa o vence su sesión, pero solo lo
deja en las trazas (`AvisoPorTraza`). Ya están en main las dos piezas de la otra sesión: `notificaciones_api::Aviso::IaSinCupo`
(#17) y `usuarios_api::ConsultaPersonas::miembros_con_rol` (#21). Esta spec las conecta.

## Requisitos
1. **[022-R1]** Cuando un trabajo del agente se detiene por cupo agotado o sesión vencida, se encola un correo
   `Aviso::IaSinCupo` por cada miembro activo con el rol «Coordinación de marketing» de esa empresa, con el motivo, desde
   cuándo y, si se sabe, cuándo vuelve.
2. **[022-R2]** El mismo corte encolado dos veces no manda dos correos (la clave del aviso la define notificaciones); un
   corte nuevo sí avisa. **Un corte es una ventana de 6 horas por empresa** (decisión del dueño, 2026-12-16): un solo
   correo por persona de Coordinación aunque varias publicaciones se detengan o se reintenten; si sigue sin cupo en la
   ventana siguiente, sale un recordatorio. El «desde» del correo es el inicio de esa ventana. Dentro de la misma ventana, una sesión vencida que sigue a un
   cupo agotado tampoco manda otro correo: es el mismo corte.
3. **[022-R3]** Si algo falla al avisar (sin Coordinación, base o cola caída), el trabajo sigue su camino y queda solo
   una traza con ids, nunca correos ni datos personales.
4. La orquestación vive en `apps/api` con el patrón de `apps/api/src/avisos.rs` (acordado con la sesión «crm backend»);
   publicaciones no conoce notificaciones ni usuarios.

## Criterios de éxito
1. `scripts/verificar.sh` en 0, con pruebas de los tres requisitos (con dobles y contra PostgreSQL).
2. `scripts/e2e.sh` en 0 (con Mailpit de prueba, si el E2E ya lo usa para otros avisos: un trabajo sin cupo deja un
   correo para Coordinación).
3. Revisión con otro modelo y verificador independiente en «ok».
