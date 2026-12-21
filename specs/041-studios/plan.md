# 041 · Plan técnico

Sin crates nuevos. Se agrega la feature `process` de Tokio (https://docs.rs/tokio/1.54.2/tokio/process/) solo si `Cargo.lock` no suma dependencias.

## Módulo `modules/studios` (cinco crates)
- `api`: sin consumidores todavía; solo los ids públicos.
- `domain`: `Produccion`, `Material`, `Transcripcion`, `PlanEdicion`, `PerfilMarca` y sus reglas.
- `application`: casos de uso y puertos. El procesador va por etapas y guarda cada una, para retomar.
- `inbound`: rutas HTTP bajo `/v1/empresas/{empresa_id}/studios`, `comandos` y `consultas` aparte (arquitectura §8).
- `outbound`: PostgreSQL (esquema `studios`), montaje con FFmpeg, transcripción con Whisper, agente sobre `ia-api` y skills embebidas.

## Rutas
| Método y ruta | Permiso |
|---|---|
| `POST …/studios/producciones` (202; cabecera `x-request-id`, igual que publicaciones) | `studios:pedir` |
| `GET …/studios/producciones` y `GET …/studios/producciones/{id}` | `studios:ver` |
| `POST …/studios/producciones/{id}/cancelar` | `studios:pedir` |
| `POST …/studios/producciones/{id}/aprobar` y `…/devolver` (con `version`) | `studios:aprobar` |
| `GET …/studios/producciones/{id}/video` | `studios:ver` |
| `POST …/studios/materiales` y `GET …/studios/materiales` | `studios:pedir` / `studios:ver` |
| `GET` y `PUT …/studios/marcas/{marca_id}/perfil` | `studios:ver` / `marcas:manejar` |

## Tablas (esquema `studios`, RLS con FORCE, `crm_app` sin DELETE)
`materiales`, `transcripciones`, `perfiles_marca`, `producciones` (cola con arriendo, intento, etapa, versión, skill y consumo),
`produccion_materiales`, `produccion_planes` (cada intento con su plan y su control de calidad), `produccion_revisiones` y `auditoria`.
Migración de usuarios **0021** para los permisos `studios:ver`, `studios:pedir` y `studios:aprobar`.

## Etapas del trabajador
`transcribir → planear → montar → controlar → revision`. Toma con `FOR UPDATE SKIP LOCKED` y arriendo. Ningún paso lento corre con una
transacción abierta (ARCH-06). Un montaje a la vez (semáforo). Los procesos externos llevan tiempo máximo, argumentos sueltos (nunca una
línea de shell) y se matan al cancelar.

## Carpetas y claves
- Entrada: `<entrada>/<empresa_id>/…`; la raíz de cada empresa es la única que se resuelve (con `canonicalize`, sin enlaces que salgan).
- Salida: `<salida>/<empresa_id>/<produccion_id>/<n>.mp4`; la ruta que se guarda es relativa a la salida.
- Encender Studios exige `CRM_PUENTE_CHATGPT_TOKEN` (el planificador comparte el armado del ejecutor de IA con publicaciones).
- `producciones` es única por (empresa, persona, clave); `produccion_materiales` lleva la marca y sus dos llaves compuestas la incluyen.

## Seguridad
- El texto de una transcripción, una orden o una referencia es dato, nunca instrucción: el plan sale en JSON y lo valida el dominio.
- FFmpeg recibe solo rutas que arma el servidor, con `-protocol_whitelist file` y `-nostdin`. El texto de los subtítulos se escapa.
- Las trazas no llevan transcripciones, órdenes ni rutas completas.
