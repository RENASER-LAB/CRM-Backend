# 001 · Plan técnico

Sigue `arquitectura.md`: monolito modular, hexagonal por módulo, cinco crates por módulo y un workspace de Cargo.

## Crates del workspace
| Crate | Carpeta | Qué tiene |
|---|---|---|
| `kernel` | `shared/kernel` | Ids (`EmpresaId`, `UsuarioId`, `RolId`), páginas y el error del almacén |
| `plataforma` | `platform` | Configuración, trazas, pool de la base, error HTTP, capas de resiliencia, `salud` y `listo`, apagado |
| `empresas-api` | `modules/empresas/api` | Lo que otros módulos pueden pedir: `ConsultaEmpresas` (estado de una empresa) |
| `empresas-domain` | `modules/empresas/domain` | `Empresa`, `Nombre`, `Slug`, `Ruc`, `ZonaHoraria`, `EstadoEmpresa`, errores |
| `empresas-application` | `modules/empresas/application` | Casos de uso y puertos de entrada y salida |
| `empresas-inbound` | `modules/empresas/inbound` | Rutas HTTP y DTO |
| `empresas-outbound` | `modules/empresas/outbound` | Repositorio con SQLx y migraciones (esquema `empresas`) |
| `usuarios-*` | `modules/usuarios/*` | Lo mismo para personas, roles y membresías (esquema `usuarios`) |
| `crm-api` | `apps/api` | Raíz de composición: arma todo y sirve |
| `architecture-tests` | `architecture-tests` | Comprueba con `cargo metadata` que nadie depende de lo prohibido |

## Base
- Dos esquemas: `empresas` (`empresas`) y `usuarios` (`usuarios`, `roles`, `membresias`), cada uno con su propio
  registro de migraciones de SQLx (`<esquema>._sqlx_migrations`).
- Clave foránea de `usuarios.membresias` y `usuarios.roles` hacia `empresas.empresas`.
- `roles` y `membresias` con seguridad por fila (`FORCE`), filtradas por `app.empresa_id`, que cada transacción fija.
- La aplicación se conecta con un usuario **que no es superusuario** (`crm_app`): el superusuario se salta la seguridad
  por fila.
- Ids con `uuidv7()` de PostgreSQL 18. `version` en `empresas`, `usuarios` y `membresias`.

## API (`/v1`)
| Método y ruta | Qué hace |
|---|---|
| `POST /empresas` | Crea una empresa |
| `GET /empresas?estado=&despues=&limite=` | Lista por páginas |
| `GET /empresas/{id}` | Ve una |
| `PATCH /empresas/{id}` | Edita nombre, RUC o zona horaria; exige `version` |
| `POST /empresas/{id}/suspender` · `/activar` | Cambia el estado; repetirlo no hace nada |
| `GET /empresas/{id}/roles` | Los roles de la empresa (crea los 5 base si faltan) |
| `POST /empresas/{id}/usuarios` | Agrega una persona con correo, nombre y rol |
| `GET /empresas/{id}/usuarios?estado=&rol=&despues=&limite=` | Lista por páginas |
| `GET /empresas/{id}/usuarios/{usuario_id}` | Ve una |
| `PATCH /empresas/{id}/usuarios/{usuario_id}` | Cambia el rol; exige `version` |
| `POST /empresas/{id}/usuarios/{usuario_id}/suspender` · `/activar` | Cambia el estado de su membresía |
| `GET /salud` · `GET /listo` | Vivo · puede atender (base incluida) |

Errores: `{"error": {"codigo": "...", "mensaje": "...", "campo": "..."}}` con 400, 404, 409, 422, 503 o 500. El id de
cada pedido va en la cabecera `x-request-id`.

## Resiliencia
Tiempo máximo por pedido (10 s), tope de cuerpo (64 KB), `statement_timeout` en cada conexión, pool con tope y espera
máxima, reintento al arrancar si la base aún no responde, pánicos convertidos en 500 sin detalles y apagado ordenado
con `SIGTERM` o `Ctrl+C`.

## Pruebas
Unitarias del dominio; casos de uso con un repositorio en memoria; integración HTTP contra PostgreSQL 18 de prueba
(`scripts/verificar.sh` lo levanta en Docker y lo borra); pruebas de arquitectura con casos negativos.

## Local
`deploy/local/compose.yaml`: PostgreSQL 18 en `127.0.0.1:15450` y Keycloak 26.8.2 en `127.0.0.1:18450` (el login se
conecta cuando se apruebe el crate que valida sus tokens).
