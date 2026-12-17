# Spec 026 · Canales de redes (módulo conversaciones)

**Estado:** pedida por el dueño el 2026-12-16 y acordada con la sesión del agente de publicaciones (spec 023). **Rama:**
`feature/canales-api`, sobre `feature/fase-3-chats` (PR #29; al entrar a `main`, se junta con `git merge origin/main`).

## Qué y por qué
La tabla `conversaciones.canales` es la del diseño (`docs/bd/modelo.txt`) y sirve a **todas** las plataformas: el número de WhatsApp
de chats y las cuentas de Facebook, Instagram y TikTok donde se publica. Hoy solo tiene las columnas que usa chats y solo se escribe
por `…/lineas` (WhatsApp). Esta pieza la completa y expone los canales de redes: una API pública para los otros módulos
(`conversaciones-api`) y las rutas del Administrador. **No hay un módulo `canales` aparte**: publicaciones (spec 023) los lee solo
por esta API.

## Decisiones (del pedido del dueño; lo que no está aquí se pregunta)
- **D1:** migración nueva de conversaciones (`0003`) que suma a `canales`: `marca_id` (con clave foránea a `empresas.marcas`, por
  empresa: no admite una marca de otra empresa), `requiere_autorizacion` (`boolean NOT NULL DEFAULT false`), `integracion_id` y
  `cuenta_anuncios_id` (`uuid` nulos, **sin** clave foránea: la agrega después el dueño de esas tablas) y `version` (para editar sin
  pisar a otro). Lo que ya existe: si la línea de WhatsApp tiene marca, se copia al canal. Desde ahora crear o editar una línea
  mantiene `canales.marca_id` igual a la de la línea, en la misma transacción.
- **D2:** `CanalId` ya está en `kernel` (lo trajo chats, con el patrón de `ContactoId` y `MarcaId`): no se toca.
- **D3:** `conversaciones-api` suma `ConsultaCanales` (`de_marca`, `canal`) y `CanalPublico`, con `Plataforma` y `EstadoCanal`. Sin
  actor: quien llama ya decidió el permiso. Cada operación es UNA sentencia fijada a la empresa (seguridad por fila); `de_marca`
  trae hasta 200.
- **D4:** rutas del Administrador (`chats:administrar`): `GET …/canales` (filtros `plataforma` y `marca_id`), `POST …/canales`
  (`facebook`, `instagram` o `tiktok`; WhatsApp sigue por `…/lineas`) y `PATCH …/canales/{c}` con `version` (nombre, marca, estado y
  `requiere_autorizacion`). `integracion_id` y `cuenta_anuncios_id` se ven pero no se escriben aquí: son de la pieza de Meta.
- **D5:** cada cambio deja su fila en `conversaciones.auditoria` (entidad `canal`), en la misma transacción.
- **D6:** un canal de WhatsApp no se edita por `PATCH …/canales`: su nombre y su marca viven también en la línea y se editan por
  `…/lineas/{l}` (422 con campo `canal`). Así no hay dos puertas para lo mismo.
- **D7:** `(plataforma, id_externo)` es único en toda la base, como en el diseño (una cuenta de Meta o TikTok es de una sola
  empresa): repetirlo en la misma empresa es 409 `ya_existe`, el mismo trato que el teléfono de una línea. Si la cuenta ya es de OTRA
  empresa, el Administrador recibe 409 `alta_no_disponible` (no se le cuenta que existe en otra) y admin-plataforma, 409
  `ya_existe_en_otra_empresa` (017, D16; issue #28).

## Requisitos
- **026-R1** La migración 0003 deja `canales` con las columnas de D1 y copia la marca de las líneas existentes (las que apuntan a una
  marca que existe). `crm_app` solo actualiza `nombre`, `marca_id`, `estado`, `requiere_autorizacion` y `version`.
- **026-R2** `ConsultaCanales::de_marca(empresa, marca)` devuelve los canales de esa marca (hasta 200, por nombre) y
  `ConsultaCanales::canal(empresa, canal)` uno solo (`None` si no es de la empresa). Una sola sentencia cada una.
- **026-R3** `GET …/canales` lista los canales de la empresa (hasta 200, por plataforma y nombre), con filtros `plataforma` y `marca_id`.
- **026-R4** `POST …/canales` crea un canal de Facebook, Instagram o TikTok: `plataforma`, `nombre`, `id_externo`, `marca_id`
  (opcional, de la empresa) y `requiere_autorizacion` (por defecto `false`). Nace `conectado`.
- **026-R5** `PATCH …/canales/{c}` con `version` cambia nombre, marca (`null` la quita), estado y `requiere_autorizacion`; sin nada
  que cambiar, 422; versión vieja, 409 `conflicto_version`.
- **026-R6** Todo exige `chats:administrar`; escribir exige la empresa activa (409 `empresa_suspendida`).
- **026-R7** Los canales no se borran: se desconectan (arquitectura §7).
- **026-R8** Editar una línea de WhatsApp (`PATCH …/lineas/{l}`) sube `lineas_whatsapp.version`, **no** `canales.version`, aunque también
  cambie la marca o el nombre de su canal: cada tabla tiene su propia versión y cada ruta exige la suya. `canales.version` solo la sube
  el `PATCH …/canales/{c}` de una red social. Quien lea un canal de WhatsApp por la API pública no debe usar `version` para detectar
  que cambió.

## Escenarios de aceptación
1. **[026-A1]** Dada una línea de WhatsApp con marca, cuando se crea o se edita su marca, entonces su canal tiene esa misma `marca_id`.
2. **[026-A2]** Dado un Administrador, cuando crea un canal de Facebook con marca y `requiere_autorizacion`, entonces 201, nace
   `conectado`, la lista lo trae y deja su fila de auditoría `crear`/`canal`.
3. **[026-A3]** Dado un canal sin `requiere_autorizacion` en el pedido, entonces queda en `false`.
4. **[026-A4]** Dado un `POST` con plataforma `whatsapp` o desconocida, entonces 422 con campo `plataforma`.
5. **[026-A5]** Dado un canal existente, cuando se crea otro con la misma plataforma e `id_externo`, entonces 409 `ya_existe`.
6. **[026-A6]** Dada una marca que no es de la empresa (inexistente o de otra empresa), cuando se crea o se edita un canal con ella,
   entonces 422 con campo `marca_id`.
7. **[026-A7]** Dado un canal, cuando se edita nombre, marca, estado y `requiere_autorizacion` con su versión, entonces 200, la
   versión sube y la auditoría `editar` guarda lo de antes y lo de ahora.
8. **[026-A8]** Dada una versión vieja, entonces 409 `conflicto_version` y nada cambia.
9. **[026-A9]** Dado un canal de WhatsApp, cuando se le hace `PATCH …/canales`, entonces 422 con campo `canal`.
10. **[026-A10]** Dado un `PATCH` sin nada que cambiar, entonces 422.
11. **[026-A11]** Dada la lista con `plataforma` y con `marca_id`, entonces solo trae los que coinciden; WhatsApp aparece en la lista.
12. **[026-A12]** Dada una empresa suspendida, cuando se crea o se edita un canal, entonces 409 `empresa_suspendida`.
13. **[026-A13]** Dado `ConsultaCanales`, cuando se pide `de_marca` y `canal`, entonces trae los canales de la empresa con
    `integracion_id`, y con otra empresa devuelve vacío y `None`.
14. **[026-A14]** Dados 250 canales de una marca, cuando se pide `de_marca`, entonces vienen 200 en UNA sentencia de lectura; `canal`
    también es una sola.
15. **[026-A15]** Seguridad: sin `chats:administrar` (también Atención al cliente, que atiende chats) el `GET`, el `POST` y el `PATCH`
    son 403 y no cambian nada.
16. **[026-A16]** Seguridad: el Administrador de otra empresa recibe 404 en las rutas de esta, y un canal de otra empresa por el
    `PATCH` de la suya es 404; la lista y la API pública no muestran canales ajenos, ni con la seguridad por fila sola.
17. **[026-A17]** Seguridad: `integracion_id`, `cuenta_anuncios_id` o `version` en el cuerpo del `POST` no se aceptan (422/400) y
    `crm_app` no puede escribir esas columnas, ni con `UPDATE` ni al insertar un canal (`42501`; migración `0005`).

## Encolar una plantilla para otro módulo (`EncolarPlantilla`)
Lo pide la fase 5 (recordatorios y confirmación del QR, spec de la otra sesión). Va en el mismo módulo y la misma rama, en
`conversaciones-api`; lo implementa `ServicioComandosBot`, el mismo servicio de la cola de salida.

- **D8:** `EncolarPlantilla::encolar(empresa, marca, telefono, plantilla, variables) -> MensajeId`. Sin actor: quien llama ya decidió.
- **D9:** elige el número de la marca: su canal de WhatsApp **conectado** más antiguo (`creado_en`, y `id` si empatan). Sin ninguno,
  `SinNumero`. La plantilla se busca **por nombre** en ese número y tiene que estar `aprobada` (si no, `PlantillaNoDisponible`); si hay
  varios idiomas aprobados, va el primero por idioma. No salta a otro número: un recordatorio sale siempre del mismo.
  **Riesgo conocido:** como el número es «el más antiguo conectado», si el equipo desconecta ese número, los recordatorios siguientes
  salen de otro (y las plantillas aprobadas en uno no lo están en el otro: pasarían a `PlantillaNoDisponible`). Mejora futura: un
  «número principal» de la marca que se elija a propósito, en vez de deducirlo por antigüedad.
- **D10:** busca o crea el contacto por teléfono (`contactos-api`; si no es internacional, `TelefonoInvalido`) y abre o reutiliza su chat
  abierto en ese número (uno resuelto abre otro). Un chat nuevo entra como los demás (`esperando`; antes entraba con el bot, retirado el 2026-12-17). Enviar una plantilla **no
  abre la ventana de 24 h**: solo la abre lo que responde la persona.
- **D11:** el mensaje es de autor `sistema`, tipo `plantilla`, con el cuerpo de la plantilla y sus `variables` (un arreglo JSON de
  textos en la columna nueva `mensajes.variables`; hasta 20, de 1 a 1024 caracteres). Va a la cola de salida; quien la envíe (el envío real se escribirá al conectar WhatsApp) aplicará las variables. (Antes la leía el bot por
  `MensajeParaEnviar` y `SalidaDelBot`: retirados el 2026-12-17.) Migración `0004`: `mensajes_solo_equipo` deja
  que un mensaje del `sistema` lleve su estado de entrega (que confirmará quien envíe), y suma `variables`.
- **D12:** auditoría `encolar_plantilla` como `sistema`, en la misma transacción, con ids y cantidad de variables; nunca el teléfono
  ni los valores. Primero se elige el número y la plantilla y, solo si existen, se busca o crea el contacto: un pedido que va a fallar
  no crea contactos.
- **D13:** idempotencia **opcional por clave**. La firma queda
  `encolar(empresa, marca, telefono, plantilla, variables, clave: Option<&str>)` (la clave va al final: es lo opcional y así no
  mueve a los demás). Con `Some(clave)`, el mismo par (empresa, clave) devuelve siempre el mismo `MensajeId` y no encola otro; la
  clave identifica el pedido, así que un reintento con otro teléfono o variables devuelve el mensaje original (y sin volver a
  buscar contacto, número ni plantilla, así que responde igual aunque el número ya se haya desconectado). Con `None` **no es
  idempotente**, como antes: dos llamadas dejan dos mensajes y quien reintenta debe guardar el `MensajeId`. La clave tiene de 1 a 200
  caracteres, sin caracteres de control (`ClaveInvalida`). Se guarda en la columna nueva `mensajes.clave_sistema` (migración `0005`),
  **no** en `id_externo`: esa es de los `wamid` de Meta, y mezclarlas haría chocar una clave con un id de WhatsApp. Solo un
  mensaje del `sistema` la lleva (CHECK) y es única por empresa (índice único parcial `mensajes_clave_sistema_unica`). Dos pedidos a la
  vez con la misma clave los resuelve ese índice, no una lectura previa: el que llega segundo no inserta (`ON CONFLICT … DO NOTHING`),
  deshace su transacción (también el chat que había tocado) y devuelve el id del que ganó. El reintento no audita otra vez.
- **D14:** errores: `SinNumero`, `PlantillaNoDisponible`, `TelefonoInvalido`, `Almacen` y, además, `EmpresaNoExiste`,
  `EmpresaSuspendida` (no se encola en una empresa suspendida) y `VariablesInvalidas`.

- **D15:** una variable no lleva salto de línea, tabulación ni más de 4 espacios seguidos (si no, `VariablesInvalidas`): Meta rechaza al
  enviar un parámetro así con el error `(#100) Invalid parameter … Param text cannot have new-line/tab characters or more than 4
  consecutive spaces` (o `132018`, «Template validation error»). La regla vive solo en `VariableDePlantilla`; el resto de los textos
  del módulo sí aceptan el salto de línea y la tabulación. **Fuente:** la documentación oficial de Meta lista el `132018` («There's an
  issue with the parameters in your template») pero **no escribe esta regla** de forma expresa
  (<https://developers.facebook.com/documentation/business-messaging/whatsapp/support/error-codes>); el texto exacto sale del error
  que devuelve la propia API de Meta, reportado en foros y soporte de proveedores
  (<https://help.datacrazy.io/en/articles/10670783-error-132018-invalid-parameters-in-template-whats-app-api>,
  <https://community.n8n.io/t/400-bad-request-using-whatsapp-templates-values-seems-to-not-be-valid/168096>). Pendiente: que el dueño
  la confirme con una plantilla real de Meta; mientras tanto la regla es conservadora (rechazar de más es mejor que un envío fallido).

### Escenarios de aceptación
18. **[026-A18]** Dada una marca con dos números de WhatsApp, cuando se encola «recordatorio» con dos variables, entonces el mensaje
    del sistema queda en la cola del primer número (el más antiguo), con sus variables y su auditoría `encolar_plantilla` como
    `sistema`; encolarlo otra vez deja otro mensaje y el mismo contacto.
19. **[026-A19]** Dada una marca sin número conectado, o una plantilla que no está aprobada en el primer número, cuando se encola,
    entonces `SinNumero` o `PlantillaNoDisponible`, no queda mensaje ni se crea el contacto.
20. **[026-A20]** Dado un teléfono que no es internacional, o variables que no cumplen su regla, entonces `TelefonoInvalido` o
    `VariablesInvalidas` y no queda nada.
21. **[026-A21]** Seguridad: dada una empresa suspendida, inexistente o una marca de otra empresa, entonces `EmpresaSuspendida`,
    `EmpresaNoExiste` o `SinNumero`, y no queda nada.
22. **[026-A22]** (cambia el 2026-12-17) Dado un mensaje encolado, entonces queda como mensaje del `sistema`, tipo `plantilla`, en el número de la marca, con el cuerpo de
    la plantilla y sus variables y su fila `pendiente` en la cola de salida; el chat del contacto queda `esperando` sin abrir la ventana de 24 h. Un mensaje del
    equipo entra a la cola sin variables.
23. **[026-A23]** Dado un contacto con un chat abierto en ese número, cuando se encola, entonces usa ese chat y no abre otro; con el
    chat resuelto abre uno nuevo; en los dos casos no cambia `ultimo_mensaje_contacto_en` (no se abre la ventana de 24 h).
24. **[026-A24]** Seguridad: la auditoría de lo encolado no guarda el teléfono ni las variables, y `crm_app` no puede cambiar las
    variables ni el cuerpo de un mensaje ya guardado (solo el estado de entrega y el id externo).
25. **[026-A25]** Dada una clave, cuando se encola dos veces con ella (o doce a la vez), entonces el mismo `MensajeId`, un solo mensaje,
    una sola salida, un solo chat y una sola auditoría; otra clave, ninguna, u otra empresa dan otro mensaje; una clave de más de 200
    caracteres o vacía es `ClaveInvalida`. Seguridad: la base solo admite la clave en un mensaje del `sistema` y no la repite en la
    empresa.
26. **[026-A26]** Seguridad: dada una cuenta (plataforma e `id_externo`) de la empresa Y, cuando el Administrador de X la da de alta,
    entonces 409 `alta_no_disponible` (sin decir que existe en otra empresa) y no se crea nada; admin-plataforma recibe 409
    `ya_existe_en_otra_empresa`; repetir una cuenta de su propia empresa sigue siendo 409 `ya_existe` (A5).

## Fuera de alcance
La conexión real con Meta o TikTok, la clave foránea de `integracion_id` y `cuenta_anuncios_id`, los permisos por marca de cada
persona (spec 019) y las metas de publicación.
