# Spec 018 · Fase 4: seguimiento

**Estado:** decidida por el dueño el 2026-12-15 (plan «Fase 3 y 4» aprobado en un artifact,
https://claude.ai/artifact/PyGdBHwyLzHZYD51z5ttKj). **Rama:** `feature/fase-4-seguimiento`, sobre
`feature/fase-2-auditoria` y `feature/fase-3-contactos` (la pieza 1, que trae `contactos-api`).

## Qué y por qué
Quien atiende a las personas interesadas necesita saber a quién escribir primero, qué le toca hoy y en qué etapa va cada
una. Este módulo reemplaza los datos de prueba de `../crm-prototipo/src/modulos/seguimiento/` (`datos.ts`, `consultas.ts`):
la **bandeja de leads**, la **ficha** con su embudo, su línea de tiempo y su cadencia, las **tareas de hoy**, los
**indicadores** y el **kanban** de cada persona. Una *oportunidad* es el interés de un contacto en una marca; el «lead» del
frontend es esa oportunidad con el nombre del contacto.

## Decisiones del dueño (2026-12-15)
- **D1:** módulo `seguimiento` de cinco crates (`api`, `domain`, `application`, `inbound`, `outbound`), esquema propio
  `seguimiento` con su registro de migraciones de SQLx (ARCH-04), seguridad por fila con `FORCE` por `empresa_id`, `crm_app`
  con mínimo privilegio y CQRS ligero (arquitectura §8).
- **D2:** las etapas son `nuevo`, `contactado`, `inscrito`, `asistio`, `cliente` y `perdido`. El movimiento es **libre**
  (también hacia atrás), con historial en `oportunidad_etapas` y su fila de auditoría, en la misma transacción. Lleva
  versión: si es vieja, 409.
- **D3:** la cadencia es **fija en código**: día 0 WhatsApp de bienvenida, día 1 llamada, día 3 WhatsApp con testimonio y día
  7 WhatsApp de último intento. Se crea con la oportunidad y cada fecha es la de ingreso más N días.
- **D4:** el kanban de cada persona muestra sus oportunidades (`asesor_id` = ella). Quien tiene `seguimiento:ver_todo`
  (Gerencia, Coordinación de marketing y Administrador) ve las de toda la empresa.
- **D5:** las marcas que ve cada persona (ABAC) son otra pieza: por ahora no se filtra por la marca de la persona, pero la
  consulta acepta el filtro de marca.
- **D6:** permisos nuevos al final de `kernel::Permiso`, después de los de contactos: `seguimiento:ver`,
  `seguimiento:manejar` y `seguimiento:ver_todo`. Administrador, Gerencia y Coordinación de marketing: los tres. Marketing y
  Atención al cliente: ver y manejar. La migración 0009 de `usuarios` los da también al Administrador de las empresas que
  ya existen.
- **D7:** la primera interacción humana marca `atendido_en`. (La interacción del bot, que no contaba, se retiró el 2026-12-17: el chatbot va aparte; el autor `bot` desaparece, migración `0008_sin_chatbot.sql`.)

## Decisiones del dueño (2026-12-16)
- **D8 · Sin duplicados:** mientras un contacto tenga una oportunidad abierta (que no sea `cliente` ni `perdido`) en una marca, no
  se crea otra: 409 `ya_existe` (con el id de la existente si quien pide la ve, 018-R19). Lo hace cumplir la base con un índice único parcial, también con dos
  pedidos a la vez. Reabrir una oportunidad cerrada choca igual si ya hay otra abierta de esa persona y marca.
- **D9 · Cerrar cancela:** al pasar a `cliente` o `perdido`, sus tareas pendientes se cancelan (quedan con `cancelada_en`, con su
  fila de auditoría). Si la reabren (de cerrada a una etapa abierta), se arma la cadencia de nuevo desde ese día.
- **Por defecto (decide el dueño y queda así):**
  - Una oportunidad sin asesor la puede tomar quien tenga `seguimiento:manejar` (asignándosela a sí misma). Para poder tomarla,
    quien maneja ve en la bandeja y en el kanban, además de lo suyo, las oportunidades **sin asesor** (pestaña y filtro «sin
    asignar»; también puede abrir su ficha). Lo de otros asesores sigue oculto, y las tareas de hoy, el resumen y el rendimiento
    no cambian. *(Decidido por defecto por el coordinador, 2026-12-16.)*
  - Solo se asigna un asesor con la membresía activa, comprobada por `usuarios-api`.
  - Solo una llamada, un correo o un WhatsApp marcan `atendido_en`; una nota no.
  - «Hoy» usa la zona horaria de la empresa (`empresas-api` suma `zona_horaria(id)`; sin zona, `America/Lima`). Hecho.
  - Los nombres de los contactos salen de la lectura por lotes `ConsultaContactos::resumenes(empresa, &[ContactoId])` de contactos
    (una sola sentencia, hasta 200 por lote; el adaptador parte los pedidos más grandes). Hecho.
  - El rendimiento lista a todo el equipo con `seguimiento:manejar` (personas activas, por `usuarios-api`:
    `ConsultaPersonas::con_permiso`), aunque tenga 0 oportunidades. Quien ve lo suyo recibe solo su fila. Hecho.

## Forma de los datos (esquema `seguimiento`)
- **Oportunidad:** `contacto_id`, `marca_id`, `producto_id` (nulo), `lead_id` (nulo), `asesor_id` (la persona; nulo si nadie
  la tiene), `etapa`, `motivo_perdida` (solo si es `perdido`), `atendido_en` (nulo hasta el primer contacto humano),
  `version` y fechas. `creado_en` es el **ingreso**.
- **Historial de etapas:** una fila por cada cambio (la primera, `nuevo`, al crearla), con quién y cuándo. Solo se agregan filas.
- **Tarea:** `canal` (`whatsapp`, `llamada`, `correo`), `paso_cadencia` (0, 1, 3 o 7; nulo si no es de la cadencia), `texto`,
  `vence_en`, `responsable_id` y `hecha_en`. Un paso de la cadencia no se repite en una oportunidad.
- **Interacción:** `tipo` (`llamada`, `nota`, `correo`, `whatsapp`), `texto`, de quién (`equipo`; el autor `bot` se retiró el 2026-12-17) y a qué oportunidad pertenece.
- **Lead:** la entrada de la persona (`origen`: `landing`, `formulario_meta`, `clic_whatsapp`, `whatsapp`, `importacion`).
- **Estado de atención** (se calcula, no se guarda): `sin-atender`, `vencida`, `hoy` o `al-dia`, como en
  `consultas.ts` del frontend. Reglas en el plan.

## Requisitos
- **018-R1** El módulo `seguimiento` tiene sus cinco crates, su esquema, su migración y su registro propio
   (`seguimiento._sqlx_migrations`). Todas sus tablas con `empresa_id` llevan seguridad por fila con `FORCE`; `crm_app` no es
   dueño y solo tiene `SELECT`, `INSERT` y `UPDATE` donde hace falta; el historial de etapas, las interacciones y la
   auditoría no se corrigen ni se borran.
- **018-R2** `seguimiento:ver`, `seguimiento:manejar` y `seguimiento:ver_todo` entran al catálogo (`kernel::Permiso` y
   `usuarios.permisos`, que una prueba compara) y los roles base nacen con los permisos de D6. La migración 0009 de `usuarios`
   los da a los roles de las empresas que ya existen, el Administrador incluido.
- **018-R3** Crear una oportunidad busca o crea el contacto por teléfono con `contactos-api`, la deja en `nuevo`, con su
   primera fila de historial, su cadencia de cuatro tareas y su fila de auditoría, todo en una transacción. Si algo falla, no
   queda nada de eso. (El contacto lo guarda `contactos` en su propia transacción: si lo demás falla, el contacto queda y
   repetir el pedido lo reutiliza.)
- **018-R4** La cadencia tiene los cuatro pasos de D3 y la fecha de cada tarea es el ingreso más N días (0, 1, 3 y 7).
- **018-R5** La bandeja (`GET …/leads`) trae el estado calculado de cada oportunidad, la alerta cuando lleva más de 15
   minutos sin atender, los conteos de las pestañas (`sin_atender`, `hoy`, `vencida`, `todos`) y acepta el filtro por marca.
   Ordena por estado, luego por espera (la mayor primero) y luego por vencimiento.
- **018-R6** El kanban (`GET …/kanban`) agrupa por etapa. Cada persona ve solo las suyas; con `seguimiento:ver_todo`, las de
   toda la empresa. La misma regla vale para la bandeja, la ficha, las tareas de hoy, el resumen y el rendimiento.
- **018-R7** La ficha (`GET …/oportunidades/{o}`) trae los datos, el embudo, la línea de tiempo (interacciones e historial
   de etapas, de lo más nuevo a lo más viejo) y la cadencia con el estado de cada paso (`hecho`, `vencido` o `pendiente`).
- **018-R8** Mover de etapa (`PATCH …/oportunidades/{o}/etapa`) exige `version`; una vieja es 409 `conflicto_version`.
   Se puede ir a cualquier etapa. `perdido` exige `motivo_perdida`; cualquier otra etapa lo borra. Cada cambio deja su fila
   de historial y su fila de auditoría en la misma transacción. Pedir la etapa que ya tiene no cambia nada.
- **018-R9** Cambiar el asesor (`PATCH …/oportunidades/{o}/asesor`) exige `version`, deja su fila de auditoría y pasa las
   tareas pendientes al nuevo asesor.
- **018-R10** Marcar una tarea como hecha (`POST …/tareas/{t}/hecha`) pone `hecha_en` una sola vez (repetirlo no cambia la
    hora) y, si es de la cadencia, suma un intento.
- **018-R11** Registrar una interacción (`POST …/interacciones`: `llamada`, `nota`, `correo` o `whatsapp`) la suma a la línea de tiempo.
    La primera llamada, correo o WhatsApp de una persona del equipo marca `atendido_en`; una nota y las siguientes no lo cambian. (La del bot, que no lo marcaba, se retiró.)
- **018-R12** `GET …/tareas-hoy`, `…/resumen` y `…/rendimiento` devuelven los indicadores del frontend: las tareas que vencen
    hoy o ya vencieron; sin atender, vencidas, inscritos de la semana, minutos de primera respuesta y porcentaje de
    contactados; y, por asesor, asignados, contactados, inscritos y vencidas.
- **018-R13** Sin token, 401. Con token pero sin el permiso, 403. Una empresa, una oportunidad o una tarea que no son de
    quien pregunta (o que son de otro asesor, sin `ver_todo`), 404. Una empresa suspendida la lee admin-plataforma pero no admite
    cambios (409 `empresa_suspendida`); a quien trabaja en ella no se le muestra (404), como en usuarios y contactos. Cada
    negación queda en las trazas.
- **018-R14** Una empresa no ve ni escribe lo de otra, tampoco directo en la base: la seguridad por fila lo impide y las
    claves foráneas rechazan una oportunidad que mezcle empresas.
- **018-R15** Cada cambio (crear, mover de etapa, cambiar asesor, marcar una tarea, registrar una interacción) deja su fila
    en `seguimiento.auditoria`, en la misma transacción; si el cambio falla no queda fila y si la fila falla no se guarda el
    cambio.
- **018-R16** CQRS ligero: las consultas usan puertos de lectura y SQL directo, y la prueba de arquitectura vigila los
    archivos de consultas de `seguimiento` como los de los otros módulos.
- **018-R17** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs`.
- **018-R18** Las entradas hostiles (texto con comillas, `%`, `_`, caracteres de control, valores larguísimos, ids ajenos) se
    rechazan o se tratan como texto; nunca llegan al SQL sin parametrizar.
- **018-R19** Un contacto no tiene dos oportunidades abiertas (que no sean `cliente` ni `perdido`) en la misma marca: crear otra o
    reabrir una cerrada cuando ya hay una abierta es 409 `ya_existe`. El id de la existente (`error.existente`) va solo si esa
    oportunidad está dentro del alcance de quien pregunta (`ver_todo`, o es suya); si es de otro asesor, el 409 sale sin
    `existente`, para no revelar oportunidades ajenas. La base lo hace cumplir con un índice único parcial, también con pedidos a
    la vez.
- **018-R20** Al cerrar una oportunidad (`cliente` o `perdido`) sus tareas pendientes se cancelan, con su fila de auditoría; al
    reabrirla (de cerrada a una etapa abierta) se arma la cadencia de nuevo desde ese día.

- **018-R21** «Hoy» se cuenta en la zona horaria de la empresa.
- **018-R22** El rendimiento trae a todo el equipo con `seguimiento:manejar`, también a quien no tiene oportunidades.
- **018-R23** Quien tiene `seguimiento:manejar` ve en la bandeja y el kanban, además de lo suyo, las oportunidades sin asesor.

## Escenarios de aceptación
1. **[018-A1]** Dado un Atención al cliente, cuando crea una oportunidad con teléfono `+51987654321` y marca, entonces responde 201
   con `Location`, etapa `nuevo`, versión 1, él como asesor, cuatro tareas de cadencia y una fila de historial `nuevo`.
2. **[018-A2]** Dada una oportunidad creada el día D a las 10:00, entonces sus tareas vencen en D+0, D+1, D+3 y D+7 a las 10:00 con
   los canales whatsapp, llamada, whatsapp y whatsapp, y no se puede repetir un paso.
3. **[018-A3]** Dada una oportunidad cuyo contacto ya existe, cuando se crea otra para otra marca, entonces las dos usan el mismo
   contacto (no se duplica).
4. **[018-A4]** Dada una oportunidad `nuevo` sin atender de hace 20 minutos y otra de hace 5, entonces la primera está `sin-atender` con
   alerta y la segunda `sin-atender` sin alerta; con una tarea vencida y atendida, `vencida`; con una tarea hoy más tarde, `hoy`;
   cerrada (`cliente` o `perdido`), `al-dia`.
5. **[018-A5]** Dada la bandeja con varias oportunidades, entonces salen ordenadas por estado, espera y vencimiento, los conteos de
   las pestañas suman lo que hay, y `marca_id` filtra la lista y los conteos.
6. **[018-A6]** Dado un asesor con dos oportunidades y otro con una, cuando el primero pide el kanban, entonces ve solo las suyas
   agrupadas en las seis etapas; cuando Gerencia lo pide, ve las tres. Lo mismo con la bandeja, las tareas de hoy y los
   indicadores.
7. **[018-A7]** Dada una oportunidad ajena (de otro asesor), cuando un asesor sin `ver_todo` pide su ficha, mueve su etapa, cambia su
   asesor, marca una tarea suya o le registra una interacción, entonces 404 en todos.
8. **[018-A8]** Dada la ficha, entonces trae la etapa, el embudo, la cadencia con cuatro pasos y la línea de tiempo con las
   interacciones y los cambios de etapa, de lo más nuevo a lo más viejo.
9. **[018-A9]** Dada una oportunidad en versión 1, cuando se mueve a `inscrito` con `version: 1`, entonces queda en la 2 con una fila
   de historial y una de auditoría; con `version: 1` otra vez, 409 `conflicto_version`; dos movimientos a la vez con la misma
   versión dejan uno ganador.
10. **[018-A10]** Dada una oportunidad `inscrito`, cuando se mueve a `nuevo` (hacia atrás), entonces se acepta y queda en el historial.
11. **[018-A11]** Dado `perdido` sin motivo, entonces 422 con `campo` `motivo_perdida`; con motivo, queda `perdido` con su motivo; al
    sacarla de `perdido`, el motivo se borra.
12. **[018-A12]** Dada una etapa desconocida o un motivo larguísimo, entonces 422 y no queda nada.
13. **[018-A13]** Dado un cambio de asesor con la versión vigente, entonces la oportunidad y sus tareas pendientes pasan al nuevo asesor;
    un asesor de otra empresa es 422 `asesor_id`.
14. **[018-A14]** Dada una tarea de la cadencia, cuando se marca hecha, entonces la ficha muestra ese paso `hecho`; marcarla otra vez
    devuelve 200 y no cambia la hora.
15. **[018-A15]** Dada una oportunidad sin atender, cuando una persona registra una llamada, entonces `atendido_en` queda con esa hora;
    con una nota después, no cambia.
16. **[018-A16]** Dado un tipo de interacción desconocido o un texto vacío o de más de 2 000 caracteres, entonces 422.
17. **[018-A17]** Dados el resumen y el rendimiento de un conjunto conocido, entonces los números coinciden con los de `consultas.ts`.
18. **[018-A18]** Dado un token ausente o inválido, entonces 401 en todas las rutas; un Gerencia sin el permiso `seguimiento:manejar`
    (quitado por el Administrador) recibe 403 al crear, mover, asignar, marcar o registrar, y 200 al leer.
19. **[018-A19]** Dada una empresa suspendida, cuando admin-plataforma la lee, 200; cuando crea o cambia algo, 409
    `empresa_suspendida`; para una persona de esa empresa, 404.
20. **[018-A20]** Dado un cliente directo de la base como `crm_app`, cuando lee `oportunidades` sin fijar empresa ve cero filas, con la
    empresa A no ve las de B y no puede escribir una de B con la empresa A fijada; `DELETE` en cualquier tabla y `UPDATE` en el
    historial, las interacciones y la auditoría dan «permiso denegado» (42501).
21. **[018-A21]** Dado el catálogo de la base y el enum `kernel::Permiso`, entonces son iguales y cada rol base nace con los permisos de
    D6; una empresa creada antes de la 0009 queda igual al aplicarla.
22. **[018-A22]** Dado un cambio, entonces deja su fila en `seguimiento.auditoria` con quién, qué cambió y el `x-request-id`; uno que
    falla no deja fila, y si la fila falla (disparador de prueba) el cambio no se guarda.
23. **[018-A23]** Dado el código de consultas de `seguimiento`, cuando nombra una entidad, un puerto de escritura o SQL que escribe, la
    prueba de arquitectura falla.
24. **[018-A24]** Dada cada ruta nueva, entonces su número de viajes a PostgreSQL no pasa su tope.
25. **[018-A25]** Dados textos hostiles (`'; DROP TABLE …`, `%`, `_`, `\u0000`, unicode, 100 000 caracteres), entonces se rechazan o se
    guardan como texto, sin tocar otras tablas.

26. **[018-A26]** Dado un contacto con una oportunidad abierta en una marca, cuando se pide otra para la misma marca (o se reabre una cerrada
    con otra abierta), entonces 409 `ya_existe` y no queda ninguna fila nueva, con el id de la existente solo si quien pide la ve (con `ver_todo` o
    siendo suya; un asesor distinto recibe el 409 sin el id); con otra marca, otra persona o la anterior cerrada, se crea; cinco
    pedidos a la vez dejan una sola oportunidad.
27. **[018-A27]** Dada una oportunidad con tareas pendientes, cuando se cierra, entonces sus pendientes quedan canceladas (no salen en
    tareas de hoy ni se pueden marcar), con su fila de auditoría; cuando se reabre, nace una cadencia nueva de cuatro tareas desde ese día.
28. **[018-A28]** Dada una oportunidad sin asesor, cuando quien tiene `seguimiento:manejar` se la asigna a sí mismo, entonces la toma; asignársela
    a otra persona o tomar la de otro asesor sin `ver_todo` es 404; un asesor sin membresía activa es 422 `asesor_id`.
29. **[018-A29]** Dada la misma tarea a las 08:00 UTC del 16/12 y la hora 03:00 UTC, entonces en una empresa de Lima es de mañana (`al-dia`) y en
    una de Auckland es de hoy (`hoy`).
30. **[018-A30]** Dado un equipo de seis personas con `seguimiento:manejar`, cuando Gerencia pide el rendimiento, entonces salen las seis (las
    que no tienen oportunidades, en cero y con nombre); cuando un asesor lo pide, solo su fila.
31. **[018-A31]** Dada una oportunidad sin asesor y otra de otro asesor, cuando un asesor que maneja pide la bandeja y el kanban, entonces ve la suya y la
    libre (no la del otro), con la cuenta y el filtro «sin asignar»; quien solo ve (sin manejar) no ve la libre.
32. **[018-A32]** Dadas las claves foráneas del diseño de seguimiento (issue #51), cuando se guarda una oportunidad con una `marca_id` que no existe, un lead con un
    `canal_id` o una `publicacion_id` que no existen, un cambio de etapa con un `cambiado_por` que no existe o una interacción con un `autor_id` que no existe,
    entonces la base lo rechaza con la clave que corresponde; y ninguna clave del diseño con destino existente falta en `seguimiento`.
33. **[018-A33]** Dadas la marca, el canal y la publicación de OTRA empresa, cuando se guardan en una oportunidad o en un lead de esta, entonces la base los rechaza
    (las tres claves llevan `empresa_id`).
34. **[018-A34]** Dado un admin de plataforma con persona pero sin membresía en la empresa, cuando mueve una oportunidad de etapa y anota una nota, entonces se acepta y su
    id queda en `cambiado_por` y en `autor_id` (esas dos claves van a `usuarios.usuarios`, no a la membresía).
35. **[018-A35]** Dada una base con datos de antes de la 0007, cuando se migra, entonces las filas buenas se conservan, las cinco claves quedan validadas y todo sigue con
    FORCE ROW LEVEL SECURITY; y con una fila huérfana (un id que no existe o uno de otra empresa) la migración falla nombrando la clave, no deja nada a medias, no
    cambia ni borra ningún dato y deja todo con FORCE (sin quitarle FORCE mientras agrega las claves, la huérfana pasaría sin verse).
36. **[018-A36]** Dada una `marca_id` que no es de la empresa (inexistente o de otra), cuando se crea una oportunidad, entonces 422 con `campo` `marca_id` antes de crear
    el contacto, la oportunidad o la auditoría; una marca archivada se acepta, como antes.
37. **[018-A37]** Dada una persona que solo ve algunas marcas, cuando crea una oportunidad con una marca que no tiene asignada, sea de otra empresa, de la suya o
    inexistente, entonces 404 con la misma respuesta en los tres casos: no se revela si la marca existe en otra empresa.
38. **[018-A38]** (nuevo, 2026-12-17) Seguridad: dada una base migrada hasta la 0007 de seguimiento con interacciones del equipo y del `bot` (una con un texto de 2 000
    caracteres), cuando se aplica la 0008, entonces las del `bot` pasan a `equipo` sin persona con el texto precedido de «(mensaje automático) » (recortado para caber en
    2 000), no cambia ningún `atendido_en`, la base rechaza de nuevo el autor `bot` (23514), la seguridad por fila sigue forzada y `crm_app` conserva los mismos privilegios.

## Terminado
`scripts/verificar.sh` en 0 (aceptación con estos ids, pruebas de seguridad demostradas fallando, `cargo audit` y `cargo deny`) y
`scripts/e2e.sh` en 0 con la sección «Seguimiento», con revisor de otro modelo y verificador independiente.

## Preguntas que siguen abiertas (no se inventó ninguna regla)
Resueltas el 2026-12-16 (ver «Decisiones»): duplicados, cerrar una oportunidad, quién toma una sin asesor y que la ve, asesor con
membresía activa, qué interacciones marcan la atención, zona horaria, nombres de contactos por lotes y rendimiento de todo el equipo.
Quedan:
1. **Bandeja sin cursor:** trae hasta `limite` (100 como máximo) en el orden de urgencia y dice si hay más; no hay páginas.
2. **Origen y campaña:** el lead guarda el origen; el nombre de la campaña vive en el módulo de campañas, que no existe todavía.
3. **Claves foráneas pendientes:** `oportunidades.producto_id` (`productos`), `leads.campana_id` (campañas) y `lead_respuestas.pregunta_id`
   (`formulario_preguntas`) siguen sin clave foránea porque esas tablas no existen en esta base. `marca_id` (oportunidades y leads), `canal_id`, `publicacion_id`,
   `cambiado_por` y `autor_id` ya la tienen (migraciones 0006 y 0007, issue #51); la 0001 decía que iban sin clave y no se edita.
4. **Bot:** (retirado el 2026-12-17) el puerto `RegistrarInteraccionDelBot` de `seguimiento-api` y el autor `bot` se quitaron (0008); `seguimiento-api` expone solo `RegistrarDesdeLanding`.
