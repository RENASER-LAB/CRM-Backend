# 023 · Aprobar y publicar (la parte final de publicaciones)

**Pedido por:** el dueño (continúa la spec 012: «Aprobar es de Coordinación (otra spec)» y «publicar en Meta y TikTok, en specs
siguientes») · **Fecha:** 2026-12-16 · **Estado:** APROBADA. Decisiones del dueño (2026-12-17): se aprueban las 17 recomendadas (sección «Por aclarar con el
dueño»: en cada pregunta vale la opción A). P13 se aprueba en su versión corregida del plan: los canales son los del módulo de chats
(`conversaciones_api::ConsultaCanales`, spec 026) y esta spec crea solo el módulo `integraciones`.

## Qué y por qué
Hoy el agente (spec 012) deja cada publicación `por_aprobar` y ahí se detiene: nadie la puede aprobar, programar ni sacar. Esta spec
cierra el camino hasta la red social, en dos partes:
1. **Aprobar o devolver.** Coordinación de marketing decide sobre lo `por_aprobar`: aprueba (con día y hora de salida) o
   devuelve con una nota. Cada decisión queda en `publicacion_revisiones`. Qué formatos pasan siempre por Coordinación se guarda
   por empresa en `aprobacion_formatos`.
2. **Publicar, solo en simulado.** Lo aprobado sale a su hora hacia Instagram, Facebook y TikTok **por un puerto**, y el único
   adaptador de esta fase es un **simulador local**: no hay cuentas, tokens ni llamadas reales a Meta ni a TikTok hasta que el
   dueño lo apruebe (regla «nunca probar en producción»). Cada salida se guarda en `publicacion_destinos` (por canal y
   ubicación: feed, historia o reel) y su resultado diario en `destino_metricas`.

El porqué de hacerlo así: la parte difícil de publicar no es la llamada a la red sino la **máquina de estados** (qué pasa si falla,
si no se sabe si salió, si se repite el pedido). n8n ya la aprendió a golpes (estados `RETRY_WAIT` y `UNKNOWN`, idempotencia,
`publish_attempt`); aquí se copia y se prueba en local con fallos provocados, y cuando el dueño apruebe cuentas reales solo
cambia el adaptador.

## Lo que ya está escrito (no se vuelve a decidir)
**Diseño de la base** (aprobado, `docs/bd/`):
- `publicaciones`, `publicacion_laminas`, `publicacion_hashtags`: `docs/bd/modelo.txt:129-137`, `docs/bd/bd.sql:478-510`. Estados:
  `borrador, por_aprobar, con_cambios, aprobada, descartada`.
- `publicacion_destinos` (canal, ubicación `feed|historia|reel`, estado `programada|publicada|fallida`, `programada_para`,
  `publicada_en`, `id_externo`, `error`; única por publicación + canal + ubicación): `modelo.txt:138-140`, `bd.sql:511-525`.
- `publicacion_revisiones` («cada vez que Coordinación aprueba o devuelve»: `revisor_id`, `decision aprobada|devuelta`, `nota`,
  `enviada_en`, `decidida_en`): `modelo.txt:141-142`, `bd.sql:526-537`. **Ya está migrada** con RLS y `GRANT INSERT`, y su
  comentario dice «lo escribe la spec de aprobación»: `modules/publicaciones/outbound/migrations/0001_publicaciones.sql:81-97,136`.
- `destino_metricas` (alcance, visualizaciones, interacciones, clics, una fila por destino y día): `modelo.txt:143-145`, `bd.sql:538-547`.
- `aprobacion_formatos` («qué formatos pasan siempre por Coordinación»): `modelo.txt:146-148`, `bd.sql:548-552`.
- `metas_publicacion` (meta del mes por cuenta y `piloto_activo`): `modelo.txt:149-151`, `bd.sql:553-559`.
- `canales` (`requiere_autorizacion`: «lo que sale por aquí lo aprueba Coordinación»; `integracion_id`) e `integraciones` (el token
  nunca va en la base: `secreto_ref`): `modelo.txt:35-43`, `bd.sql:112-127,140-153`. **Ninguna de las dos existe todavía como migración.**

**Decisiones de la spec 012 que esta spec respeta** (`specs/012-agente-publicaciones/spec.md`):
- El agente deja la publicación `por_aprobar` y **nunca aprueba ni publica** (req. 8, línea 54). En el código, la única transición del
  agente es `Borrador → PorAprobar`: `modules/publicaciones/domain/src/formato.rs:99-107` y `publicacion.rs:80-88`.
