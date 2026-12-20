# crm-backend

<!-- Mapa corto para cualquier agente (≤ 100 líneas). CLAUDE.md lo importa y suma solo lo propio de Claude Code.
     Lo detallado vive en .claude/rules/; aquí no se repite. -->

## Qué es
Backend en **Rust** del CRM de Renaser. Reemplaza los datos de prueba del frontend (`../crm-prototipo`, Next.js) por
datos reales servidos por una API. El frontend ya tiene 5 roles en `main`: Gerencia, Marketing, Coordinación de
marketing, Atención al cliente y Administrador.

Fase 1 en curso: módulos de **empresas** y **usuarios** (`specs/001-empresas-usuarios/`). El servicio es `apps/api`.

## Stack
Decidido por el dueño. Los crates y sus enlaces oficiales están en `.claude/rules/stack-tecnologico.md`.
- **Backend:** Rust + Axum + Tokio + Tower
- **Inteligencia artificial:** Rig + RAG + RMCP
- **Persistencia:** PostgreSQL + SQLx + pgvector
- **Seguridad:** OIDC + RBAC + ABAC

Rust estable 1.100 instalado con `rustup` (`cargo`, `rustfmt` y `clippy`). Sigue **por decidir con el dueño**: los
módulos reales, los crates de apoyo, el proveedor de OIDC y los modelos de IA. No los elijas por tu cuenta.

## Al empezar
0. Lee completas las reglas de `.claude/rules/`: `arquitectura.md`, `stack-tecnologico.md`, `no-inventar.md` y `comentarios.md`. Claude
   Code las carga solo; otros agentes tienen que abrirlas.
1. `git status --short` y `git log --oneline -5`: dónde estás y si hay cambios ajenos.
2. Lee `PROGRESO.md` (estado verificado y siguiente paso) y `funcionalidades.json` (qué pasa y qué no).
3. `arnes estado`: si hay una tarea en curso en esta carpeta, sigue desde su nodo; si no, `arnes iniciar <tarea>`.

## Cómo se verifica
| Comando | Qué hace | Cuándo |
|---|---|---|
| `scripts/verificar.sh --rapido` | arnés válido + formato + `cargo check --locked` + clippy sin avisos + `aceptacion.sh` + pruebas de seguridad marcadas + `cargo audit` y `cargo deny` (necesitan red) | en cada cambio |
| `scripts/verificar.sh` | lo anterior + `cargo check --locked` + todas las pruebas, con PostgreSQL 18 de prueba en Docker | **antes de decir «terminado»**; debe salir en 0 |
| `scripts/e2e.sh` | levanta base y servicio, le hace pedidos reales con `curl`, lo escanea con OWASP ZAP (`scripts/seguridad.sh`) y revisa su registro | después de verificar |
| `docker compose -f deploy/local/compose.yaml up -d` | PostgreSQL 18 (`127.0.0.1:15450`), Keycloak (`127.0.0.1:18450`), Swagger UI (`127.0.0.1:18460`) y Mailpit (SMTP `127.0.0.1:11025`, página y API `127.0.0.1:18470`) para desarrollar | al trabajar en local |
| `arnes correr` | corre el comando del nodo actual y avanza según su código de salida | en el nodo «verificar» del arnés |

- Compilar es pesado: el perfil lo pasa por `~/.config/renaser-e2e/herramientas/pesado.sh` (un trabajo pesado a la vez
  en la máquina y con tope de memoria). A mano, úsalo igual: `pesado.sh scripts/verificar.sh`.
- El resultado es el código de salida. No lo juzgues filtrando la salida con `grep` o `head`.
- El CI (`.github/workflows/verificar.yml`) corre lo mismo en cada PR, pero **sin el núcleo del arnés**
  (`ARNES_OMITIR=1`): ahí solo se revisa que el perfil y sus scripts existan. `arnes validar` se corre en local.
- La app se conecta con `crm_app`, que **no es superusuario**: un superusuario se salta la seguridad por fila.

## Pruebas
Cinco tipos (`specs/004-cinco-tipos-de-prueba/`); un cambio lleva las que le correspondan.
| Tipo | Qué prueba | Dónde vive | Comando |
|---|---|---|---|
| Unitaria | dominio y casos de uso, sin base ni red | `domain/src/` y `application/tests/` | `cargo test --workspace --locked` |
| Integración | HTTP real con PostgreSQL 18 y Keycloak de mentira | `apps/api/tests/`, `*/outbound/tests/` | `scripts/verificar.sh` |
| Aceptación | cada escenario de las specs, por su id (`// Aceptación: 003-H1-E2`) | las de arriba y `scripts/e2e.sh` | `scripts/aceptacion.sh` |
| E2E | el servicio con PostgreSQL y Keycloak reales | `scripts/e2e.sh` | `scripts/e2e.sh` |
| Seguridad | sin sesión, rol, empresa ajena, fila, inyección SQL (`// Seguridad: …`); dependencias | las marcadas; `cargo audit` y `cargo deny` | `scripts/verificar.sh`; ZAP: `scripts/seguridad.sh` (`feature/openapi-swagger-zap`) |

