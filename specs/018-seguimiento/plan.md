# Spec 018 · Plan técnico

Rama `feature/fase-4-seguimiento`, sobre `feature/fase-2-auditoria` (auditoría de la pieza C) y `feature/fase-3-contactos`
(`contactos-api`, ya fusionada en esta rama). Mandan `arquitectura.md` (hexagonal, ARCH-01 a ARCH-08, §7 SOLID y §8 CQRS
ligero), `no-inventar.md` y `stack-tecnologico.md`. **Sin crates nuevos**: solo `axum`, `sqlx`, `serde`, `time`, `uuid`,
`thiserror` y `tracing`, ya aprobados.

## Crates (igual que `contactos` y `usuarios`)
| Crate | Responsabilidad | Depende de |
|---|---|---|
| `seguimiento-api` | (retirado el 2026-12-17: `RegistrarInteraccionDelBot`, para el chatbot; hoy sin contratos públicos) | `kernel` |
| `seguimiento-domain` | `Etapa`, `MotivoPerdida`, `TextoInteraccion`, `TipoInteraccion`, `Origen`, la cadencia fija, `EstadoAtencion`, `NuevaOportunidad`, `CambioDeEtapa` | `kernel`, `time`, `thiserror` |
| `seguimiento-application` | comandos y consultas con sus puertos; vistas; `Alcance` (lo propio o todo) | `kernel`, `seguimiento-api`, `seguimiento-domain` |
| `seguimiento-inbound` | rutas Axum, DTO y error HTTP | `kernel`, `plataforma`, `seguimiento-application`, `axum`, `serde` |
| `seguimiento-outbound` | PostgreSQL (`escritura.rs` y `lectura.rs`), migraciones, reloj, consulta a empresas y a contactos por sus API | `kernel`, `plataforma`, application, domain, `empresas-api`, `contactos-api`, `sqlx` |

## Base de datos (esquema `seguimiento`)
`0001_seguimiento.sql`: forma de `docs/bd/modelo.txt` más `version`, `atendido_en` y lo que pide la arquitectura. Todas con
`ENABLE` y `FORCE ROW LEVEL SECURITY` y la política `por_empresa` (igual que `usuarios` y `contactos`). Las personas se
nombran por su id de persona (`usuario_id`), no por un id de membresía: el `Actor` solo lleva la persona y la API de usuarios
nombra a las membresías así (`…/usuarios/{usuario}`); la clave foránea `(empresa_id, asesor_id)` →
`usuarios.membresias (empresa_id, usuario_id)` (única `membresias_unica`) obliga a que sea de la empresa.

*(Las migraciones: 0001 y 0002 son del módulo; 0003 suma el WhatsApp, 0004 el índice de una abierta por marca y 0005 cancelar y los ciclos.)*

| Tabla | Columnas y claves |
|---|---|
| `leads` | `id`, `empresa_id`, `contacto_id` (FK `(empresa_id, contacto_id)` → `contactos.contactos`), `campana_id` (sin FK: no existe la tabla), `publicacion_id` y `canal_id` (FK compuestas a `publicaciones.publicaciones` y `conversaciones.canales`, 0007), `origen` (5 valores), `id_externo`, `datos_originales jsonb`, `recibido_en`. Únicas `(empresa_id, origen, id_externo)` y `(empresa_id, contacto_id, id)` |
| `lead_respuestas` | `empresa_id`, `lead_id`, `pregunta_id` (sin FK: `formulario_preguntas` no existe), `respuesta`. Clave `(empresa_id, lead_id, pregunta_id)`. Sin ruta todavía |
| `oportunidades` | `id`, `empresa_id`, `contacto_id`, `marca_id` (FK compuesta a `empresas.marcas`, 0007), `producto_id` (nulo, sin FK), `lead_id` (nulo, FK compuesta con `contacto_id`), `asesor_id` (nulo, FK a la membresía), `etapa`, `motivo_perdida`, `atendido_en`, `ciclo` (la cadencia que corre hoy), `version`, `creado_en`, `actualizado_en`. Únicas `(empresa_id, id)` y `(empresa_id, contacto_id, id)`; `CHECK ((etapa = 'perdido') = (motivo_perdida IS NOT NULL))`; índice único parcial `(empresa_id, contacto_id, marca_id)` donde `etapa NOT IN ('cliente','perdido')` (0004: una abierta por contacto y marca) |
| `oportunidad_etapas` | `id`, `empresa_id`, `oportunidad_id` (FK compuesta), `etapa`, `cambiado_por` (nulo; FK a `usuarios.usuarios`, 0007: un admin de plataforma puede no ser miembro), `cambiado_en` |
| `tareas` | `id`, `empresa_id`, `oportunidad_id` (FK compuesta), `responsable_id` (nulo; FK), `canal`, `paso_cadencia` (0, 1, 3, 7 o nulo), `texto`, `vence_en`, `hecha_en`, `cancelada_en` (0005: se cancela al cerrar; no puede estar hecha y cancelada) y `ciclo`. Única parcial `(empresa_id, oportunidad_id, ciclo, paso_cadencia)` donde el paso no es nulo |
| `interacciones` | `id`, `empresa_id`, `contacto_id`, `oportunidad_id` (FK compuesta), `autor_tipo` (`equipo`; `bot` se retiró el 2026-12-17, 0008), `autor_id` (nulo; FK a `usuarios.usuarios`, 0007; solo si es `equipo`), `tipo` (`llamada`, `nota`, `correo`, `whatsapp`: 0003), `texto`, `creado_en` |
| `auditoria` | la forma común de la spec 013 (en `0002_auditoria.sql`) |