- Aprobar es de Coordinación; Atención al cliente no pide ni ve publicaciones («Aclarado» 14, línea 85). Los permisos base ya
  existen: `kernel::Permiso::PublicacionesPedir` y `PublicacionesVer` (`shared/kernel/src/permiso.rs:51-52`), repartidos en
  `modules/usuarios/domain/src/permisos.rs:50-76`.
- Un flyer son dos láminas: la 1 en 4:5 (feed) y la 2 en 9:16 (historia) («Aclarado» 11, línea 82).
- Los topes de caracteres y hashtags por marca, red y formato ya son datos (`reglas_red`, migración 0003).
- Las rutas de publicaciones viven bajo `/v1/empresas/{empresa_id}/publicaciones/…` (`modules/publicaciones/inbound/src/lib.rs:28-45`).
- Un trabajador de Tokio supervisado, acotado y cancelable (ARCH-07), patrón de `apps/api/src/trabajador_publicaciones.rs:1-8`.
- La zona horaria de cada empresa ya se puede leer: `empresas_api::ConsultaEmpresas::zona_horaria` (`America/Lima` por defecto).

**El frontend (`../crm-prototipo/src/modulos/contenido`) ya probó estas reglas de estado** (con `scripts/probar-contenido.mjs`):
- Coordinación solo decide sobre lo que le enviaron: «Solo decides sobre lo que te enviaron» (`estado-espacio.ts:63-64`).
- Aprobar lleva día y hora «(Lima)», no en el pasado, y exige marcar la revisión de 5 puntos (marca y cuenta, texto, imagen con
  permiso, día y hora, enlace o destino) (`componentes/decision-pieza.tsx:34-50`, `lista-revision.tsx:4-10`). La lista de 5 puntos es de
  pantalla: el backend no la guarda.
- Devolver exige un comentario no vacío (`decision-pieza.tsx:62-69`); queda `cambios` con la nota y quién la devolvió
  (`piezas.ts:230-238`). Aprobar deja la pieza `programada` con su fecha (`piezas.ts:220`).
- Qué pasa por Coordinación: «Revisar todo», o por tipo, o por cuenta con permiso (`piezas.ts:107-126`, `reglas-aprobacion.tsx:17-31`). Al
  empezar pasan `flyer`, `leads` y `reel` («decisión del dueño», `piezas.ts:105-107`).
- Lo que falta para poder salir (`loQueFalta`, `piezas.ts:177-192`): al menos una lámina; carrusel de 3 a 10; texto no vacío y de hasta
  2200; hasta 10 hashtags; al menos una cuenta; ninguna cuenta desconectada. Ubicaciones por red: `etiquetas.ts:4-8`.
- Reintentar una salida fallida no vuelve a pedir aprobación (`estado-espacio.ts:116-126`). El calendario por horas marca los
  **choques** (dos piezas a la misma hora) solo como aviso (`piezas.ts:55-61`).

**Cómo publica hoy n8n** (`~/Documentos/N8NPublicaciones`, solo lectura; la máquina de estados se copia):
- Cola con `FOR UPDATE SKIP LOCKED`: toma lo `READY` con hora vencida o `RETRY_WAIT` con `next_attempt_at` vencido, nunca si el modo es
  `paused` (`scripts/build_workflows.py:1401-1418`); cada pedido lleva `idempotency_key` única (`db/schema.sql:136-154`).
- Un intento por fila en `publish_attempt` (modo, solicitud, respuesta, estado) (`db/schema.sql:156-165`). El modo `dry_run` (simulado)
  deja `PUBLISHED_DRY_RUN` con id `dryrun-<id>` sin llamar a nadie (`build_workflows.py:1512-1531`).
- Error **antes** de publicar: `FAILED`, seguro de reintentar; error **en** `media_publish`: `UNKNOWN`, «verificar en Instagram antes
  de reintentar» (`build_workflows.py:4953-4955`). Cada 15 min, lo `UNKNOWN` de más de 5 min se busca entre las últimas publicaciones
  de la cuenta por el comienzo del texto: si está, `PUBLISHED` con su enlace; si no, `RETRY_WAIT` y máximo 3 intentos
  (`build_workflows.py:7867-7925`).