## Roles
| Rol | Qué hace | Qué no hace |
|---|---|---|
| **Dueño** (Ricardo) | decide, escribe la arquitectura, aprueba y fusiona | — |
| **Agente principal** | lleva la tarea por el arnés, reparte, integra e implementa lo pequeño | no se aprueba solo ni fusiona |
| **Explorador** | busca en código y documentación, y devuelve un resumen con rutas | no edita |
| **Implementador** | hace una pieza completa, con sus pruebas | no sale de su pieza ni se califica |
| **Revisor** | audita el diff contra la spec y las reglas, con otro modelo que el implementador | no edita |
| **Verificador** | corre `scripts/verificar.sh` completo y comprueba la evidencia | no arregla lo que juzga |

Orden: implementar → revisar → verificar. Si algo falla, vuelve a implementar con los hallazgos.
- **Un solo agente por defecto.** Se reparte solo si hay piezas independientes o una lectura que llenaría el contexto. Se
  divide por pieza completa (código y pruebas juntos), no por tipo de trabajo.
- **«Terminado» se acuerda antes de escribir código**, en la spec: qué se comprueba y con qué comando.
- **Cada pieza tiene un solo responsable**, anotado en las tareas de la spec. Si se detiene sin entregar, el agente
  principal la reasigna.
- **Lo compartido tiene turno:** hasta 3 implementadores a la vez, cada uno en su carpeta de trabajo y con su base de
  prueba; lo pesado, uno a la vez con `pesado.sh`. Las migraciones de un módulo las escribe un solo agente.
- Al pasar trabajo, entrega la evidencia exacta (comando, salida, `archivo:línea`), no solo una conclusión.

## Reglas que no se negocian
- **No inventes.** Primero se busca en la documentación oficial del stack; sin crates nuevos ni librerías propias, y
  nunca una API de memoria → `.claude/rules/no-inventar.md`
- **El stack es cerrado.** No se cambia ni se le suma nada sin aprobación del dueño → `.claude/rules/stack-tecnologico.md`
- **La arquitectura la escribe el dueño** (v0.1, en revisión): no la edites ni la completes sin que él lo pida. Si
  choca con otra regla, pregúntale → `.claude/rules/arquitectura.md`
- **CQRS ligero:** los comandos van por el dominio y puertos de escritura; las consultas, por puertos de lectura que devuelven vistas → sección 8 de `.claude/rules/arquitectura.md`
- **Comentarios breves y directos** en cada función: cómo funciona y con cuáles se relaciona → `.claude/rules/comentarios.md`
- **Primero el plan, después el código.** Nada de código del backend hasta que el dueño apruebe el plan en un artifact.
- **El chatbot va aparte** (decisión del dueño, 2026-12-16). Lo lleva el dueño fuera de este repositorio y conectarlo es
  una decisión a futuro. Aquí no se construye nada para él: ni bot, ni rutas, ni cuentas de servicio, ni estados, ni
  tablas, ni permisos. Si una pieza parece necesitarlo, pregúntale al dueño antes de escribir. El agente de
  publicaciones y los documentos para la IA no son el chatbot.
- **Nunca probar en producción.** Toda prueba corre en local, con base de prueba y cuentas de prueba. Si algo solo se
  puede probar con un servicio real (Meta, WhatsApp, pagos), se arma en local y se le pregunta al dueño antes.
- **Una prueba de seguridad se demuestra fallando.** Antes de darla por buena se rompe a propósito lo que protege y se
  ve que falla; esa evidencia (qué se rompió y la salida) va en la entrega. Una prueba que no puede fallar no prueba
  nada (incidente I-001 de la spec 011).
- **No declares victoria.** «Terminado» es `scripts/verificar.sh` en 0 y el E2E pasado, no «compila».
- **Cada funcionalidad nueva es una feature**, con su rama y su PR.
- **Un commit por cada función terminada**, a nombre del dueño. El mensaje dice qué hace, a qué afecta y por qué se
  hizo así. Nada de commits que mezclan varias cosas.
