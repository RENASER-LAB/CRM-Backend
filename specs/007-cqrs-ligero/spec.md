# Especificación: CQRS ligero en empresas y usuarios

**Rama**: `feature/cqrs-ligero` (sale de `feature/menos-consultas-bd`)

**Creada**: 2026-12-15

**Estado**: Implementada; decisiones por confirmar al final

**Decisión del dueño (2026-12-15)**: CQRS **ligero**. La misma base PostgreSQL y la misma seguridad por fila; cada módulo
separa lo que **cambia** datos de lo que solo los **lee**. Sin modelos de lectura aparte: no hay proyecciones ni eventos
(descartados por ahora). Las respuestas HTTP no cambian.

## Qué es cada lado aquí

| | Comando | Consulta |
|---|---|---|
| Qué hace | cambia datos (crear, editar, suspender, activar, agregar persona, cambiar rol) | solo lee (ver, listar, roles) |
| Camino | handler → caso de uso → **dominio** (valida y decide) → puerto de **escritura** | handler → caso de uso → puerto de **lectura** |
| Qué devuelve el almacén | la entidad del dominio, que el caso de uso pasa a vista | **la vista** que necesita el frontend, armada por SQL directo, sin entidades |
| Autorización | `Actor` + `Acceso::registrar` en el caso de uso | **igual**: `Actor` + `Acceso::registrar` en el caso de uso |
| Seguridad por fila | transacción fijada a su empresa (`app.empresa_id`) | **igual** |

Una consulta **nunca** usa un puerto de escritura ni un tipo de escritura (entidad, datos de alta o de cambio).
Las consultas pueden usar objetos de valor del dominio (por ejemplo, `EstadoEmpresa` para validar un filtro).

## Casos de uso y su lado

### Empresas

| Caso de uso | Lado | Puerto de salida que usa |
|---|---|---|
| `crear` | comando | `GuardarEmpresa` |
| `editar` | comando | `GuardarEmpresa` y `CargarEmpresa` (solo para decidir permiso y el motivo del rechazo) |
| `suspender` | comando | `GuardarEmpresa` y `CargarEmpresa` |
| `activar` | comando | `GuardarEmpresa` y `CargarEmpresa` |
| `ver` | consulta | `LeerEmpresas` |
| `listar` | consulta | `LeerEmpresas` |
| `estado` (API pública `ConsultaEmpresas`, la usa usuarios) | consulta | `LeerEmpresas` |

### Usuarios

| Caso de uso | Lado | Puerto de salida que usa |
|---|---|---|
| `agregar` | comando | `GuardarMiembro` y `ConsultaEmpresa` |
| `cambiar_rol` | comando | `GuardarMiembro` y `ConsultaEmpresa` |
| `suspender` | comando | `GuardarMiembro` y `ConsultaEmpresa` |
| `activar` | comando | `GuardarMiembro` y `ConsultaEmpresa` |
| `roles` | consulta | `LeerRoles` y `ConsultaEmpresa` |
| `listar` | consulta | `LeerMiembros` y `ConsultaEmpresa` |
| `ver` | consulta | `LeerMiembros` y `ConsultaEmpresa` |
| `por_correo` y `membresias` (API pública `ConsultaPersonas`, la usa identidad) | consulta | `PersonasGlobales` |

`ConsultaEmpresa` (usuarios pregunta por la empresa por la API de empresas) es una lectura de otro módulo: la usan los dos
lados. `ResolverActor` de identidad ya es una consulta y no se toca.

## Cómo queda el código

Cada módulo: `ports/inbound/{comandos,consultas}.rs`, `ports/outbound/{escritura,lectura}.rs`,
`use_cases/{comandos,consultas,error}.rs` (application); `{comandos,consultas}.rs` con los handlers (inbound);
`{escritura,lectura}.rs` con los adaptadores de PostgreSQL (outbound). El **nombre del archivo** marca el lado: la prueba
de arquitectura revisa todo archivo `consultas.rs` o `lectura.rs`. Los dos servicios de cada módulo (`ServicioComandos…`
y `ServicioConsultas…`) los arma `apps/api` y comparten la misma base.

