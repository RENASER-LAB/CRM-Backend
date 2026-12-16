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
  empresa): repetirlo es 409 `ya_existe`, el mismo trato que el teléfono de una línea.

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
    `crm_app` no puede escribir esas columnas.

## Fuera de alcance
La conexión real con Meta o TikTok, la clave foránea de `integracion_id` y `cuenta_anuncios_id`, los permisos por marca de cada
persona (spec 019) y las metas de publicación.