- Límites por red: Instagram, texto ≤ 2200, ≤ 10 láminas, solo JPEG (`build_workflows.py:4818-4822`, `1486-1487`); TikTok, título ≤ 90,
  descripción ≤ 4000, ≤ 35 fotos, siempre `is_aigc` (`build_workflows.py:5911-5929`); TikTok en modo borrador (`MEDIA_UPLOAD`) admite
  5 pendientes cada 24 h (`docs/conectar-meta-tiktok.md:64`). Las historias no se publican por API: se avisa de poner a mano el
  enlace (`build_workflows.py:1475`, `KIND_NOT_LIVE_SQL` en `1533`).
- Programar, publicar ya, desprogramar y cancelar son acciones sobre el destino (`APPLY_SCHEDULE_SQL`, `build_workflows.py:1230-1257`).

## Alcance
**Entra:** aprobar y devolver; las reglas de qué pasa por Coordinación; programar destinos; publicar a su hora con el simulador; la
máquina de estados con reintentos y verificación; las métricas simuladas; el calendario y las listas que lo muestran; los
permisos nuevos; los canales mínimos para tener a dónde publicar (según P13).

**No entra** (cada una, su spec): conectar cuentas reales y OAuth de Meta y TikTok (`integraciones` reales), los adaptadores reales,
publicar reels y videos (no hay productor de videos), anuncios y `cuentas_anuncios`, atribución (conversaciones, registros y ventas
del prototipo), tendencias y aprendizaje, subir piezas a mano (`origen = subida`) y el piloto automático (salvo lo que se decida en
P14).

