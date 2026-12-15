# Progreso — crm-backend

Se lee al empezar y se actualiza al cerrar cada sesión. Solo lo comprobado; lo demás dice «sin confirmar».
Corto a propósito: lo viejo se borra (queda en git).

## Estado verificado — 2026-12-14
- Carpeta enganchada al arnés (`~/Documentos/arnes`) igual que el frontend `../crm-prototipo`: perfil, `AGENTS.md` (`CLAUDE.md` lo importa),
  este archivo, `funcionalidades.json`, subagentes (verificador y explorador), skill `arnes-flujo`, comandos
  `/arnes-estado` y `/arnes-paso`, y hooks de inicio y de parada. `arnes validar` en 0.
- El perfil usa `stack: otro` porque el núcleo del arnés no trae un perfil base de Rust; los comandos son a mano.
- Rust 1.100.1 instalado con `rustup` (`cargo`, `rustfmt` y `clippy`).
- Sin código. `scripts/verificar.sh` sale en 1 a propósito mientras no exista `Cargo.toml`; con un proyecto de
  prueba fuera de esta carpeta se comprobó que sale en 0 cuando todo pasa y distinto de 0 si falla el formato,
  clippy o una prueba (`--rapido` no corre las pruebas).
- Repo en GitHub: RENASER-LAB/CRM-Backend (privado), rama `main` subida el 2026-12-15. `.claude/` no se sube.
- **Stack decidido por el dueño:** Rust + Axum + Tokio + Tower; Rig + RAG + RMCP; PostgreSQL + SQLx + pgvector;
  OIDC + RBAC + ABAC. Los nombres de los crates y sus enlaces se comprobaron con `cargo info` en crates.io.
- **Dos reglas en `.claude/rules/`**, pedidas por el dueño: `no-inventar.md` (primero la documentación oficial del
  stack; sin crates nuevos ni librerías propias) y `stack-tecnologico.md`.
- `arquitectura.md` **la escribió el dueño** (v0.1, propuesta para revisión). El 2026-12-14 decidió cuatro ajustes, ya aplicados:
  OIDC + RBAC + ABAC; dos repos, con `crm-backend` como raíz del workspace; `inbound` puede leer eventos de la API de
  otros módulos autorizados; y un esquema de PostgreSQL por módulo, con su propio registro de migraciones. El agente
  no la edita por su cuenta.

- **Hooks** (`scripts/ganchos.mjs`, adaptados de los del backend de Renaser 90 días): inicio de sesión, «grafo
  primero» al leer código, grafo al día tras git y parada en «verificar». Probados en un repo Rust de ensayo. Además,
  el hook de git `commit-msg` quita coautorías; vive en `.git/hooks`, no se versiona y se repone al clonar.

- **Roles** en `AGENTS.md` y subagentes `implementador` (Sonnet 5.5) y `revisor` (Opus 5.5), adaptados de la rama
  `arnes/revisar-con-modelos` del núcleo. Las reglas de reparto y el tope de 3 son propuesta del agente, por confirmar.

- **Base de datos (propuesta, 2026-12-15):** 74 tablas multiempresa en `docs/bd/` (`modelo.txt` es la fuente;
  `generar.py` saca el SQL y la página del artifact «Base de datos del CRM»; `probar.sh` la crea en un PostgreSQL 17
  temporal: 23 de 23 comprobaciones). Decidido por el dueño: imágenes, carruseles y análisis con la suscripción de
  ChatGPT de cada empresa; el chatbot siempre con DeepSeek y clave de API. Cada empresa guarda su autorización de Meta
  y TikTok en `integraciones` (el token va en un gestor de secretos, no en la base).
- **Reglas de GitHub en el arnés:** cada funcionalidad nueva es una feature; cada bug, primero un issue; los PR explican
  qué pasó y cómo se arregló (plantillas en `.github/`).

## Siguiente paso
- **El plan lo entrega el dueño** (2026-12-14). Esperarlo; no redactar uno propio.
- Con su plan, revisar lo que haga falta (tablas, rutas de la API y orden de trabajo), sin código hasta que lo apruebe.
  Punto de partida: `../crm-prototipo/docs/diseno-bd-tablas.json` (propuesta de noviembre), comparado con lo que el
  frontend sumó después: responsable de cada número de WhatsApp, aprobaciones de Coordinación, landing y flujo del
  bot, y check-in con QR.
- Primer módulo previsto: login, usuarios y roles (todo lo demás depende de eso).

## A medias o pendiente
- Para el plan: los módulos reales; quién abre la transacción cuando un caso de uso toca varios repositorios; probar
  las migraciones de SQLx con dos esquemas en una misma base (sin confirmar); y aprobar `tower-http`,
  `cargo_metadata`, `syn`, `cargo-audit`, `cargo-deny` y la librería de OpenAPI.
- `verificar.sh` aún no corre todo lo que pide la sección 6 de `arquitectura.md` (`--locked`, `cargo audit`,
  `cargo deny`).
- Sin decidir: crates de apoyo, proveedor de OIDC y su crate, proveedor y
  modelos de IA, y versión de PostgreSQL. Están listados en las reglas como «por decidir con el dueño».
- Lo último publicado de Rig es preliminar (`rig-core 0.48.0-rc.2`); la estable es `0.47.2` (crates.io, 2026-12-14).
  Falta que el dueño la apruebe en el plan.
- **Decisión del dueño pendiente:** reemplazar o no n8n (`~/Documentos/N8NPublicaciones`) con este backend. La
  investigación y sus siete decisiones están en https://claude.ai/artifact/BNk8irkoc6UP27tLkfXDoq (sin código).
- La regla de no inventar todavía no tiene un chequeo que la haga cumplir (por ejemplo, que `verificar.sh` falle si
  `Cargo.toml` trae un crate que no está en la lista aprobada). Se puede sumar cuando exista `Cargo.toml`.
- El paso «revisar» es regla escrita, no nodo del grafo: se vuelve obligatorio cuando el dueño fusione la rama
  `arnes/revisar-con-modelos` del núcleo y se sumen `comandos.revisar` y `modelos` al perfil.
- Hook de cierre de worktrees (el otro backend lo tiene): se suma cuando aquí haya worktrees y remoto.
- El E2E del perfil es «manual»: pasarlo a un script cuando exista el primer endpoint.
- `funcionalidades.json` está vacío: se llena con el plan aprobado.
- Viene del frontend: que el responsable de cada número elegido por el Administrador llegue a Chats se resuelve aquí.

## Sesiones (las cinco últimas)
- 2026-12-14 · Enganche al arnés, stack decidido por el dueño y dos reglas en `.claude/rules/` (no inventar y stack).
  La de arquitectura la entregó el dueño (v0.1). Sin plan y sin código todavía.
- 2026-12-14 · Investigación, sin código: el stack puede reemplazar a n8n en `N8NPublicaciones` (58 flujos), pero
  faltan crates por aprobar (cliente HTTP, S3, OAuth2, fechas, imágenes y CSV) y quedan fuera de Rust el servicio de
  render y el conector de ChatGPT. Respuesta en un artifact; el dueño aún no decide.
