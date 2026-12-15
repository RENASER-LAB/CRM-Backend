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
| `asegurar_roles_base` (API pública `AsegurarRolesBase`; la pide `apps/api` al crear una empresa) | comando | `GuardarRolesBase` |
| `roles` | consulta | `LeerRoles` y `ConsultaEmpresa` |
| `listar` | consulta | `LeerMiembros` y `ConsultaEmpresa` |
| `ver` | consulta | `LeerMiembros` y `ConsultaEmpresa` |
| `por_correo` y `membresias` (API pública `ConsultaPersonas`, la usa identidad) | consulta | `PersonasGlobales` |

`ConsultaEmpresa` (usuarios pregunta por la empresa por la API de empresas) es una lectura de otro módulo: la usan los dos
lados. `ResolverActor` de identidad ya es una consulta y no se toca.

## Cómo queda el código

Cada módulo: `ports/inbound/{comandos,consultas}.rs`, `ports/outbound/{escritura,lectura}.rs`,
`use_cases/{comandos,consultas,error}.rs` (application); `{comandos,consultas}.rs` con los handlers (inbound);
`{escritura,lectura}.rs` con los adaptadores de PostgreSQL (outbound), más `filas.rs` con la fila que los dos lados
comparten. El **nombre del archivo** marca el lado: la prueba de arquitectura revisa todo archivo `consultas.rs` o
`lectura.rs`. Los dos servicios de cada módulo (`ServicioComandos…`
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
  `DELETE`…), y DEBE tener su caso negativo que demuestre que la regla frena. La regla no admite excepciones (FR-011).
- **FR-007**: Los dobles en memoria de las pruebas de casos de uso DEBEN cumplir el mismo contrato que PostgreSQL en los
  dos lados (LSP).
- **FR-008**: No se agregan crates.
- **FR-009**: Los 5 roles base de una empresa DEBEN crearse **al crearla** (decisión del dueño, 2026-12-15), con un comando
  de usuarios que expone su API pública (`usuarios_api::AsegurarRolesBase`) y que `apps/api` pide justo después de
  `ComandosEmpresas::crear` (un decorador, sin eventos). Es idempotente: repetirlo no duplica nada.
- **FR-010**: `GET …/roles` DEBE ser una consulta pura (sin `INSERT`). Si el pedido de roles falla al crear una empresa, o
  la empresa existía antes de este cambio, un **trabajo en segundo plano** (una sola tarea de Tokio, al arrancar y después
  cada `CRM_ROLES_BASE_INTERVALO_MS` ms, 60 000 por defecto) la completa sin reiniciar el servicio.
- **FR-011**: La regla de arquitectura NO admite excepciones. También prohíbe `use …::*` en archivos de consultas y las
  palabras de SQL `INSERT`, `UPDATE`, `DELETE`, `TRUNCATE`, `MERGE`, `COPY`, `CALL`, `CREATE`, `ALTER` y `DROP`.
- **FR-012**: El trabajo DEBE ser supervisado, cancelable y acotado (ARCH-07): una vuelta a la vez, cada una con tope de
  tiempo (el menor entre el intervalo y 30 s), se cancela con el mismo aviso de apagado que el servidor (aun a mitad de
  una vuelta) y `main` espera su fin con tope y deja en las trazas si terminó con pánico. Una falla o un tiempo agotado
  quedan en las trazas (`warn`) y no tumban el servicio.
- **FR-013** (ARCH-04): Ningún módulo lee tablas de otro, ni en una migración ni en una función de la base. El trabajo
  recorre las empresas con la API pública de empresas (`ConsultaEmpresas::ids`, por páginas de 100) y a cada una le pide
  sus roles a usuarios por la suya (`AsegurarRolesBase`), todo como `crm_app` y bajo la seguridad por fila de siempre
  (una transacción breve por empresa). No hay migraciones ni funciones SQL para esto.

## El trabajo en segundo plano

`apps/api/src/roles_base.rs` (`completar_roles_cada`) lanza **una** tarea con `tokio::spawn`. Hace una vuelta de inmediato
(así completa al arrancar a las empresas que ya existían o que se quedaron sin roles), espera el intervalo, y repite hasta
el aviso de apagado (`watch`, el mismo de `main.rs`). Una vuelta (`completar_roles_ahora`) pide los ids de las empresas
por páginas de 100 a la API de empresas y, a cada una, le pide a usuarios `asegurar_roles_base`, que es idempotente
(`ON CONFLICT DO NOTHING`). Si una empresa falla, se deja una traza con su id, se sigue con las demás y la vuelta termina
con error (otra traza); la tarea reintenta en la siguiente vuelta. Cada vuelta tiene tope de tiempo y se cancela con el
aviso. `main.rs` da el aviso al terminar el servidor (por señal o por error) y espera a la tarea hasta 5 s antes de cerrar
el pool; si la tarea terminó con pánico, lo registra como error.

- **Costo**: unas 4 idas a la base por empresa en cada vuelta (`BEGIN`, `set_config`, `INSERT` y `COMMIT`), más una de
  cada página de empresas. Con 60 s por defecto y pocas empresas no importa. **Mejora futura**: si un día son miles,
  limitar la vuelta a las empresas nuevas o con fallas (por ejemplo, una cola de pendientes que llene el decorador al
  fallar y el arranque), en vez de recorrerlas todas. Mientras tanto, el tope de tiempo de la vuelta la corta y la
  siguiente vuelta empieza de nuevo por la primera empresa, así que con muchísimas empresas las últimas podrían no
  alcanzarse: esa es la señal para hacer la mejora.