## Requisitos
1. **[023-R1]** Solo se decide una publicación `por_aprobar`. Decidir una en otro estado devuelve 409 con el estado actual; una publicación de otra empresa o
   inexistente, 404. Dos decisiones a la vez sobre la misma: gana una y la otra recibe 409 (la base lo impone, no el orden de llegada).
   Quien aprueba o fija destinos puede mandar `vistos`: los destinos programados que tenía a la vista, con su hora. Si ya no son
   esos, 409 `destinos_cambiados` y no se guarda nada (issue #136).
2. **[023-R2]** **Aprobar** pasa `por_aprobar → aprobada` y, en una sola transacción corta (ARCH-06), guarda una `publicacion_revisiones`
   (`decision = aprobada`; `revisor_id` = la membresía de quien decide; `enviada_en` = cuándo quedó por aprobar; `decidida_en` = la hora
   del reloj) y deja sus destinos `programada` con su hora. Sin destinos válidos no se aprueba (R5).
3. **[023-R3]** **Devolver** pasa `por_aprobar → con_cambios` y guarda la revisión `devuelta` con la nota. La nota es obligatoria y no
   puede quedar vacía tras recortar espacios (`decision-pieza.tsx:62-69`); el diseño la deja opcional, la regla va en el dominio y en la API.
   Los destinos que ya tuviera pasan a `cancelada`.
4. **[023-R4]** Una revisión es un registro: se agrega y no se cambia ni se borra (sin `UPDATE` ni `DELETE` para `crm_app`). Una publicación puede
   tener varias (devuelta, vuelve, aprobada); no puede haber dos decisiones para el mismo envío a aprobación.
5. **[023-R5]** Para aprobar tiene que poder salir: al menos un destino; todas las láminas con archivo; carrusel de 3 a 10; texto y
   hashtags dentro de los topes de `reglas_red` de cada red de destino (y de los límites de la red, R17); canal `conectado`, de la misma
   marca o de toda la empresa; ubicación válida para el formato y la red (P10); hora no pasada. Si algo falta, 422 con la razón en
   palabras de negocio (las de `loQueFalta`, `piezas.ts:177-192`) y no se escribe nada.
6. **[023-R6]** **Qué pasa por Coordinación:** `aprobacion_formatos` guarda por empresa los formatos que siempre pasan por ella y
   `canales.requiere_autorizacion` los canales cuyo contenido siempre aprueba ella. Quien tenga el permiso las edita; cambiar una regla
   a lo ya enviado no lo mueve (como el prototipo: «Lo ya enviado sigue esperando su decisión»). Lo que cambia la salida directa
   depende de P1 y P16. Valores iniciales: `flyer`, `leads` y `reel` (`piezas.ts:107`); valen mientras la empresa no tenga su fila y la
   fila solo se escribe cuando Coordinación cambia la regla (así una empresa nueva funciona sin sembrar datos).
7. **[023-R7]** El agente sigue sin poder aprobar, devolver ni publicar: no existe ninguna transición suya hacia `aprobada` o
   `con_cambios`, y el trabajador de publicar no existe como herramienta del modelo. Lo prueba un caso que debe fallar (012-R8 se conserva).
8. **[023-R8]** Permisos nuevos (al final de `kernel::Permiso`, repartidos según P4): aprobar y devolver, programar y publicar,
   editar las reglas de aprobación y, según P13, ver y manejar canales. Toda negación pasa por `Acceso::registrar`; lo ajeno es 404;
   sin sesión, 401. Nadie con un permiso de otra empresa lo usa en esta.
9. **[023-R9]** Cada comando (aprobar, devolver, fijar destinos, reintentar, cancelar, cambiar reglas) deja su fila en
   `publicaciones.auditoria` con `Autor` (la persona, o `sistema` para el trabajador), sin textos completos ni datos personales.
10. **[023-R10]** **Destinos.** Un destino es publicación + canal + ubicación, único (el diseño ya lo exige). Quien tenga el permiso
    de programar los fija mientras la publicación no esté `aprobada`; después de aprobada solo se cancelan, se reintentan o se
    reprograman los que aún no salieron (quién los fija antes de aprobar, según P2).
11. **[023-R11]** **Solo sale lo aprobado y a su hora.** El trabajador toma únicamente destinos `programada` con `programada_para ≤ ahora`
    de una publicación `aprobada` en una empresa `activa` y con el canal `conectado`. Con el modo de publicación en `pausado`
    no sale nada y la cola se conserva (n8n `paused`, `build_workflows.py:1406`).
12. **[023-R12]** **Un destino sale una sola vez.** El reclamo es atómico (`FOR UPDATE SKIP LOCKED`, con arriendo y tope por vuelta); dos
    trabajadores o dos vueltas no toman el mismo destino. Si el servicio cae a mitad, el destino con arriendo vencido pasa a
    `sin_confirmar` (no se reenvía a ciegas: R14).
13. **[023-R13]** **Puerto y simulador.** Publicar pasa por un puerto (`PublicarEnRed`) y, aparte, verificar lo incierto y medir. El único
    adaptador es el simulador local: **sin cuentas, sin tokens, sin URL de `graph.facebook.com` ni de `open.tiktokapis.com` en el código**
    (lo vigila una prueba de arquitectura) y sin salida a la red. Arrancar con un modo `en_vivo` falla con un error claro.
14. **[023-R14]** **Máquina de estados del destino** (copiada de n8n; los nombres exactos, según P8): `programada → publicando → publicada |
    fallida | reintento | sin_confirmar`; `reintento → publicando` a su hora; `sin_confirmar → publicada | reintento` tras verificar;
    `fallida` y `cancelada` son finales salvo el reintento manual de una persona con permiso (`fallida → programada`).
    Cada transición es un método con nombre de intención del dominio y no existe ninguna otra.
15. **[023-R15]** **Idempotencia.** El id del destino viaja como clave de idempotencia al puerto. Repetir la entrega con la misma clave
    devuelve el mismo `id_externo` y no crea otra publicación (el simulador lo recuerda), y repetir un comando con el mismo `x-request-id`
    no repite su efecto.
16. **[023-R16]** **Errores.** Un rechazo claro de la red antes de publicar deja `fallida` con su `error` legible, sin secretos ni la respuesta
    cruda. Un resultado incierto deja `sin_confirmar`; la verificación (R14) mira lo publicado recientemente en la cuenta por el
    comienzo del texto (como n8n) y decide `publicada` o `reintento`. Los reintentos tienen tope (P7); al pasarlo, `fallida`.
17. **[023-R17]** **Límites por red** validados antes de llamar a la red, con los números de n8n: Instagram texto ≤ 2200 y ≤ 10 láminas;
    TikTok título ≤ 90, descripción ≤ 4000 y ≤ 35 fotos; Facebook, el texto y las láminas que decida el plan al leer la documentación
    oficial. Se guardan como datos de la red, no dispersos en el código. Hasta confirmarlos con la documentación oficial de Meta y
    TikTok (regla «no inventar»), los de Facebook y la cuota de publicación de Instagram quedan sin fijar.
18. **[023-R18]** **Hora.** `programada_para` se guarda en UTC (`timestamptz`) y se muestra y se pide en la zona horaria de la empresa.
    No se programa en el pasado (el prototipo: «Elige una fecha que no haya pasado»); lo demás (publicar ya, choques, ventanas) según P6.
19. **[023-R19]** **Métricas.** El simulador devuelve números deterministas y no negativos; se guardan en `destino_metricas`, una fila por
    destino y día, y medir dos veces el mismo día no duplica (se reemplaza esa fila). Cuándo y por cuánto tiempo se miden, según P12.
20. **[023-R20]** **Lecturas (CQRS ligero, §8).** Puertos `Leer…` con vistas por SQL directo, sin entidades ni puertos de escritura:
    bandeja por aprobar y devueltas, revisiones de una publicación, destinos con su estado y su error, calendario de una semana por horas
    con los choques marcados, lo que no salió, reglas de aprobación y métricas de un destino. `architecture-tests/tests/consultas.rs`
    sigue en verde.
21. **[023-R21]** **Seguridad.** RLS `por_empresa` en toda tabla nueva, `crm_app` sin `DELETE`; el reclamo entre empresas usa el
    mecanismo `app.trabajador` de notificaciones e `ia`. Ningún secreto en la base ni en trazas (`secreto_ref` nunca se lee aquí);
    el texto de las publicaciones y de los errores de la red se trata como dato no confiable (no se interpreta, se acota y se escapa).
22. **[023-R22]** **Trabajo en segundo plano acotado (ARCH-07).** Un trabajador supervisado con tope por vuelta, espera creciente si
    falla la cola, relanzado si entra en pánico y cortado limpio al apagar; ninguna llamada a la red mantiene una transacción abierta
    ni una conexión reservada (ARCH-06).

## Criterios de éxito
1. `scripts/verificar.sh` en 0.
2. `scripts/e2e.sh` en 0 **sin red real**: el servicio de verdad, con PostgreSQL y Keycloak locales: un pedido produce una publicación
   por aprobar; Coordinación la devuelve con nota; se corrige y se aprueba con hora; el trabajador la publica en el simulador en Instagram,
   Facebook y TikTok; los destinos quedan `publicada` con `id_externo`; las métricas del día existen. Y un canal con falla provocada
   termina `fallida` con su razón, otro `sin_confirmar → publicada` por verificación, y repetir la entrega no duplica.
3. Pruebas de los cinco tipos (plan, §8): unitarias de dominio, casos de uso con dobles, integración con PostgreSQL, aceptación (cada
   `023-R` con su id) y de seguridad; cada regla con su camino que debe fallar.
4. Prueba de arquitectura: ninguna dirección de Meta ni de TikTok en el código y ningún cliente HTTP en el adaptador de publicar.
5. `revisor` (otro modelo) y `verificador` independiente en «ok».

## Decisiones del dueño (2026-12-17): se aprueban las 17 recomendadas
Vale la opción A de P1 a P17. P13 cambió antes de aprobarse (artifact «Planes 023, 024 y 025»): en vez de un módulo `canales`
nuevo, publicaciones lee los canales del módulo de chats por `conversaciones_api::ConsultaCanales` (spec 026), sin permisos
`canales:*`, y esta spec crea solo el módulo `integraciones` (la tabla del diseño, con el token por referencia en `secreto_ref`).

## Por aclarar con el dueño (respondido: ver arriba)
Cada pregunta trae su opción recomendada primero y por qué. Mientras no se respondan, el plan las marca «(depende de P#)» y las tareas
afectadas quedan bloqueadas. Nada de esto está escrito en la spec 012, el diseño ni el frontend, salvo lo que se cita.

**P1 · ¿Todo lo del agente pasa por Coordinación, o una pieza que no la necesita sale directo?** El agente siempre deja `por_aprobar`
(012-R8). El prototipo, en cambio, deja que Marketing programe o publique directo lo que no pasa por Coordinación (`piezas.ts:114-126`,
`salida-pieza.tsx:19-54`), y el diseño tiene `aprobacion_formatos` y `requiere_autorizacion` justo para eso.
- **A (recomendada):** como el prototipo. Si el formato no está en `aprobacion_formatos` y el canal no requiere autorización, quien pidió la pieza
  (con el permiso de programar) la deja salir sin pasar por Coordinación; queda en la auditoría como «aprobada sin revisión» y no escribe
  `publicacion_revisiones` (esa tabla es solo de Coordinación, según el diseño). Porqué: es la regla ya probada y la que da sentido a las
  dos tablas de reglas.
- **B:** todo pasa siempre por Coordinación; `aprobacion_formatos` y `requiere_autorizacion` se guardan y se editan, pero no cambian
  nada todavía. Porqué: es lo más simple y lo más cercano a 012-R8; el costo es que Coordinación aprueba hasta lo que no pidió ver.

**P2 · ¿Quién elige los canales, la ubicación y la hora de salida?** El agente deja la pieza sin destinos. En el prototipo la elige
Marketing antes de enviar y Coordinación solo confirma o cambia la hora (`salida-pieza.tsx:19-54`, `decision-pieza.tsx:34-50`).
- **A (recomendada):** Marketing (o quien pidió) fija destinos y hora mientras la pieza está `por_aprobar`; Coordinación al aprobar puede
  cambiar la hora y quitar destinos, no sumar canales nuevos. Porqué: separa quién prepara de quién decide, igual que hoy.
- **B:** solo Coordinación elige al aprobar. Porqué: una sola pantalla; Marketing deja de ser dueño de su pieza.

**P3 · ¿Una pieza devuelta vuelve al agente?** Hoy `con_cambios` no tiene salida: el dominio solo mueve `Borrador → PorAprobar`.
- **A (recomendada):** la devolución no dispara nada solo. Marketing ve la nota y pide una nueva versión con otro pedido al agente
  (`con_cambios → borrador` al encolarlo, la nota viaja como instrucción y la misma publicación se reescribe, y vuelve a `por_aprobar`).
  Porqué: es lo que hace el prototipo («regenerar» lo inicia Marketing, `estado-espacio.ts:99-105`) y no gasta cupo de IA sin que una
  persona lo pida.
- **B:** devolver encola solo un trabajo del agente con la nota. Porqué: menos pasos, pero gasta cupo sin que nadie lo decida.
- **C:** la devuelta solo se corrige a mano; el agente no la toca. Porqué: no toca la spec 012; no hay pantalla de edición todavía.

**P4 · ¿Qué permisos nuevos y quién los tiene al empezar?** Propuesta de nombres (al final de `Permiso`): `publicaciones:aprobar`
(aprobar y devolver), `publicaciones:programar` (fijar destinos, publicar, cancelar, reintentar) y `publicaciones:reglas` (qué pasa por
Coordinación). Los puede ajustar el Administrador (fase 2), así que esto es solo el reparto inicial.
- **A (recomendada):** `aprobar` y `reglas`: Coordinación de marketing y Administrador. `programar`: Marketing, Coordinación, Gerencia
  y Administrador (los mismos que ya piden). Atención al cliente, ninguno. Porqué: calca 012-14 («aprobar es de Coordinación») y el reparto
  del prototipo.
- **B:** igual, pero Gerencia también aprueba. Porqué: Gerencia ve todo y puede destrabar si Coordinación no está.
- **C:** un solo permiso `publicaciones:decidir` para aprobar y programar. Porqué: menos permisos; pierde poder dar a Marketing
  «programar» sin dar «aprobar».

**P5 · ¿Puede Coordinación aprobar lo que ella misma pidió?** El prototipo no lo impide.
- **A (recomendada):** sí. Porqué: Coordinación también produce contenido y es quien decide; la auditoría deja quién pidió y quién aprobó.
- **B:** no; otra persona con el permiso de aprobar (el Administrador cuenta). Porqué: dos pares de ojos; en una empresa con una sola
  coordinadora la bloquea.

**P6 · Horarios.** El prototipo pide hora de Lima, no en el pasado, ofrece «Publicar ahora» y marca los choques solo como aviso.
- **A (recomendada):** igual que el prototipo: cualquier hora desde ahora en la zona de la empresa; sin hora = «ahora»; los choques
  (misma cuenta y misma hora) solo avisan. Porqué: es la regla ya probada y no inventa ventanas.
- **B:** además, horas permitidas por empresa (por ejemplo, nada de madrugada) en una tabla nueva. Porqué: evita publicaciones a
  deshoras, pero ninguna fuente lo pide.
- **C:** además, un choque bloquea. Porqué: nunca dos piezas a la misma hora en una cuenta; Marketing no podría programar dos a la vez.

**P7 · Reintentos.** n8n reintenta solo lo `UNKNOWN` ya verificado (hasta 3 intentos) y deja `FAILED` lo demás; ahí lo reintenta una
persona (`build_workflows.py:1230-1257`, `7895`).
- **A (recomendada):** copiar n8n: rechazo claro = `fallida` (la reintenta una persona con permiso de programar); resultado incierto =
  `sin_confirmar`, se verifica a los 5 minutos y, si no salió, `reintento` hasta 3 intentos en total. Porqué: es lo que ya funciona y
  nunca duplica una publicación.
- **B:** A, más reintento automático con espera creciente de los errores pasajeros (red caída, 5xx, límite de la red), con tope de 3.
  Porqué: menos trabajo manual; el simulador no sabe qué errores reales llegarán, y reintentar a ciegas arriesga duplicar.

**P8 · ¿Se amplían los estados del destino?** El diseño solo tiene `programada, publicada, fallida`; copiar n8n pide más.
- **A (recomendada):** ampliar el CHECK a `programada, publicando, reintento, sin_confirmar, publicada, fallida, cancelada`, con las columnas
  `intentos`, `siguiente_intento_en` y `arrendado_hasta`. Porqué: la máquina de estados queda a la vista y consultable (por ejemplo,
  «lo que no salió» y «lo que no se sabe si salió»).
- **B:** mantener los 3 estados del diseño y llevar el detalle (reintento, incierto, cancelada) en una tabla `destino_intentos`.
  Porqué: no toca el diseño aprobado; las consultas del calendario se complican.

**P9 · Forma del simulador.**
- **A (recomendada):** un adaptador dentro del proceso (`PublicadorSimulado`), determinista: `id_externo` y enlace derivados de la clave,
  con fallos provocados por configuración (por canal: rechazar, incierto, límite) para las pruebas y el E2E. Porqué: sin puertos ni
  procesos nuevos; prueba toda la máquina de estados.
- **B:** un servidor HTTP falso local (Axum) que imita la forma de las respuestas de Meta y TikTok, y un adaptador HTTP que lo llama.
  Porqué: ejercita ya el cliente HTTP real; pero escribe un cliente de Meta y TikTok antes de tiempo (lo que R13 evita).
- **C:** como el «dry run» de n8n: marcar publicada con `dryrun-<id>` sin simular fallos. Porqué: lo mínimo; no prueba reintentos ni
  verificación.

**P10 · Ubicaciones por red y TikTok.** El prototipo dice que TikTok solo sale como `reel` (`etiquetas.ts:7`); n8n lo publica como fotos
y carruseles (`build_workflows.py:1498-1500`); el agente de esta fase solo produce imágenes (carrusel, post y flyer), no videos. n8n
no publica historias por API.
- **A (recomendada):** en esta fase, Instagram y Facebook: `feed` e `historia`; TikTok: fotos como n8n, guardadas como ubicación `feed`.
  La historia sale simulada con el aviso «enlace a mano» de n8n. `reel` queda para la spec de videos. Porqué: es lo único que el agente
  puede producir y lo que n8n ya hace.
- **B:** como el prototipo: TikTok solo `reel`, así que TikTok no sale hasta la spec de videos. Porqué: respeta el prototipo; deja TikTok sin uso.
- **C:** A, pero sin `historia` hasta que haya un camino real para el enlace. Porqué: n8n no la automatiza.

**P11 · Modo de TikTok.** n8n usa por defecto el modo borrador (`MEDIA_UPLOAD`: llega a la bandeja del creador, que debe pulsar «publicar»;
sin auditoría, 5 pendientes cada 24 h) y el directo solo con auditoría (`conectar-meta-tiktok.md:62-71`).
- **A (recomendada):** simular el modo borrador: el destino queda `publicada` con el aviso «enviado a la bandeja de TikTok», como n8n
  (`build_workflows.py:5962`), y el simulador aplica el tope de 5 por 24 h como `límite de la red`. Porqué: es lo que se podrá
  usar primero con cuentas reales.
- **B:** simular la publicación directa. Porqué: más simple; pero exige una auditoría de TikTok que no existe.

**P12 · Métricas.** `destino_metricas` es por día; n8n las pensaba a las 24 h y a los 7 días (`conectar-meta-tiktok.md:35`).
- **A (recomendada):** medir cada día durante 7 días desde que sale (cubre las marcas de 24 h y 7 días), de forma idempotente. Porqué:
  una fila por día es como está el diseño y el costo es mínimo con el simulador.
- **B:** solo a las 24 h y a los 7 días (dos filas). Porqué: calza con n8n, y deja huecos en las series diarias.
- Nota: el prototipo también muestra conversaciones, registros y ventas por pieza; eso es atribución y queda fuera de esta spec.

**P13 · Canales: ¿módulo propio y quién los crea?** `canales` e `integraciones` no existen todavía y no son de `publicaciones`.
- **A (recomendada):** un módulo nuevo `canales` (esquema `canales`, sus cinco crates), con `canales` e `integraciones` (sin
  `cuentas_anuncios` ni la columna `cuenta_anuncios_id`, que llegan con anuncios) y su API `canales_api::ConsultaCanales`; publicaciones los
  lee solo por esa API. En esta fase el Administrador crea y desconecta canales **simulados** (id externo `sim-…`) con el permiso
  `canales:manejar`; conectarlos de verdad llega con OAuth. Porqué: respeta ARCH-04 y el diseño (`@canales` es su propio grupo); sin esto no hay
  a dónde publicar.
- **B:** las dos tablas dentro de `publicaciones`. Porqué: un módulo menos; mezcla propiedad de datos que el diseño separa y que
  WhatsApp y anuncios también usarán.
- **C:** como A, pero sin pantalla ni rutas para crear canales: solo datos de prueba cargados por script. Porqué: menos código; en uso
  real nadie podría crear un canal.

**P14 · ¿Entra `metas_publicacion` (la meta del mes por cuenta)?** El prototipo la usa para el cumplimiento por marca y el piloto automático
(`piezas.ts:77-83`, `piloto-automatico.tsx`).
- **A (recomendada):** no; va con el piloto automático en su spec. Porqué: no hace falta para aprobar ni publicar.
- **B:** sí, solo de lectura: cuántas piezas salieron o están programadas en el mes frente a la meta. Porqué: Coordinación lo ve en su panel.

**P15 · Avisos por correo.** El prototipo solo avisa en pantalla (`aviso-decision.tsx`). Un aviso nuevo toca `notificaciones-api` (compartido).
- **A (recomendada):** ninguno en esta spec; se ven en la bandeja y en «lo que no salió». Porqué: menos piezas compartidas; los avisos de
  cupo (014) ya existen aparte.
- **B:** correo a quien pidió cuando devuelven, y a Coordinación cuando un destino queda `fallida` o `sin_confirmar`. Porqué: nadie
  se entera si no entra a mirar.

**P16 · «Revisar todo».** El prototipo tiene un interruptor general (`forma: aprobacion`, `reglas-aprobacion.tsx:22-30`) aparte de los
tipos. El diseño solo tiene `aprobacion_formatos`.
- **A (recomendada):** una fila por empresa en una tabla nueva `aprobacion_reglas(revisar_todo)`; al apagarlo vuelven los formatos
  que había. Porqué: calca el prototipo sin perder lo elegido por tipo.
- **B:** «revisar todo» = los 5 formatos dentro de `aprobacion_formatos`. Porqué: sin tabla nueva; al apagarlo se pierde la elección por tipo.

**P17 · Si suspenden a quien aprobó antes de la hora de salida, ¿la publicación sale?** El agente de 012 vuelve a comprobar el permiso de quien pidió antes
de escribir (`plan.md` de 012, §7). Aquí lo aprobado ya quedó registrado en `publicacion_revisiones`.
- **A (recomendada):** sale igual: lo que se aprobó mientras había permiso queda aprobado, y Coordinación puede cancelar el destino. Porqué: una
  aprobación es un hecho con fecha y quien la dio; si dependiera de que su autor siga activo, un permiso quitado a las 4 p. m. pararía lo programado de la
  semana sin que nadie lo vea.
- **B:** el trabajador vuelve a comprobar que quien aprobó todavía puede aprobar; si no, el destino se cancela con su motivo y queda en la auditoría.
  Porqué: nadie con el permiso retirado hace salir nada; el costo son salidas canceladas por cambios de equipo.
