# 019 · Plan técnico

**Estado:** aprobado por el dueño el 2026-12-16 (artifact https://claude.ai/artifact/Y4QfjpAiZmCLyFnPk3L8L3). Código cuando
#19 y #22 estén en main (decisión 4), sobre main con permisos y auditoría. La 0010 y su API las escribe esta spec,
avisando a la sesión «crm backend» cada archivo de `usuarios` que toque.

## Diseño
- **Tabla** `usuarios.membresia_marcas` (`docs/bd/modelo.txt:32-34`): `empresa_id`, `membresia_id`, `marca_id`,
  `asignada_por`, `asignada_en`; PK `(empresa_id, membresia_id, marca_id)`.
  - Migración de usuarios **0010** (reservada por la sesión «crm backend»).
  - FK compuestas a `usuarios.membresias` y a `empresas.marcas` (empresas migra antes; marcas tiene
    `UNIQUE (empresa_id, id)`). `membresias` NO tiene `UNIQUE (empresa_id, id)` (su PK es `id` y tiene
    `membresias_unica (empresa_id, usuario_id)`): la 0010 lo agrega. Si hace backfill, FORCE se apaga y se vuelve a
    poner dentro de la migración, como en la 0005.
  - RLS `por_empresa` con FORCE. `crm_app` puede SELECT, INSERT y DELETE: quitar una marca es borrar el vínculo, no a
    la persona, y queda en la auditoría.
- **Regla (dominio, determinista):** `MarcasVisibles::de(rol, asignadas)`:
  - Administrador o Gerencia → `Todas`;
  - sin asignadas → `Todas`;
  - con asignadas → `Solo(asignadas)`.
  - Pruebas: los 5 roles × con y sin marcas.
- **API pública** en `usuarios-api`, dentro de `ConsultaPersonas` (junto a `con_permiso` y `miembros_con_rol`, con sus
  dobles): `marcas_visibles(empresa, usuario) -> MarcasVisibles { Todas | Solo(Vec<MarcaId>) }`.
  La usan publicaciones (mío), chats y seguimiento (de la sesión «crm backend»), y después eventos y ventas.
- **Rutas** (con `marcas:manejar` de la fase 2, cuyo texto dice «…y asignarlas a las personas»; hoy solo el Administrador lo
  tiene; ajeno = 404):
  - `GET /v1/empresas/{empresa_id}/usuarios/{usuario_id}/marcas`;
  - `PUT /v1/empresas/{empresa_id}/usuarios/{usuario_id}/marcas` con `{ "marcas": [uuid…] }`. Reemplaza el conjunto
    (idempotente) y rechaza con 422 una marca de otra empresa o archivada.
- **Auditoría:** `asignar_marcas` con `{antes, despues}` en `usuarios.auditoria` (la de la pieza C), en la misma transacción (forma común, D3).
- **Filtro en publicaciones** (mío): listar y ver devuelven solo las marcas visibles, y pedir una publicación de una marca
  no visible = 404.
  - Chats y seguimiento los filtra su dueño (la sesión «crm backend») con la misma consulta.
  - Eventos y ventas, en la spec 020.

## Pruebas
- Dominio: la regla.
- Casos de uso con dobles.
- PostgreSQL: FK a marca de otra empresa, RLS rota a propósito y privilegios.
- HTTP: 403 sin permiso, 404 ajeno y 422 con marca de otra empresa.
- E2E del criterio 2.