## Requisitos

- **FR-001**: Cada módulo (empresas, usuarios) DEBE tener sus casos de uso partidos en comandos y consultas, con puertos
  de salida de lectura y de escritura separados (ISP) y cada uno en su archivo.
- **FR-002**: Los puertos de lectura DEBEN devolver vistas (`EmpresaVista`, `MiembroVista`, `RolVista`), armadas por SQL
  directo en el adaptador; no entidades del dominio.
- **FR-003**: Los `GET` DEBEN llamar a consultas y los `POST` y `PATCH` a comandos. Las rutas, cuerpos, códigos y errores
  no cambian: las pruebas de `apps/api/tests/http.rs` y `scripts/e2e.sh` pasan sin cambiar lo que esperan.
- **FR-004**: Los topes de viajes de `apps/api/tests/sentencias.rs` DEBEN quedar igual o menores.
- **FR-005**: La autorización (`kernel::Actor` y `Acceso::registrar`) y la seguridad por fila DEBEN quedar iguales en los
  dos lados.
- **FR-006**: Una prueba de arquitectura (`architecture-tests`) DEBE fallar si el código de consultas de un módulo
  (aplicación, entrada o salida) nombra un puerto o un tipo de escritura, o tiene SQL que escribe (`INSERT`, `UPDATE`,
  `DELETE`…), y DEBE tener su caso negativo que demuestre que la regla frena. Una excepción solo vale si está escrita
  en la prueba, con su motivo.
- **FR-007**: Los dobles en memoria de las pruebas de casos de uso DEBEN cumplir el mismo contrato que PostgreSQL en los
  dos lados (LSP).
- **FR-008**: No se agregan crates.

## Terminado

1. `pesado.sh scripts/verificar.sh` sale en 0 (incluye `sentencias.rs` con los mismos topes o menores, `http.rs` sin
   cambios en lo que espera y la prueba de arquitectura nueva).
2. `pesado.sh scripts/e2e.sh` sale en 0.
3. Un commit por pieza terminada, sin push ni PR hasta que el dueño lo pida.

## Fuera de alcance

- Modelos de lectura aparte, proyecciones y eventos (descartado por el dueño por ahora).
- Una base o un esquema de lectura distinto; réplicas de lectura.
- Reestructurar `identidad`.

## Decisiones por confirmar

El agente las tomó para poder avanzar; el dueño las confirma o las cambia.

1. **`GET …/roles` sigue creando los roles base si faltan.** Es una consulta que, la primera vez en una empresa, escribe
   (decisión 1 de la spec 006: así ninguna otra ruta los comprueba y se ahorran 4 viajes). Para no sumar viajes, el
   puerto de lectura `LeerRoles::roles_de` conserva esa escritura dentro del adaptador de PostgreSQL, y la prueba de
   arquitectura la lista como **la única excepción** (con su motivo). El caso de uso de consulta no usa ningún puerto de
   escritura. Alternativa sin excepción: crear los roles base cuando se crea la empresa (hace falta que `usuarios` se
   entere: un evento o una llamada de `apps/api`, que el dueño descartó por ahora) o en el primer `agregar` (la lista de
   roles saldría vacía hasta entonces y el frontend no tendría qué elegir).
2. **`CargarEmpresa` es un puerto de escritura.** Los comandos de empresas a veces necesitan leer la empresa (permiso de
   un miembro y motivo de un rechazo); lo hacen con la entidad, por un puerto del lado de los comandos, no por el de
   lectura.
3. **Los adaptadores de PostgreSQL se llaman `Escritura…Pg` y `Lectura…Pg`** (antes `RepoEmpresasPg` y `RepoUsuariosPg`):
   un tipo por lado, sobre el mismo `PgPool`.
4. **Estructura de archivos por lado dentro de las carpetas que ya existían** (`ports/inbound`, `ports/outbound`,
   `use_cases`), y no carpetas `comandos/` y `consultas/` nuevas, para respetar la sección 3 de `arquitectura.md`.