- **Configuración**: `CRM_ROLES_BASE_INTERVALO_MS` (por defecto 60 000; 0 se rechaza).
- **Pruebas**: unitarias de la tarea (repite, sobrevive a una falla, corta una vuelta colgada, se apaga con el aviso, no
  hace ninguna vuelta si el aviso ya estaba dado) y de la vuelta (recorre 0, 1, 100, 101 y 250 empresas por páginas, una
  vez cada una; una empresa que falla no frena a las demás); `apps/api/tests/roles_segundo_plano.rs` (una empresa sin
  roles queda con sus 5 roles sin reiniciar, con intervalo de 100 ms, y `crm_app` sigue sin poder escribir en
  `usuarios.roles` sin fijar una empresa); y en `http.rs`, que una empresa vieja con un solo rol queda con los 5 sin
  duplicados.

## Terminado

1. `pesado.sh scripts/verificar.sh` sale en 0 (incluye `sentencias.rs` con los mismos topes o menores, `http.rs` sin
   cambios en lo que espera y la prueba de arquitectura nueva).
2. `pesado.sh scripts/e2e.sh` sale en 0.
3. Un commit por pieza terminada, sin push ni PR hasta que el dueño lo pida.

## Viajes a la base (cambian por los roles base al crear)

Misma prueba (`apps/api/tests/sentencias.rs`), medida el 2026-12-15. Solo cambian dos filas; las demás quedan igual.

| Ruta | Antes (spec 006) | Ahora | Por qué |
|---|---|---|---|
| POST /v1/empresas | 3 | 7 | + `BEGIN`, `set_config`, `INSERT` de los roles base y `COMMIT` |
| GET /v1/empresas/{id}/roles (primera vez: crea los base) | 9 | desaparece | ya no hay «primera vez»: los roles existen desde que se crea la empresa |
| GET /v1/empresas/{id}/roles | 7 | 7 | igual, y ahora sin escribir (la prueba exige que ningún `GET` escriba) |
| las otras 14 rutas | — | sin cambio | topes iguales |

## Fuera de alcance

- Modelos de lectura aparte, proyecciones y eventos (descartado por el dueño por ahora).
- Una base o un esquema de lectura distinto; réplicas de lectura.
- Reestructurar `identidad`.

## Decisiones por confirmar

El agente las tomó para poder avanzar; el dueño las confirma o las cambia.

1. **(Resuelta por el dueño el 2026-12-15.)** Los roles base se crean al crear la empresa, no al listar. Lo que quedó a
   criterio del agente: el pedido de roles va **después** de crear la empresa (los roles apuntan a ella por clave
   foránea; no hay una transacción entre módulos). Si ese pedido falla, la empresa ya existe: se responde el error del
   almacén (503), se deja una traza con su id y repetir `POST /v1/empresas` daría «slug repetido». Por decisión del dueño
   (2026-12-15) se recupera con el **trabajo en segundo plano** de FR-010, sin esperar al siguiente arranque: hasta su
   próxima vuelta (60 s por defecto), `GET …/roles` de esa empresa sale vacío y `POST …/usuarios` dice «el rol no existe».
   La misma tarea completa al arrancar a las empresas que ya existían: no hay migración de datos.
2. **`CargarEmpresa` es un puerto de escritura.** Los comandos de empresas a veces necesitan leer la empresa (permiso de
   un miembro y motivo de un rechazo); lo hacen con la entidad, por un puerto del lado de los comandos, no por el de
   lectura.
3. **Los adaptadores de PostgreSQL se llaman `Escritura…Pg` y `Lectura…Pg`** (antes `RepoEmpresasPg` y `RepoUsuariosPg`):
   un tipo por lado, sobre el mismo `PgPool`.
4. **Estructura de archivos por lado dentro de las carpetas que ya existían** (`ports/inbound`, `ports/outbound`,
   `use_cases`), y no carpetas `comandos/` y `consultas/` nuevas, para respetar la sección 3 de `arquitectura.md`.
5. **Cumplir ARCH-04 por las API** (decisión del dueño, 2026-12-15, tras la revisión). Una primera versión completaba los
   roles con una función SQL `SECURITY DEFINER` que leía `empresas.empresas`; se descartó porque un módulo no lee las
   tablas de otro, ni siquiera dentro de una migración o una función, y porque abría un permiso nuevo para `crm_app`. Se
   borraron las migraciones 0005 y 0006 (aún no estaban fusionadas) y la función. Ahora la composición (`apps/api`) lista
   las empresas con la API de empresas y le pide a usuarios sus roles con la suya, como `crm_app`, sin ningún permiso
   nuevo. Si alguien ya había migrado una base local con esas dos migraciones, esa base debe rehacerse (sqlx se quejaría
   de migraciones aplicadas que ya no existen).
6. **`ConsultaEmpresas` gana `ids(despues, limite)`**, una página de ids de todas las empresas (también las suspendidas),
   para recorrerlas sin cargar todo de golpe. Es la única forma que tiene la composición de enumerar empresas por la API.
7. **Crear una empresa pasa de 3 a 7 viajes** (ver la tabla). Son los 4 de la transacción de los roles base (`BEGIN`,
   `set_config`, el `INSERT` y `COMMIT`); `GET …/roles` por primera vez baja de 9 a 7.