- **Cada bug es primero un issue** (`gh issue create --label bug`): qué pasa, cómo reproducirlo y qué se espera. Se
  arregla en un PR que explica qué pasó, por qué y cómo se arregló, y lo cierra con `Closes #N`. Así queda en `.github/`.
- Una tarea por rama y por carpeta de trabajo. No toques lo que no te pidieron: un segundo problema va a su propio issue.
- Solo el dueño aprueba y fusiona. Tú dejas el cambio listo con la evidencia.
- Si te falta una regla de negocio o una decisión técnica, pregúntala al dueño, con la opción recomendada
  primero. No la inventes.
- Si algo salió mal, mejora el arnés, no solo el código: `arnes incidente "<qué pasó>"` y ciérralo con una mejora concreta.
- Todo lo del backend vive dentro de esta carpeta; nada suelto en `~/Documentos`.

## Probar en local
`docker compose -f deploy/local/compose.yaml up -d bd keycloak mailpit`, arrancar `crm-api` con las variables de
`scripts/e2e.sh` (base en `127.0.0.1:15450`, Keycloak en `127.0.0.1:18450`, `CRM_ORIGENES_CORS=http://localhost:3000`) y
`scripts/datos-demo.sh` (empresa Renaser con rosa de Administrador y juan de Gerencia). Las cuentas de prueba usan la
clave `solo-pruebas` y el código de `scripts/codigo-otp.sh`. Mailpit muestra los correos en `127.0.0.1:18470`.

## Conexión con el frontend
- `../crm-prototipo` (Next.js, `oidc-client-ts`) entra por Keycloak con el cliente público `crm-frontend` (Authorization
  Code + PKCE S256, sin secreto; vuelve a `http://localhost:3000/auth/callback`) y llama a la API con `Bearer`.
- El backend abre CORS solo a los orígenes de `CRM_ORIGENES_CORS` (separados por comas; sin la variable, a ninguno).
- El frontend lee la API y Keycloak de su `.env` (`NEXT_PUBLIC_*` solo para datos públicos; nunca secretos).

## Varios agentes en paralelo
Cada sesión trabaja en su worktree. Para no pisarse ni duplicar:
1. Antes de tocar algo **compartido** se avisa por mensaje a las otras sesiones del backend (`ListAgents`, `SendMessage`):
   `platform/`, `shared/kernel/`, `apps/api/`, `Cargo.toml`/`Cargo.lock`, `deploy/local/`, `scripts/`, `AGENTS.md`,
   `funcionalidades.json`, `PROGRESO.md`, `.claude/rules/` y las API públicas (`modules/*/api`).
