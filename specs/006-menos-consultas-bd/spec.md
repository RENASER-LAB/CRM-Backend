# Especificación: Menos viajes a la base de datos

**Rama**: `feature/menos-consultas-bd` (sale de `feature/login-keycloak`)

**Creada**: 2026-12-15

**Estado**: Medida («antes» tomado); por implementar

**Pedido del dueño**: «no hacer tantas consultas en la bd, con programación funcional». Se lee así: menos idas y
vueltas a PostgreSQL por pedido HTTP, sin consultas repetidas ni lecturas que nadie usa, y el código de acceso a datos
armado con funciones puras e iteradores (`map`, `filter`, `collect`), sin bucles con estado mutable cuando no hace
falta. Con el mismo comportamiento: los mismos códigos de respuesta, la misma seguridad por fila y el mismo control de
versión.

## Cómo se mide *(la medida es parte de la spec)*

`apps/api/tests/sentencias.rs` hace un pedido real a cada ruta de `/v1` contra PostgreSQL 18 de prueba y cuenta los
**viajes** a la base. SQLx deja un evento de `tracing` (destino `sqlx::query`) por cada sentencia que ejecuta
(`QueryLogger`, sqlx-core 0.9.1) y la prueba los guarda con un suscriptor propio. SQLx no registra el `BEGIN`, así que
un viaje es: cada sentencia registrada (incluido `COMMIT`) más un `BEGIN` por transacción (cada transacción de
`plataforma::bd` empieza con un `set_config`).

Comprobación contra el servidor (2026-12-15): con `log_statement = 'all'` en la base de prueba, la ruta
`POST …/usuarios/{usuario}/activar` dejó 19 líneas (`BEGIN`, `COMMIT` y cada `execute`), igual que los 19 viajes que
cuenta la prueba; y las cinco rutas de empresas del final dejaron 18, igual que 3 + 4 + 4 + 3 + 4. Por tanto la prueba
cuenta lo que PostgreSQL de verdad recibe.

Cada fila es una ruta con la persona ya enlazada (Administradora de la empresa), salvo las de empresas que solo
puede hacer admin-plataforma (token sin persona: `persona_de` + `por_correo` en cada pedido) y las que dicen otra cosa
en su nombre.

## Antes (rama `feature/login-keycloak`, commit `61aab5d`)

| Ruta | Sentencias registradas | Viajes |
|---|---|---|
| POST /v1/empresas | 4 | 4 |
| GET /v1/empresas | 3 | 3 |
| GET /v1/empresas/{id} (primer pedido: enlaza la cuenta) | 8 | 9 |
| GET /v1/empresas/{id} | 5 | 6 |
| PATCH /v1/empresas/{id} | 4 | 4 |
| POST /v1/empresas/{id}/suspender | 4 | 4 |
| POST /v1/empresas/{id}/suspender (ya suspendida) | 3 | 3 |
| POST /v1/empresas/{id}/activar | 4 | 4 |
| GET /v1/empresas/{id}/roles (primera vez: crea los base) | 10 | 12 |
| GET /v1/empresas/{id}/roles | 11 | 14 |
| POST /v1/empresas/{id}/usuarios | 13 | 16 |
| GET /v1/empresas/{id}/usuarios | 11 | 14 |
| GET /v1/empresas/{id}/usuarios/{usuario} | 11 | 14 |
| PATCH /v1/empresas/{id}/usuarios/{usuario} | 12 | 15 |
| POST /v1/empresas/{id}/usuarios/{usuario}/suspender | 15 | 19 |
| POST /v1/empresas/{id}/usuarios/{usuario}/activar | 15 | 19 |

### De dónde salen los viajes de más

1. **Identidad, en cada pedido de una persona (5 viajes):** `persona_de` (1) y `membresias_de`, que abre transacción:
   `BEGIN`, `set_config`, `SELECT`, `COMMIT` (4).
2. **`asegurar_base`, en cada ruta de usuarios (4 viajes, otra transacción):** cuenta los roles base aunque ya estén.
   Solo hace falta cuando alguien pide la lista de roles: nadie puede nombrar un rol que no ha visto, y una persona
   solo existe en la empresa si tiene un rol.
3. **`suspender` y `activar` de personas (10 viajes):** leen la membresía en una transacción para preguntarle al dominio
   si ya está en ese estado, y luego `cambiar_estado` hace `UPDATE … WHERE estado <> $3` (que ya es idempotente) y
   vuelve a leer en la misma transacción. La primera lectura es de más.
4. **Escribir y volver a leer (1 viaje de más):** `agregar`, `cambiar_rol` y `cambiar_estado` hacen el `INSERT` o
   `UPDATE` y luego un `SELECT` aparte para armar la respuesta.
5. **Empresas:** `crear` confirma la zona horaria con un `SELECT` antes del `INSERT`; `editar`, `suspender` y `activar`
   leen la empresa para decidir el permiso aunque quien pide sea admin-plataforma (que puede todo) y la base ya diga
   «no existe» o «cambió» si el `UPDATE` no toca nada.

## Requisitos

- **FR-001**: Cada ruta de `/v1` DEBE mandar menos viajes que antes (la tabla «después» lo muestra) sin cambiar su
  respuesta: mismos códigos, mismos cuerpos, mismos errores.
- **FR-002**: Una prueba DEBE fijar el máximo de viajes de cada una de las 13 rutas (y de los casos que cambian el
  número: persona sin enlazar, roles por primera vez, estado ya aplicado) y fallar, con la lista de sentencias de esa
  ruta, si alguna manda más.
- **FR-003**: La seguridad por fila (`app.empresa_id`, `app.usuario_id`), el control de versión y la regla «una
  persona, una cuenta» DEBEN quedar igual; las pruebas que ya existían DEBEN seguir pasando sin cambiarles lo que
  comprueban.
- **FR-004**: Ninguna consulta DEBE juntar tablas de dos módulos (ARCH-04): entre módulos, solo por su API.
- **FR-005**: El código nuevo de acceso a datos DEBE ser funcional: lo que se arma de filas (roles que faltan, páginas,
  respuestas) con funciones puras e iteradores, probadas sin base.
- **FR-006**: No se agregan crates.

## Fuera de alcance (decisión del dueño si lo quiere)

- Guardar en memoria las membresías de la persona unos segundos, como ya se hace con la introspección de Keycloak. Quitaría
  otros 4 viajes por pedido, pero una suspensión tardaría hasta ese tiempo en aplicarse: es una decisión de seguridad.
- Guardar en memoria el enlace cuenta-persona (`persona_de`): el enlace nunca cambia ni se borra con la app, así que
  sería seguro; queda sin hacer porque suma estado compartido que el dueño no pidió.
- `test_before_acquire` del pool (por defecto, SQLx comprueba la conexión al sacarla del pool): no cuenta en esta
  medida y cambiarlo es una decisión de resiliencia.
