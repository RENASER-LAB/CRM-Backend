# Spec 015 · Plan técnico

Rama `feature/fase-3-contactos`, sobre `feature/fase-2-permisos` (pieza A). Mandan `arquitectura.md` (hexagonal, ARCH-01 a
ARCH-08, §7 SOLID y §8 CQRS ligero), `no-inventar.md` y `stack-tecnologico.md`. **Sin crates nuevos**: solo `axum`,
`sqlx`, `serde`, `time`, `uuid`, `thiserror` y `tracing`, ya aprobados.

## Crates (igual que `empresas` y `usuarios`)
| Crate | Responsabilidad | Depende de |
|---|---|---|
| `contactos-api` | `BuscarOCrearContacto`, `ConsultaContactos` y `ContactoResumen`; sin actor | `kernel` |
| `contactos-domain` | `Telefono`, `Correo`, `NombreContacto`, `Documento`, `Identidad`, `Contacto`, `NuevoContacto`, `CambiosContacto`, `Consentimiento`, `NuevoConsentimiento` | `kernel`, `time`, `thiserror` |
| `contactos-application` | comandos y consultas con sus puertos; vistas | `kernel`, `contactos-api`, `contactos-domain` |
| `contactos-inbound` | rutas Axum, DTO y error HTTP | `kernel`, `plataforma`, `contactos-application`, `axum`, `serde` |
| `contactos-outbound` | PostgreSQL (`escritura.rs` y `lectura.rs`), migraciones y consulta a empresas por su API | `kernel`, `plataforma`, application, domain, `empresas-api`, `sqlx` |

`kernel` suma `ContactoId` (lo usan los módulos que llegan después: chats, seguimiento) y los dos `Permiso`.

## Base de datos (esquema `contactos`, migración `0001_contactos.sql`)
- `contactos(id uuidv7, empresa_id → empresas.empresas, nombre, tipo_documento, numero_documento, version,
  creado_en, actualizado_en)`. Únicas `(empresa_id, id)` y `(empresa_id, tipo_documento, numero_documento)`; el documento va
  completo o vacío.
- `contacto_identidades(id, empresa_id, contacto_id, tipo, valor, es_principal, creado_en)`. Clave foránea
  `(empresa_id, contacto_id)` → `contactos`, única `(empresa_id, tipo, valor)` (nombre `identidades_unicas`: de ella sale el
  409) y un solo principal por `(empresa_id, contacto_id, tipo)`. Una restricción valida el teléfono E.164 y el correo en
  minúsculas también en la base.
- `consentimientos(id, empresa_id, contacto_id, finalidad, canal, otorgado, fuente, registrado_en)`; `registrado_en` lo pone
  la base con `clock_timestamp()`. Índice por `(empresa_id, contacto_id, finalidad, canal, registrado_en DESC)`.
- Las tres con `ENABLE` y `FORCE ROW LEVEL SECURITY` y la política `por_empresa` (igual que `usuarios`).
- `GRANT`: `SELECT, INSERT` en `contactos` y `UPDATE` solo de `nombre`, `tipo_documento`, `numero_documento`, `version` y `actualizado_en`; `SELECT, INSERT` en identidades y consentimientos. Nadie borra.
- `contactos.auditoria` va en la misma `0001`: la forma común de la spec 013, solo `SELECT` e `INSERT`, con seguridad por fila.
- Migración `0007_permisos_de_contactos.sql` de `usuarios`: inserta los dos permisos en `usuarios.permisos` y se los da a los
  roles base de las empresas que ya existen, igual que la 0005.

## Permisos
`permisos_iniciales` (en `usuarios-domain`) suma `contactos:ver` a los cuatro roles base y `contactos:manejar` a Coordinación
de marketing y Atención al cliente; el Administrador ya recibe todo el catálogo. Cada regla pregunta con
`Actor::puede(empresa, Permiso, activa)` y `Acceso::registrar`.

