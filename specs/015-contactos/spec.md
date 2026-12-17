# Spec 015 · Fase 3, pieza 1: contactos

**Estado:** decidida por el dueño el 2026-12-15 (plan «Fase 3» aprobado en un artifact,
https://claude.ai/artifact/PyGdBHwyLzHZYD51z5ttKj). **Rama:** `feature/fase-3-contactos`, sobre
`feature/fase-2-permisos`.

## Qué y por qué
Los chats, el seguimiento y los eventos de las fases siguientes necesitan una sola ficha por persona interesada. Este
módulo es esa ficha: **una persona por empresa**, con sus teléfonos, correos e id de WhatsApp, y si aceptó o dejó de
aceptar que le escriban. Reemplaza los contactos de prueba del frontend (`../crm-prototipo`) y es la base de `chats` y
`seguimiento`, que llegan después y lo usan por su API pública.

## Decisiones del dueño (2026-12-15)
- **D1:** módulo `contactos` de cinco crates (`api`, `domain`, `application`, `inbound`, `outbound`), esquema propio
  `contactos` con su registro de migraciones de SQLx (ARCH-04), seguridad por fila con `FORCE` por `empresa_id`, `crm_app`
  con mínimo privilegio y CQRS ligero (arquitectura §8).
- **D2:** tres tablas, con la forma de `docs/bd/modelo.txt`: `contactos` (una persona por empresa), `contacto_identidades`
  (teléfono E.164 único por empresa, correo e id de WhatsApp) y `consentimientos` (acepta o retira, con historial).
- **D3:** permisos nuevos en `kernel::Permiso`: `contactos:ver` y `contactos:manejar`.
  Administrador: los dos. Gerencia, Marketing, Coordinación de marketing y Atención al cliente: ver. Atención al cliente y
  Coordinación de marketing: también manejar. La migración de `usuarios` se los da al Administrador de las empresas que ya
  existen (hallazgo del revisor de la pieza A).
- **D4:** rutas `/v1/empresas/{e}/contactos`: lista paginada por cursor con búsqueda, ver uno con sus identidades y su
  consentimiento vigente, crear (si el teléfono ya existe: 409 y no se duplica), editar con versión y registrar
  consentimiento.
- **D5:** API pública `contactos-api` para `chats` y `seguimiento`: buscar o crear un contacto por teléfono (idempotente) y
  leer su resumen. Sin actor: quien llama ya decidió el permiso.
- **D6:** cada cambio deja su fila en `contactos.auditoria`, en la MISMA transacción, con `kernel::EventoAuditoria` y
  `plataforma::auditoria` de la pieza C de la fase 2 (spec 013, D3).

## Forma de los datos
- **Contacto:** `nombre` (opcional, 2 a 120 caracteres), documento opcional (`tipo_documento` ∈ `dni`, `ce`, `pasaporte`
  y `numero_documento`, los dos o ninguno, único por empresa), `version` y fechas.
- **Identidad:** `tipo` ∈ `telefono`, `whatsapp_id`, `email` (así lo dice `modelo.txt`; al crear, el campo se llama `correo`); `valor`; `es_principal`. El valor es único por empresa y tipo.
  El teléfono va en E.164 (`+51987654321`); el correo, en minúsculas.
- **Consentimiento:** `finalidad` ∈ `promociones`, `recordatorios`, `reclutamiento`; `canal` ∈ `whatsapp`, `email`,
  `llamada`; `otorgado` (falso es una baja); `fuente` (de dónde salió, texto corto) y `registrado_en` (lo pone el
  servidor). Es un historial: solo se agregan filas. El **vigente** de cada par (finalidad, canal) es el último.

## Requisitos
- **015-R1** El módulo `contactos` tiene sus cinco crates, su esquema, su migración y su registro propio
  (`contactos._sqlx_migrations`). Las tres tablas llevan seguridad por fila con `FORCE` por `empresa_id`; `crm_app` no es
  dueño y sobre `contactos` solo tiene `SELECT`, `INSERT` y `UPDATE` de nombre, documento, versión y fecha de cambio (no del id, la empresa ni la
  fecha de creación), y `SELECT` e `INSERT` sobre las identidades, los
  consentimientos y la auditoría: nada se borra ni se corrige a escondidas.
- **015-R2** `contactos:ver` y `contactos:manejar` entran al catálogo (`kernel::Permiso` y `usuarios.permisos`, que una
  prueba compara) y los roles base nacen con los permisos de D3. La migración 0007 de `usuarios` los da a los roles de las
  empresas que ya existen, el Administrador incluido.
- **015-R3** Crear un contacto exige al menos una identidad; el teléfono se valida como E.164. Un teléfono, correo o id de
  WhatsApp que ya existe en la empresa da 409 `ya_existe` y no deja ninguna fila nueva, ni siquiera de contacto.
- **015-R4** Listar es por cursor (`despues`, `limite`) y busca por nombre (`q`, sin distinguir mayúsculas) o por los
  dígitos del teléfono. Los caracteres especiales de `q` valen como texto, nunca como SQL ni como comodines.
- **015-R5** Ver un contacto trae sus identidades y el consentimiento vigente de cada (finalidad, canal).
- **015-R6** Editar (`PATCH`) exige `version`; una versión vieja es 409 `conflicto_version` y dos ediciones a la vez con la
  misma versión dejan una ganadora. `nombre: null` lo quita; no mandarlo lo deja igual.
- **015-R7** Registrar un consentimiento agrega una fila con la hora del servidor; nunca cambia ni borra las anteriores y el
  vigente pasa a ser el último. Un valor fuera de las listas es 422.
- **015-R8** Sin token, 401. Con token pero sin el permiso, 403. Una empresa o un contacto que no son de quien pregunta,
  404. Una empresa suspendida solo la lee admin-plataforma y nadie la cambia (409 `empresa_suspendida`; un miembro recibe 404, como en usuarios). Cada negación queda en las
  trazas.
- **015-R9** Una empresa no ve ni escribe contactos de otra, tampoco directo en la base: la seguridad por fila lo impide y
  una clave foránea rechaza un contacto de otra empresa en una identidad o un consentimiento.
- **015-R10** `contactos-api` ofrece buscar o crear por teléfono (idempotente, también con dos pedidos a la vez) y leer el
  resumen de un contacto. No recibe un actor y no consulta las tablas de otros módulos (ARCH-04).
- **015-R11** CQRS ligero: las consultas usan puertos de lectura y SQL directo, y la prueba de arquitectura vigila los
  archivos de consultas de `contactos` como los de empresas y usuarios.
- **015-R12** Cada cambio (crear, editar, registrar consentimiento y buscar o crear por la API) deja su fila de auditoría
  en la misma transacción; si el cambio falla no queda fila y si la fila falla no se guarda el cambio.
- **015-R13** Cada ruta nueva tiene su tope de viajes a PostgreSQL en `apps/api/tests/sentencias.rs`.
- **015-R14** Las entradas hostiles (texto con comillas, `%`, `_`, caracteres de control, ceros a la izquierda, unicode, valores
  larguísimos) se rechazan o se tratan como texto; nunca llegan al SQL sin parametrizar.
- **015-R15** La auditoría de un consentimiento anota la finalidad, el canal y si acepta; nunca la `fuente`, que es texto libre
  y podría traer datos personales.
- **015-R16** El documento es opcional y se valida por su tipo, en el dominio y con un CHECK en la base: `dni`, 8 dígitos; `ce`
  (carné de extranjería), de 9 a 12 letras o dígitos; `ruc`, 11 dígitos; `pasaporte`, de 6 a 12 letras o dígitos. Va en
  mayúsculas y no se repite en la empresa.
- **015-R17** Un contacto ya creado puede agregar y quitar un teléfono, un correo o un id de WhatsApp
  (`POST …/contactos/{c}/identidades` y `DELETE …/contactos/{c}/identidades/{i}`), con `contactos:manejar`, con la `version` del
  contacto (que sube) y con auditoría de etiquetas sin valores. Siempre queda al menos una identidad y un valor repetido en la
  empresa da 409. Al quitar la principal de un tipo, la más antigua de ese tipo pasa a ser la principal.
- **015-R18** `contactos-api` lee por lotes: `resumenes(empresa, &[ContactoId])` devuelve los resúmenes en UNA sentencia, con un
  tope de ids; los que no son de la empresa no salen.

## Escenarios de aceptación
1. **[015-A1]** Dado un Administrador, cuando crea un contacto con teléfono `+51987654321`, nombre y correo, entonces
   responde 201 con `Location`, versión 1 y sus dos identidades, las dos principales (ordenadas por tipo: `email`, `telefono`).
2. **[015-A2]** Dado un contacto con ese teléfono en la empresa, cuando se vuelve a crear con el mismo teléfono, entonces 409
   `ya_existe` y el número de contactos de la empresa no cambia. Lo mismo con un correo repetido.
3. **[015-A3]** Dado un teléfono sin `+`, con letras o de más de 15 dígitos, cuando se crea, entonces 422 con `campo`
   `telefono`; sin ninguna identidad, 422 con `campo` `identidades`.
4. **[015-A4]** Dada una empresa con 5 contactos, cuando se listan de a 2 con `despues`, entonces salen 2, 2 y 1, sin repetir
   ni saltar, y la última página no trae `siguiente`.
5. **[015-A5]** Dada la búsqueda `q=rosa` y luego `q=98765`, entonces salen el contacto de nombre Rosa y el del teléfono que
   contiene esos dígitos, y `q=%` o `q=_` o `q='; DROP TABLE contactos.contactos; --` no devuelven todo ni rompen nada.
6. **[015-A6]** Dado un contacto con consentimientos, cuando se pide, entonces trae sus identidades y, por cada (finalidad,
   canal), solo el último consentimiento.
7. **[015-A7]** Dado un contacto en versión 1, cuando se edita con `version: 1` entonces queda en la 2; con `version: 1` otra
   vez, 409 `conflicto_version`; con `nombre: null` se quita el nombre; con un documento sin número, 422.
8. **[015-A8]** Dado un contacto, cuando se registra que acepta y después que retira el mismo (finalidad, canal), entonces
   hay dos filas en la base, el vigente es la baja y la fila de aceptación sigue intacta.
9. **[015-A9]** Dado un Gerencia, cuando lista o ve contactos, entonces 200; cuando crea, edita o registra un consentimiento,
   403. Dado Atención al cliente o Coordinación de marketing, las tres escrituras funcionan; Marketing solo lee.
10. **[015-A10]** Dado un token ausente o inválido, entonces 401 en las cinco rutas; dado un contacto de la empresa B pedido
    con la ruta de la empresa A, 404; dada la empresa B sin ser su miembro, 404.
11. **[015-A11]** Dada una empresa suspendida, cuando un miembro pide, 404 (como en usuarios: `Actor::puede` oculta la empresa
    suspendida); cuando admin-plataforma lista, 200; cuando crea o edita, 409 `empresa_suspendida`.
12. **[015-A12]** Dado un cliente directo de la base como `crm_app`, cuando lee `contactos` sin fijar empresa ve cero filas y con
    la empresa A no ve las de B; cuando intenta escribir una fila de B con la empresa A fijada, PostgreSQL la rechaza.
13. **[015-A13]** Dado `crm_app`, cuando intenta `DELETE` en las cuatro tablas o `UPDATE` en identidades, consentimientos y
    auditoría, entonces PostgreSQL responde «permiso denegado» (42501).
14. **[015-A14]** Dado el catálogo de la base y el enum `kernel::Permiso`, entonces son iguales (doce permisos) y cada rol base
    nace con los permisos de D3.
15. **[015-A15]** Dada una empresa creada antes de esta migración, cuando se aplica la 0007, entonces su Administrador tiene
    `contactos:ver` y `contactos:manejar` y los otros roles base los de D3.
16. **[015-A16]** Dada la API pública, cuando se pide buscar o crear el mismo teléfono dos veces, entonces devuelve el mismo
    contacto y hay una sola fila; con 8 pedidos a la vez, también una sola; con una empresa suspendida, error.
17. **[015-A17]** Dada la API pública, cuando se pide el resumen de un contacto de otra empresa, entonces `None`.
18. **[015-A18]** Dado el código de consultas de `contactos`, cuando nombra una entidad, un puerto de escritura o SQL que escribe,
    la prueba de arquitectura falla.
19. **[015-A19]** Dada cada ruta nueva, entonces su número de viajes a PostgreSQL no pasa su tope.
20. **[015-A20]** Dado un cambio, entonces deja su fila en `contactos.auditoria` con quién, qué cambió y el `x-request-id`, y un
    cambio que falla no deja fila. La auditoría guarda etiquetas e ids, nunca nombres, documentos, teléfonos ni correos.
21. **[015-A21]** Dado un documento, cuando es un DNI de 8 dígitos, un RUC de 11, un carné de 9 a 12 o un pasaporte de 6 a 12,
    entonces se acepta (en mayúsculas); cuando un DNI trae 7 o 9 dígitos o letras, un RUC 10, un carné 8 o 13, un pasaporte 5 o 13,
    o el tipo es otro, entonces 422 con su campo, y la base también lo rechaza (23514).
22. **[015-A22]** Dado un contacto con un teléfono, cuando se le agrega otro teléfono con su `version`, entonces 201, la versión sube,
    el nuevo no es principal y el primero sigue siéndolo; un correo que no tenía queda como su principal.
23. **[015-A23]** Dado un teléfono que ya es de otro contacto de la empresa (o del mismo), cuando se agrega, entonces 409 `ya_existe`
    y la versión no cambia.
24. **[015-A24]** Dado un contacto con dos teléfonos, cuando se quita el principal, entonces el otro pasa a ser el principal; cuando
    se intenta quitar la última identidad, 422 `ultima_identidad` y no cambia nada; con una versión vieja, 409
    `conflicto_version`; con un id que no es de ese contacto, 404.
25. **[015-A25]** Dado un contacto con dos identidades, cuando se piden a la vez las dos bajas con la misma versión, entonces una gana
    y al contacto le queda una identidad.
26. **[015-A26]** Dado `crm_app`, cuando intenta `DELETE` en identidades de otra empresa (o sin empresa fijada), no borra ninguna
    fila; cuando intenta `UPDATE` de `valor`, 42501; el `DELETE` solo existe en `contacto_identidades`.
27. **[015-A27]** Dados tres ids (uno de otra empresa y uno que no existe), cuando se piden sus resúmenes, entonces vuelve solo el
    propio, con una sola sentencia, y más ids que el tope es un error.
28. **[015-A28]** Dado un texto, cuando otro módulo busca contactos (`ConsultaContactos::buscar`, la puerta del check-in de la fase 5),
    entonces encuentra por nombre que lo contiene sin distinguir mayúsculas ni tildes, por el número exacto del documento y, si el
    texto es un número de 4 o más dígitos, por el final del teléfono; nunca trae contactos de otra empresa, y `%` o comillas valen
    como texto. El resumen trae el documento.
29. **[015-A29]** Dada una búsqueda, entonces trae como mucho su límite (nunca más de 20), primero los que tienen nombre y en orden
    alfabético; con una sola letra o límite 0 no busca, y un texto de más de 100 caracteres o con controles es `TextoInvalido`.

## Terminado
`scripts/verificar.sh` en 0 (aceptación con estos ids, pruebas de seguridad demostradas fallando, `cargo audit` y `cargo
deny`) y `scripts/e2e.sh` en 0 con la sección «Contactos», con revisor de otro modelo y verificador independiente.

## Decisiones del dueño (2026-12-16)
1. **Teléfono:** E.164 con `+` y al menos 8 dígitos; se limpian espacios, guiones, puntos y paréntesis; no se asume ningún país.
2. **Documento por tipo** (015-R16): `dni`, 8 dígitos; `ce`, de 9 a 12; `ruc`, 11 dígitos; `pasaporte`, de 6 a 12 letras o dígitos.
   Es opcional.
3. **Identidades editables** (015-R17): se agregan y se quitan después de crear el contacto; siempre queda al menos una; un
   teléfono repetido en la empresa es 409.
4. **`propietario_id` queda fuera**: el asesor vive en las oportunidades de seguimiento. **La lista va de la más antigua a la más
   nueva** (`id` ascendente). **`version` y `actualizado_en` se quedan** en `contactos`.
5. **Lectura por lotes** (015-R18) en `contactos-api` para la bandeja y el kanban de seguimiento.

## Decisiones del agente por confirmar con el dueño
1. **Crear exige al menos una identidad** (teléfono, correo o id de WhatsApp). Sin ninguna, el contacto no se podría encontrar ni
   escribir.
2. **`PATCH` solo cambia nombre y documento**; las identidades tienen sus propias rutas (015-R17). `POST …/identidades` y
   `DELETE …/identidades/{i}` devuelven el contacto completo (201 y 200) y la versión del contacto es la que sube. No hay un tope de
   identidades por contacto.
3. **`POST …/consentimiento` responde el consentimiento registrado** (201). El historial completo no tiene ruta todavía.
4. **`fuente`** del consentimiento es texto libre de 1 a 60 caracteres (`manual`, `whatsapp`, `formulario`…) y no se audita.
5. **La búsqueda no usa índice** (`strpos` sobre la empresa): el índice de trigramas necesita la extensión `pg_trgm`, que no
   está aprobada. Alcanza para miles de contactos por empresa; con más habría que pedirla.
6. **Buscar o crear por la API pública** exige que la empresa exista y esté activa (como cualquier cambio) y devuelve el
   contacto aunque ya existiera. Un contacto creado así no tiene nombre.
7. **Migraciones:** `0007` de `usuarios` (permisos), que sigue a la 0005 y a la 0006 (auditoría); `0002_documento_e_identidades` de
   `contactos`, que no toca la `0001` para no romper las bases que ya la corrieron (chats y seguimiento parten de esta rama).
8. **`crm_app` y las identidades:** `DELETE` y `UPDATE (es_principal)` sobre `contacto_identidades`, nada más (el valor y el tipo
   no se corrigen: se quita y se agrega).
9. **Tope de `resumenes`:** 200 ids por llamada (`contactos_api::MAX_RESUMENES`).