Diferencias con `modelo.txt`, todas por una razón concreta: `atendido_en` (la regla D7 la necesita en la oportunidad);
`interacciones.oportunidad_id` y `autor_tipo` (el `POST` llega con una oportunidad);
`tareas.hecha_en` no lleva «quién» (lo dice la auditoría). `marca_id` tiene su clave foránea desde la 0007 (issue #51); `producto_id` queda sin ella hasta que exista `productos`, y entonces una
migración nueva agrega `FOREIGN KEY (empresa_id, producto_id)` y `(empresa_id, marca_id, producto_id)`.

`GRANT`: `SELECT, INSERT, UPDATE` en `oportunidades` y `tareas`; `SELECT, INSERT` en `leads`, `lead_respuestas`,
`oportunidad_etapas`, `interacciones` y `auditoria`. Nadie borra. Índices para las lecturas: `oportunidades (empresa_id, etapa,
creado_en DESC)`, `(empresa_id, asesor_id)`, `tareas (empresa_id, oportunidad_id, vence_en)` y las del historial y las
interacciones por oportunidad.

Migración `0009_permisos_de_seguimiento.sql` de `usuarios` (la 0007 es de contactos y la 0008 de chats): los tres códigos al
catálogo y a los roles base de las empresas que ya existen. Orden de migración en `apps/api`: empresas, usuarios, identidad,
notificaciones, contactos, seguimiento (apunta a `empresas`, `usuarios` y `contactos`).

## Reglas de dominio (puras, con `ahora` como dato: ARCH-05)
- **Cadencia fija** (`PASOS_DE_CADENCIA`): (0, whatsapp, «Bienvenida y confirmación de datos»), (1, llamada, «Llamada para
  resolver dudas»), (3, whatsapp, «Testimonio o video del evento anterior») y (7, whatsapp, «Último intento con una razón para
  decidir»). Los textos son los de `datos.ts`. `vence_en = ingreso + N × 24 h`.
- **Estado de atención** (`EstadoAtencion::calcular`), igual que `estadoDe` del frontend: etapa cerrada (`cliente` o `perdido`) →
  `al-dia`; sin `atendido_en` → `sin-atender`; con la próxima tarea pendiente (la de menor `vence_en`) ya vencida → `vencida`;
  con esa tarea dentro de hoy → `hoy`; si no, `al-dia`. Espera en minutos: desde el ingreso si está sin atender; desde el
  vencimiento si está vencida; 0 en lo demás. **Alerta:** `vencida`, o `sin-atender` con más de 15 minutos
  (`PLAZO_PRIMER_CONTACTO_MIN`). «Hoy» es el día de `America/Lima` (pregunta 5).
- **Orden** de la bandeja: `sin-atender`, `vencida`, `hoy`, `al-dia`; dentro, mayor espera primero; luego el vencimiento más
  cercano (sin tarea, al final); luego el id.
- **Estado de un paso de la cadencia:** `hecho` si su tarea tiene `hecha_en`; `vencido` si no está hecha, venció y la oportunidad no
  está cerrada; `pendiente` en lo demás.
- **Mover de etapa:** `CambioDeEtapa::nuevo(etapa, motivo)` exige motivo (3 a 300 caracteres) solo para `perdido` y lo descarta en
  las demás; quedarse en la misma etapa no cambia nada (ni versión, ni historial, ni auditoría).
- **Intento:** una tarea de la cadencia hecha en el ciclo actual. «Intentos» = tareas de cadencia con `hecha_en` de ese ciclo.
- **Cerrar y reabrir (D9):** pasar de abierta a `cliente` o `perdido` cancela las tareas pendientes (`cancelada_en`); pasar de cerrada a
  abierta sube el `ciclo` e inserta la cadencia nueva desde la hora del reloj. Estado de un paso: `hecho`, `cancelado`, `vencido` o
  `pendiente`.
- **Una abierta por contacto y marca (D8):** lo cumple el índice de la 0004; crear o reabrir que choca responde
  `ErrorGuardar::YaHayUnaAbierta(Option<id>)` → 409 `ya_existe`, con `error.existente` solo si la oportunidad está en el alcance de quien pide (018-R19).
- **Asesor:** `ConsultaAsesores` (por `usuarios-api`) comprueba la membresía activa; `Alcance::PropioOLibre` deja a quien maneja
  asignarse a sí mismo una oportunidad sin asesor.
- **Atención:** solo una llamada, un correo o un WhatsApp de una persona del equipo marcan `atendido_en` (la primera vez); una nota y
  el bot no (retirado el 2026-12-17).

## Casos de uso y puertos (`seguimiento-application`)
- **Permisos:** todo `GET` pide `seguimiento:ver`; todo comando pide `seguimiento:manejar` y que la empresa esté activa, con
  `Actor::puede` y `Acceso::registrar`. El **alcance** sale de `Actor::puede(…, VerTodo, …)`: `Alcance::Todo` o
  `Alcance::Propio(persona)`. Se pasa a cada puerto y se aplica **en el SQL** (`asesor_id = $persona`), así lo ajeno no existe
  (404) y no hay una lectura de más antes de escribir.
- **Puertos de lectura** (consultas, devuelven vistas): `LeerBandeja`, `LeerKanban`, `LeerFicha`, `LeerTareasDeHoy`,
  `LeerIndicadores`. **De escritura** (comandos): `GuardarOportunidad` (crear, mover de etapa, asignar), `GuardarTarea` (marcar
  hecha) y `GuardarInteraccion`. Cada uno recibe el `Autor` y deja su fila de auditoría en la misma transacción.
- **De los dos lados:** `ConsultaEmpresa` (estado de la empresa, por `empresas-api`), `Reloj` (la hora, ARCH-05) y `Contactos`.
- **Contactos.** `Contactos::buscar_o_crear_por_telefono` (comando) usa `contactos_api::BuscarOCrearContacto`; la lectura del
  nombre y el teléfono de cada tarjeta usa `ConsultaContactos::resumen`, **que lee de a un contacto**: el adaptador lo llama una
  vez por contacto distinto de la página. Como un kanban de 100 tarjetas son 100 lecturas, el tope por lote del plan se
  deja en 100 y se pide a la pieza 1 una lectura por lotes (pregunta 6): cuando exista, cambia el adaptador y nada más.
  Ninguna consulta toca tablas de contactos (ARCH-04).

## Rutas (todas bajo `/v1/empresas/{e}/seguimiento`; CQRS: los `GET` son consultas, el resto comandos)
| Ruta | Permiso | Caso de uso |
|---|---|---|
| `GET leads?marca_id&estado&limite` | `ver` | `ConsultasSeguimiento::bandeja` → `{pestanas, datos, hay_mas}` |
| `GET kanban?marca_id&limite` | `ver` | `kanban` → `{etapas: [{etapa, total, oportunidades}]}` (6 columnas, `limite` por columna) |
| `GET oportunidades/{o}` | `ver` | `ficha` → datos, embudo, línea de tiempo y cadencia |
| `POST oportunidades` | `manejar` | `ComandosSeguimiento::crear` (`telefono`, `marca_id`, `origen?`, `asesor_id?`) |
| `PATCH oportunidades/{o}/etapa` | `manejar` | `mover_de_etapa` (`version`, `etapa`, `motivo_perdida?`) |
| `PATCH oportunidades/{o}/asesor` | `manejar` | `cambiar_asesor` (`version`, `asesor_id` o `null`) |
| `POST tareas/{t}/hecha` | `manejar` | `marcar_tarea_hecha` |
| `POST interacciones` | `manejar` | `registrar_interaccion` (`oportunidad_id`, `tipo`, `texto`) |
| `GET tareas-hoy` | `ver` | `tareas_de_hoy` |
| `GET resumen` | `ver` | `resumen` |
| `GET rendimiento` | `ver` | `rendimiento` |

Errores: 422 `dato_invalido` (con `campo`), 409 `conflicto_version`, 409 `empresa_suspendida`, 404 `no_existe`, 403 `sin_permiso`,
401 `no_autenticado`, 503 `no_disponible`. `asesor_id` de otra empresa: 422 con `campo` `asesor_id` (la clave foránea de la base).

## SQL
- **Bandeja:** una sentencia. Un `WITH` calcula `hoy` (inicio y fin del día en `America/Lima` a partir de la hora que manda el
  reloj) y la próxima tarea pendiente de cada oportunidad (`LATERAL … ORDER BY vence_en LIMIT 1`); el `CASE` del estado
  repite el cálculo de `EstadoAtencion::calcular` y una prueba de integración cruza las dos (cada oportunidad de un conjunto
  de prueba da el mismo estado por la bandeja y por la ficha). Una segunda cuenta las pestañas con el mismo `WITH` (en la
  misma sentencia, con `count(*) FILTER`).
- **Kanban:** una sentencia con `row_number() OVER (PARTITION BY etapa …)` y el total por etapa.
- **Ficha:** una sentencia para la oportunidad (con el lead, el conteo de intentos y las tareas como arreglos) y otra para la línea
  de tiempo (`UNION ALL` de interacciones y etapas, de lo más nuevo a lo más viejo, con tope de 200 entradas).
- **Crear:** un solo `WITH` encadenado (lead, oportunidad, historial y las cuatro tareas) más la fila de auditoría, en una transacción
  fijada a la empresa; si una falla, nada queda.
- **Mover de etapa y asignar:** un solo `UPDATE … WHERE version = $v AND (alcance)` con `RETURNING old.…` y la fila de historial en el
  mismo `WITH`; si no toca ninguna fila, una lectura dice si no existe (404) o cambió la versión (409).
- **Registrar interacción:** `INSERT` de la interacción y `UPDATE oportunidades SET atendido_en = … WHERE atendido_en IS NULL`
  en un `WITH`, con las filas de auditoría.

## Auditoría (acción · entidad · `entidad_id`)
| Comando | accion · entidad · entidad_id | `cambios` |
|---|---|---|
| crear | `crear` · `oportunidad` · id | antes `null`; después: marca_id, etapa, asesor_id |
| mover de etapa | `cambiar_etapa` · `oportunidad` · id | `etapa` (antes y después); nunca el motivo (es texto libre) |
| cambiar asesor | `cambiar_asesor` · `oportunidad` · id | `asesor_id` |
| tarea hecha | `hacer_tarea` · `tarea` · id de la tarea | `hecha`: falso → verdadero |
| interacción | `registrar` · `interaccion` · id | antes `null`; después: tipo, oportunidad_id (nunca el texto) |
| primera atención | `atender` · `oportunidad` · id | `atendido_en` |
Lo que no cambia nada (una etapa igual, una tarea ya hecha) no deja fila. No se guardan nombres, teléfonos ni textos.

## Pruebas (los cinco tipos)
- **Unitarias:** dominio (cadencia y fechas, estado y alerta, orden, etapas, motivo) y casos de uso con dobles en memoria
  (permisos, alcance, versión, empresa suspendida, el `Autor` que llega al puerto).
- **Integración** contra PostgreSQL 18: cada comando y cada consulta, la transacción única (un fallo no deja nada), el
  disparador de prueba que rompe la auditoría, la carrera de dos movimientos con la misma versión.
- **Aceptación:** `// Aceptación: 018-A#` en cada escenario.
- **E2E:** sección «Seguimiento» de `scripts/e2e.sh`, con el servicio real, Keycloak y PostgreSQL reales.
- **Seguridad** (demostradas fallando: se rompe, se mira que falle y se restaura): RLS (sin empresa fijada, otra empresa, escribir
  en otra), `GRANT` (42501), 401/403/404, lo ajeno de otro asesor, `ver_todo`, 409 de versión y entradas hostiles.
- `apps/api/tests/sentencias.rs` mide cada ruta y fija su tope; los `GET` no escriben.