2. Lo que sirve a más de un módulo se propone primero, va a `platform/` y se suma a la tabla de abajo.
3. Cada módulo es de una sola sesión; los demás lo usan solo por su API pública.
4. Si dos necesitan el mismo archivo compartido, lo cambia uno y el otro rebasa.
5. Al abrir un PR se avisa: número, rama base y archivos compartidos que toca.
6. Antes de que el dueño fusione un PR y borre su rama, se corre `scripts/antes-de-fusionar.sh <PR>`: pasa a `main`
   los PR que usan esa rama de base. Si no, GitHub los cierra al borrarla (incidente I-002, PR #14).
7. Cada agente guarda sus archivos temporales solo en su subcarpeta del scratchpad, con el nombre de su pieza.
   Nunca escribe ni borra en la raíz ni en la carpeta de otro: así se pisaron `urls.txt` y `env.sh` entre agentes.

## Piezas que ya existen (úsalas antes de escribir algo nuevo)
Antes de crear una función, un tipo, un trabajo en segundo plano o un script, búscalo aquí y en el grafo
(`graphify-out/`). Duplicar algo que ya existe es una falla de revisión (`no-inventar.md`, «Duplicación»).

| Para | Usa | Dónde |
|---|---|---|
| Conectar, migrar por esquema y transacción con empresa fijada (RLS) | `bd::conectar`, `bd::migrar`, `bd::migrar_hasta`, `bd::transaccion_de` | `platform/src/bd.rs` |
| Traducir errores de SQLx (no disponible, única, foránea) | `bd::error_almacen`, `viola_unica`, `viola_foranea` | `platform/src/bd.rs` |
| Error HTTP común y extractores que validan | `ErrorHttp`, `JsonValido`, `ConsultaValida`, `RutaValida` | `platform/src/http.rs` |
| Capas de resiliencia (tiempo máximo, id de pedido, trazas) y salud | `http::con_capas`, `rutas_salud`, `senal_de_apagado` | `platform/src/http.rs` |
| Configuración por entorno (base, Keycloak, SMTP, intervalos) | `config::Config` | `platform/src/config.rs` |
| Quién pide y qué puede (RBAC por empresa), con traza de negaciones | `kernel::Actor`, `Acceso::registrar`, `ActorActual` | `shared/kernel/src/actor.rs` |
| Ids tipados, versión, páginas con cursor y tope | `id!`, `Version`, `Limite`, `Pagina` | `shared/kernel/src/lib.rs` |
| Sesión de Keycloak en cada pedido | `identidad_inbound::exigir_sesion`, `GET /v1/yo` | `modules/identidad` |
| Datos de una empresa o sus ids (por su API, nunca su tabla) | `empresas_api::ConsultaEmpresas` | `modules/empresas/api` |
| Personas y sus membresías; roles base | `usuarios_api::ConsultaPersonas`, `AsegurarRolesBase` | `modules/usuarios/api` |
| Los roles de una empresa y el rol activo de una persona, por id | `usuarios_api::RolesDeEmpresa` | `modules/usuarios/api` |
| Buscar documentos por significado (RAG) filtrando por empresa, marca y rol en la consulta | `ia_api::RecuperacionIa` (se arma con `crm_api::documentos::recuperacion`); el fragmento al modelo con `ia_domain::como_fuente` | `modules/ia`, `apps/api/src/documentos.rs` |
| Volver vectores un texto con la ruta `embeddings` de la empresa | `EjecutorIa::embeber` y `VectoresDelEjecutor` | `modules/ia/application` |
| Qué marcas ve una persona (Administrador y Gerencia todas; sin marcas asignadas todas; si no, solo las asignadas activas) | `usuarios_api::ConsultaPersonas::marcas_visibles` (se arma con `crm_api::marcas_visibles_de_usuarios`) y `kernel::MarcasVisibles` (`de_actor`, `permite`, `como_filtro`) | `modules/usuarios/api`, `shared/kernel/src/marcas_visibles.rs` |
| Avisar por correo (cola persistente, reintentos, sin duplicar) | `notificaciones_api::EncolarAviso` | `modules/notificaciones` |
| Llamar por HTTP a un servicio propio (puente chatgpt, `render`) con tiempo máximo, tope a la vez y de bytes | `cliente_http::ClienteHttp::post_json` | `platform/src/cliente_http.rs` |
| Publicar, verificar entregas inciertas y medir con el simulador local | `PublicarEnRed`, `VerificarEnRed` y `MedirEnRed` | `modules/publicaciones/application/src/ports/outbound/salida/red.rs` |
| Trabajo en segundo plano supervisado, acotado y con apagado | el trabajador de `notificaciones-inbound` y `roles_base.rs` | `modules/notificaciones/inbound`, `apps/api/src` |
| Comandos y consultas separados (CQRS ligero) | el patrón de empresas y usuarios | `arquitectura.md` §8 |
| Base, Keycloak y Mailpit desechables para pruebas | `bd-prueba.sh`, `keycloak-prueba.sh`, `mailpit-prueba.sh` | `scripts/` |

## Dónde está cada cosa
| Qué | Dónde |
|---|---|
| Frontend (pantallas, roles y reglas de estado ya probadas) | `../crm-prototipo` |
| Documentación de la API: contrato OpenAPI escrito a mano, que el servicio sirve en `GET /openapi.json` y Swagger UI muestra en `http://127.0.0.1:18460` (con el compose) | `docs/api/openapi.json` |
| Diseño de la base (propuesta por aprobar): modelo, SQL, prueba y página | `docs/bd/` (`generar.py`, `probar.sh`) |
| Diseño de base de datos previo (noviembre) | `../crm-prototipo/docs/diseno-bd-tablas.json` |
| Reglas detalladas (no inventar, stack, arquitectura y comentarios). Son locales: `.claude/` no se sube | `.claude/rules/` |
| Specs | `specs/` (se crea con la primera) |
| Script de verificación | `scripts/verificar.sh` |
| Hooks de Claude Code (inicio, grafo primero, tras git y parada) | `.claude/settings.json` → `scripts/ganchos.mjs` |
| Poner al día el grafo de graphify (cuando haya código) | `scripts/grafo-al-dia.sh` |
| Progreso entre sesiones | `PROGRESO.md` |
| Funcionalidades y su estado | `funcionalidades.json` |
| Perfil del arnés (comandos, reglas y presupuestos) | `arnes.perfil.yaml` |
| Núcleo del arnés (grafo, validador y plantillas) | `~/Documentos/arnes` |