## Rutas (CQRS: los `GET` son consultas; `POST` y `PATCH`, comandos)
| Ruta | Permiso | Caso de uso |
|---|---|---|
| `GET /v1/empresas/{e}/contactos?q&despues&limite` | `contactos:ver` | `ConsultasContactos::listar` |
| `GET /v1/empresas/{e}/contactos/{c}` | `contactos:ver` | `ConsultasContactos::ver` |
| `POST /v1/empresas/{e}/contactos` | `contactos:manejar` | `ComandosContactos::crear` |
| `PATCH /v1/empresas/{e}/contactos/{c}` | `contactos:manejar` | `ComandosContactos::editar` |
| `POST /v1/empresas/{e}/contactos/{c}/consentimiento` | `contactos:manejar` | `ComandosContactos::registrar_consentimiento` |

Errores: 422 `dato_invalido` (con `campo`), 409 `ya_existe`, 409 `conflicto_version`, 409 `empresa_suspendida`, 404
`no_existe`, 403 `sin_permiso`, 401 `no_autenticado`.

## SQL
- Una lectura de contacto es **una** sentencia: la fila y, con subconsultas correlacionadas, sus identidades y su consentimiento
  vigente (`DISTINCT ON (finalidad, canal)`), como arreglos paralelos. Se arma con una macro y se comparte entre
  `lectura.rs` y `escritura.rs` (como `miembro_sql!` en usuarios).
- Crear: un `INSERT` del contacto y de sus identidades en un solo `WITH`, y la lectura del contacto ya creado, en una
  transacción fijada a la empresa. Una unicidad rota deshace todo (no queda ni el contacto).
- Buscar o crear por teléfono: un solo `WITH` (existente, nuevo e identidad) en una transacción. Si dos pedidos a la vez
  crean el mismo teléfono, el que pierde recibe la violación de `identidades_unicas`, su transacción se deshace entera y
  vuelve a buscar.
- Búsqueda: `strpos(lower(nombre), lower($q)) > 0` y, si `q` trae 3 o más dígitos, `strpos(valor, $digitos) > 0` sobre los
  teléfonos. Todo con parámetros: no hay `LIKE`, así que `%` y `_` no son comodines.
- Editar: un `UPDATE … WHERE version = $n RETURNING` dentro de `WITH`, y solo si no toca fila, una lectura dice si no existe o
  si cambió la versión.

## Auditoría (pieza C, ya integrada)
Los puertos `Guardar…` reciben el `Autor` del cambio (`Autor::equipo(actor)`; `Autor::sistema()` en la API pública) y su
adaptador inserta la fila con `plataforma::auditoria::insertar` dentro de la misma transacción. Guarda etiquetas y ids
(`identidades: ["email","telefono"]`, `nombre: con_valor → otro_valor`), nunca los datos personales. `LecturaContactosPg`
implementa `ConsultaAuditoria` y `apps/api` suma contactos a `Unidas` (`GET /v1/empresas/{e}/auditoria`).

## Pruebas
- **Unitarias:** dominio (cada valor con su camino que falla), `kernel::Permiso`, `permisos_iniciales`.
- **Casos de uso con dobles:** `contactos-application/tests/casos.rs`, con un almacén en memoria con el mismo contrato.
- **Integración con PostgreSQL:** `apps/api/tests/contactos.rs` (rutas, seguridad por fila, privilegios, concurrencia, la
  migración 0007 sobre empresas viejas, la API pública) y los topes de `apps/api/tests/sentencias.rs`.
- **Aceptación:** cada escenario 015-A# lleva su `// Aceptación: 015-A#`.
- **E2E:** sección «Contactos» de `scripts/e2e.sh` contra Keycloak y PostgreSQL reales.
- **Seguridad, demostradas fallando:** se rompe lo que protege (quitar `FORCE`, dar `DELETE`, saltarse el permiso, armar el SQL
  con texto), se mira que la prueba falle y se restaura. La evidencia va en el mensaje del commit y en el informe.
- **Arquitectura:** `contactos` entra en `MODULOS_CQRS` y en el conteo de crates de `architecture-tests`.
