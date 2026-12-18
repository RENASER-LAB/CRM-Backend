# Contrato del generador

Bajo `/v1/empresas/{empresa_id}/campanas/{campana_id}`, con la sesión del CRM.

| Operación | Entrada | Resultado |
|---|---|---|
| POST `/generaciones` | `clave` (UUID), `ponentes` (lista ordenada de UUID), `indicaciones` opcionales | 202 y ficha del trabajo |
| GET `/generaciones/{trabajo_id}` | Sin cuerpo | 200 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/cancelar` | Sin cuerpo | 200 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/reintentar` | `clave` | 202 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/cambios` | `clave` e `indicaciones` | 202 y ficha del trabajo |
| GET `/landing/descargar` | Sin cuerpo | 200 y archivo ZIP vigente |

La ficha devuelve `id`, `campana_id`, `estado`, `etapa`, `avisos` y `motivo`. Los estados son `en_cola`, `en_curso`, `espera_cupo`, `terminado`, `fallido` y `cancelado`. Se conserva el formato común de error. Un pedido sin sesión recibe 401, un permiso insuficiente 403, una campaña ajena 404, una transición incompatible 409 y un dato inválido 422.

El listado de ponentes se toma de los recursos de marca existentes. El alta exige el permiso para modificar la marca.
