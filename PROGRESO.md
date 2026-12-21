# Progreso — crm-backend

Se lee al empezar y se actualiza al cerrar cada sesión. Solo lo comprobado; lo demás dice «sin confirmar».
Corto a propósito: lo viejo se borra (queda en git).

## Estado — 2026-12-18 (spec 025, RAG de documentos, rama `feature/spec-025`)
- **Hecho:** documentos de la IA con vectores (pgvector 0.4.2, imagen `pgvector/pgvector:0.8.7-pg18` en local, pruebas y CI),
  migraciones `ia/0006_rag.sql` y `usuarios/0019_permisos_de_documentos.sql`, permisos `documentos:ver` y `documentos:manejar`,
  rutas `/v1/empresas/{e}/documentos…`, trabajador de vectores supervisado (`CRM_EMBEDDINGS_*`, clave en `CRM_IA_CLAVES`),
  búsqueda por similitud (`ia_api::RecuperacionIa`, sin ruta) y el filtro por rol también en el texto completo del agente.
- **Nunca se llama a OpenAI:** pruebas y E2E usan el falso de `POST /v1/embeddings` (`servicios_falsos` y las pruebas de Rust).
- Se avisó a quien lleva `publicaciones` del cambio de `BibliotecaIa::buscar` y `BuscarFuentes::buscar`. Ambas reciben a quien pidió.
- **Verificado en 4848603.** Tras corregir #74 y #75 pasaron la verificación rápida, la completa y el E2E local con
  PostgreSQL 18, pgvector y el proveedor simulado. El arnés registró 288 escenarios con prueba y 222 marcas de seguridad.
  La verificación independiente contó 1 633 pruebas y 40 repeticiones de concurrencia.
- ZAP informó una alerta baja de marca de tiempo en empresas y una informativa de respuestas de cliente. Ninguna alta o
  media. Los 11 errores de correo fueron los provocados por la prueba. Queda la revisión del dueño antes de fusionar.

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

## Estado verificado — 2026-12-15 (fase 1, rama `feature/fase-1-empresas-usuarios`)
- Código en Rust: workspace con `kernel`, `plataforma`, módulos `empresas` y `usuarios` (cinco crates cada uno),
  `apps/api` y `architecture-tests`. Spec, plan y tareas en `specs/001-empresas-usuarios/`.
- `scripts/verificar.sh` en 0 con 71 pruebas (unitarias, casos de uso, capas, integración HTTP contra PostgreSQL 18
  en Docker y arquitectura). `scripts/e2e.sh` en 0: 18 de 18 con el servicio real; registro sin errores.
- Revisor independiente (Sonnet 5.5): «falla» en la 1.ª ronda (5 hallazgos), «ok» en la 2.ª. Queda abierto el
  hallazgo 3, que pasó a ser el issue #3: cada empresa guarda su propio nombre para la persona (rama
  `fix/3-nombre-por-empresa`).
- La app usa `crm_app` (solo SELECT, INSERT y UPDATE); migra `crm_migraciones`, dueño de las tablas.
- Decidido por el dueño el 2026-12-15: 8 crates de apoyo aprobados, Keycloak en Docker como proveedor de login,
  PostgreSQL 18 y claves foráneas entre módulos. Sin login todavía: el servicio escucha solo en 127.0.0.1.

## Estado verificado — 2026-12-15 (login, rama `feature/login-keycloak`, sobre `fix/3-nombre-por-empresa`)
- Spec 003 (`specs/003-login-keycloak/`): T1 a T6 hechas. Módulo `identidad` (4 crates, sin `api`): introspección con
  `oauth2` 5.0 y `reqwest` 0.12.28 (el dueño cambió `openidconnect` por la vulnerabilidad de `rsa`), caché de 15 s solo
  de sesiones activas, tope de 4 KB por token y 32 llamadas a la vez a Keycloak, audiencia exigida.
- Una persona, una cuenta de Keycloak (UNIQUE). Política de solo lectura `propias` en `usuarios.membresias`.
  `kernel::Acceso::registrar` deja cada negación en las trazas. `chrono` es excepción anotada (ADR 0001).
- `scripts/verificar.sh` en 0 con 120 pruebas; `scripts/e2e.sh` en 0 con 35 comprobaciones contra Keycloak 26.8.2 y
  PostgreSQL 18 reales (realm de desarrollo en `deploy/local/keycloak/`). Revisor: «falla» en la 1.ª ronda (3 bloqueos,
  arreglados en 4 commits).
- Pendiente antes de desplegar: TLS hacia Keycloak (hoy http en local; no hay crate de TLS aprobado).

## Estado verificado — 2026-12-15 (notificaciones, rama `feature/notificaciones`, sobre `feature/cqrs-ligero`)
- Spec 010 (`specs/010-notificaciones/`): módulo `notificaciones` de cinco crates. Cola persistente en
  `notificaciones.envios` (idempotente por clave, seguridad por fila, `crm_app` sin `DELETE`), trabajador de Tokio
  supervisado (`SKIP LOCKED`, arriendo, reintentos con espera creciente y tope) y envío por SMTP con `lettre` 0.11.26 y
  rustls. Modo `local` (Mailpit, sin TLS) solo con loopback; `tls-implicito` y `starttls` con TLS obligatorio y sin
  retroceso. Primer caso real: al agregar a una persona a una empresa se le avisa por correo, una sola vez.
- Variables nuevas, obligatorias: `CRM_SMTP_MODO`, `CRM_SMTP_HOST` y `CRM_SMTP_REMITENTE` (y `CRM_SMTP_PUERTO`,
  `CRM_SMTP_USUARIO` y `CRM_SMTP_CLAVE` según el modo). Mailpit en `deploy/local/compose.yaml`.
- `scripts/verificar.sh` en 0 (243 pruebas, rama rebasada sobre `feature/cqrs-ligero` en `e1d8c65`, más las 5 repeticiones de las de concurrencia) y `scripts/e2e.sh` en 0 (43
  comprobaciones, entre ellas el correo recibido en Mailpit). El revisor dio «falla» en la 1.ª ronda (el arriendo no cubría
  el lote, más seis menores); la ronda de arreglos está hecha y falta la 2.ª ronda del revisor y el verificador.
- Decisiones por confirmar con el dueño al final de la spec (la más importante: el aviso se encola en su propia transacción).

## Estado verificado — 2026-12-15 (contactos, rama `feature/fase-3-contactos`, sobre `feature/fase-2-auditoria`)
- Spec 015 (`specs/015-contactos/`): módulo `contactos` de cinco crates, esquema propio con su registro de migraciones, seguridad
  por fila con `FORCE`, `crm_app` sin `DELETE` y solo `INSERT` en identidades, consentimientos y auditoría. Rutas
  `/v1/empresas/{e}/contactos` (lista con búsqueda, ver, crear, editar con versión y consentimiento) y API pública `contactos-api`
  (`buscar_o_crear_por_telefono` idempotente y `resumen`). Permisos `contactos:ver` y `contactos:manejar` (migración 0007 de usuarios).
- Las pruebas de seguridad se demostraron fallando (13 roturas, evidencia en el commit «las pruebas de seguridad se demostraron
  fallando»). Decisiones del agente por confirmar con el dueño: al final de la spec.

## Estado verificado — 2026-12-16 (chats, rama `feature/fase-3-chats`, sobre `feature/fase-3-contactos` y `feature/usuarios-con-permiso`)
- Decisiones del dueño del 2026-12-16 hechas: una cuenta de servicio por número (`client_id` en la línea, retirada el 2026-12-17; la empresa y la
  línea salen del token), permiso `chats:administrar` (solo el Administrador), marcar leído, reenviar un mensaje fallido, `GET
  …/asesores` con `usuarios_api::ConsultaPersonas::con_permiso`, y las rutas `POST`/`PATCH` de `lineas`, `plantillas` y
  `respuestas-rapidas` (con `version` y auditoría). Pruebas: `apps/api/tests/chats_administracion.rs` (017-A34 a A37).
- Topes de viajes nuevos (`sentencias.rs`): crear número 10, editarlo 12, crear o editar plantilla o respuesta rápida 8.
- Seguridad nueva demostrada fallando (cada ruptura se vio caer y se restauró): sin `chats:administrar` en el caso de uso, 404 de otra
  empresa vuelto 403, responsable que no atiende aceptado y un `GRANT UPDATE (telefono_e164)` a la app.
- `scripts/verificar.sh` y `scripts/e2e.sh` en 0 (161 comprobaciones; el E2E usaba las cuentas de servicio por número, retiradas el 2026-12-17). Sin revisor ni verificador
  independientes todavía. Siguen pendientes del dueño las preguntas abiertas de la spec 017.

## Estado verificado — 2026-12-15 (chats, rama `feature/fase-3-chats`, sobre `feature/fase-3-contactos`)
- Spec 017 (`specs/017-chats/`): módulo `conversaciones` de cinco crates, esquema propio con 12 tablas (seguridad por fila con
  FORCE, claves foráneas compuestas con `empresa_id`, `crm_app` sin `DELETE` ni corrección de lo que no se corrige), permisos
  `chats:ver` y `chats:atender` (usuarios 0008), rutas del equipo en `/v1/empresas/{e}/…` (la API de cuenta de
  servicio por número, que tuvo esta pieza, se retiró el 2026-12-17).
- Los mensajes del equipo salen por una cola de salida (`conversaciones.salidas`: arriendo de 120 s, 5 arriendos, lote de 50)
  que leía y confirmaba una cuenta de servicio (retirado el 2026-12-17); el contrato público era `SalidaDeMensajes`, para que Meta envíe
  directo más adelante.
- `scripts/verificar.sh` en 0 (546 pruebas contadas con las repeticiones de concurrencia) y `scripts/e2e.sh` en 0 (135 comprobaciones,
  con la sección «Chats» y las cuentas de prueba por `client_credentials`, retiradas el 2026-12-17). Seguridad demostrada fallando: 7 rupturas en la base y 10 en el
  código, cada una vista caer y restaurada. Sin revisor ni verificador independientes todavía.
- Pendiente del dueño: las 12 preguntas y las 6 decisiones del agente al final de la spec.

## Estado verificado — 2026-12-15 (seguimiento, rama `feature/fase-4-seguimiento`, sobre `feature/fase-3-contactos`)
- Spec 018 (`specs/018-seguimiento/`): módulo `seguimiento` de cinco crates, esquema propio con su registro de migraciones y
  seguridad por fila con `FORCE`; 11 rutas bajo `/v1/empresas/{e}/seguimiento` (bandeja con estado calculado y alerta a los 15 min,
  kanban, ficha, crear, mover de etapa con versión, asesor, tarea hecha, interacción, tareas de hoy, resumen y rendimiento).
  Cada persona ve lo suyo; con `seguimiento:ver_todo`, toda la empresa. Permisos nuevos en la migración 0009 de usuarios. Crea el
  contacto por `contactos-api`. La primera interacción humana marca `atendido_en`; la automática (retirada el 2026-12-17) no.
- Pruebas: 22 de casos de uso, 25 de integración y 11 topes de viajes nuevos; las de seguridad se demostraron rompiendo a propósito
  (RLS apagada, `DELETE` y `UPDATE` dados a `crm_app`, alcance siempre «todo», permiso sin comprobar, versión sin exigir, auditoría
  sin escribir): cada una hizo fallar su prueba y se restauró. `scripts/verificar.sh` en 0 y `scripts/e2e.sh` en 0 (128 comprobaciones,
  con la sección «Seguimiento»); falta el revisor, el verificador independiente y el PR. El 2026-12-16 el dueño decidió: una sola abierta por contacto y marca
  (409 con el id, índice único parcial), cerrar cancela las tareas y reabrir arma la cadencia de nuevo, tomar una sin asesor, asesor con
  membresía activa, solo llamada, correo o WhatsApp marcan la atención, y contactos por lotes (hecho). Pendientes de otras APIs: la
  zona horaria de la empresa (`empresas-api`) y el equipo con `seguimiento:manejar` para el rendimiento (`usuarios-api`).

## Estado verificado — 2026-12-16 (invitaciones, rama `feature/invitaciones`, spec 013 pieza B)
- Escenarios 013-R5 a R8 (repuestos como escenarios numerados): invitar por correo con un rol y por contraseña o Google, reenviar,
  anular, aceptar y listar las pendientes, en el módulo `usuarios` (tabla `usuarios.invitaciones`, migración **0015**). El token solo
  se guarda como hash (SHA-256 que calcula PostgreSQL, sin crates nuevos); todo enlace que no sirve (vencido, usado, anulado, de otro
  correo, sin correo verificado) da el mismo 404. Con contraseña, el backend crea la cuenta en Keycloak con la cuenta de servicio
  `crm-invitaciones` (solo `manage-users`) y Keycloak manda el correo para poner contraseña y segundo factor; el correo de la invitación
  sale por `notificaciones` (`Aviso::InvitacionAEmpresa`). Cada cambio deja su fila de auditoría en la misma transacción.
- **Lo que solo mostró el Keycloak real (26.8.2):** una cuenta de servicio sin el scope `kc-admin-api` recibe 401 en la API de
  administración (el cliente del realm de prueba lo trae), y abrir el enlace de `execute-actions-email` NO verifica el correo: por eso
  `VERIFY_EMAIL` va entre las acciones.
- `scripts/verificar.sh` en 0 y `scripts/e2e.sh` en 0 (sección «Invitaciones», Keycloak y Mailpit reales). Seguridad demostrada fallando:
  se rompió a propósito cada regla (permiso, empresa ajena, vencido, usado, otro correo, hash, auditoría, RLS y permisos de la tabla,
  cuenta de servicio con un rol de más) y cada prueba falló; después se restauró.
- Decisiones del agente por confirmar con el dueño: `specs/013-fase-2-acceso/plan.md`, «Decisiones por confirmar» (vigencia de 7 días,
  `acceso` obligatorio, no borrar la cuenta de Keycloak al anular, enlace `/aceptar-invitacion` y `CRM_URL_APP`, token en el cuerpo del correo).

## Revisión de la pieza B — 2026-12-17 (rama `feature/invitaciones`)
- Issue #45 (013-R13): una sola regla (`Facultad::puede_cambiar_rol`) para cinco acciones: invitar, agregar, cambiar de rol, suspender y
  reactivar; el adaptador la aplica dentro de la transacción que escribe, con el rol vigente. Topes de correo (013-R14): 5 envíos por
  invitación, 1 minuto entre envíos y 50 invitaciones por empresa y día, en la base y a prueba de pedidos simultáneos (429).
  El token del enlace va en el fragmento (`#token=`). Issue #58: notificaciones guarda el enlace en claro.
- Local: aceptación, seguridad, `verificar.sh --rapido` y las pruebas de lo tocado en 0; la verificación completa y el E2E los corre el CI.
  Seguridad vista fallando: reglas rotas (4 de usuarios y 6 de invitaciones fallaron), candado quitado (52 altas en vez de 50).
- Segunda revisión (B10, 2026-12-17): reenviar una invitación de Administrador exige la `Facultad` (seis acciones en 013-R13); aceptar
  exige el hash del token en el mismo `UPDATE`; una sola manera de reconocer al Administrador (`es_rol_administrador`); 013-R15: nadie
  se cambia el rol ni se suspende a sí mismo (403 `no_sobre_si_mismo`) y la empresa no se queda sin Administrador activo (409
  `ultimo_administrador`, con candado por empresa); 013-R16: quien deja de ser Administrador pierde sus invitaciones de Administrador
  pendientes. Límites conscientes en `plan.md` (envío fallido cuenta para el tope, la cuenta de Keycloak queda, facultad leída al inicio).
- Local: pruebas de usuarios, arquitectura y crm-api (invitaciones, administrador, http, auditoria, permisos, sentencias, contrato) en
  0, aceptación y seguridad en 0. Seis reglas rotas a propósito, cada una vista fallando y restaurada: Facultad al reenviar, hash al
  aceptar, sobre sí mismo (integración y casos de uso), último Administrador, candado (sin él pasaron las dos suspensiones en la
  vuelta 1) y anulación de invitaciones. La verificación completa y el E2E los corre el CI.
- Por decidir con el dueño: la vigencia de 7 días sigue siendo la decisión 1 de `plan.md` sin respuesta.

## Siguiente paso
- Login: 2.ª ronda del revisor, verificador, PR (base `fix/3-nombre-por-empresa`) y aprobación del dueño.
- En paralelo, tres features desde el login, cada una en su worktree: los cinco tipos de prueba (004), OpenAPI con
  Swagger y escaneo de ZAP (005) y menos consultas a la base (006).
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

## Estado verificado — 2026-12-15 (spec 012, rama `feature/agente-publicaciones`)
- **Agente de publicaciones** (modelo + arnés) en los módulos `ia`, `publicaciones` y `archivos`, más marcas en `empresas`.
  `scripts/verificar.sh` en 0 y `scripts/e2e.sh` en 0 (6 publicaciones reales hasta `por_aprobar` con servicios falsos).
  Revisado con otro modelo y verificado por un agente independiente.
- **Lo aprendido:** `rig-core` 0.47.2 no trae el agente (está en `rig-agent`, que se quitó: el arnés vive en application) y
  su proveedor `chatgpt` usa la suscripción solo para texto; las imágenes siguen por el puente `chatgpt/` de n8n. La
  suscripción (Codex) no acepta esquema JSON: se pide por prompt y se valida en el código.
- **Varios agentes en un worktree:** commits solo con `specs/012-agente-publicaciones/commit.sh` (índice propio, solo
  archivos) y `compartido.sh` antes de tocar lo compartido (incidentes I-001, I-002 e I-003).
- **Sin confirmar:** la prueba con la cuenta real de ChatGPT (la autoriza el dueño) y el correo a Coordinación por cupo
  agotado (PR aparte cuando entren #17 y #21).
- **Siguiente paso:** que el dueño revise y apruebe el PR de la spec 012.


## Estado — 2026-12-17 (sin chatbot, rama `feature/sin-chatbot`, sobre la spec 028)
- **El chatbot va aparte** (decisión del dueño, 2026-12-16, regla en `AGENTS.md`). Se quitó del servicio todo lo que existía para él:
  las rutas `/v1/bot/*` y `…/devolver-al-bot`, la identidad (rol de realm `bot`, `exigir_bot`, `ResolverBot`, `CuentaBot`, los clientes
  `bot-whatsapp-a` y `-b` del realm de prueba), `client_id` y la marca repetida de `lineas_whatsapp`, la política y la función por cuenta,
  la tabla `calificaciones`, el estado, la sección, el motivo, el destino de pase y el autor `bot`/`ia` y el puerto
  `RegistrarInteraccionDelBot` de `seguimiento-api` (queda `RegistrarDesdeLanding`). Migraciones nuevas: `conversaciones/0006_sin_chatbot.sql` y
  `seguimiento/0008_sin_chatbot.sql` y `usuarios/0016_descripcion_de_chats_atender.sql`, que convierten lo guardado antes de apretar los CHECK (ver los mensajes de commit).
- **Se queda:** la bandeja del equipo, números, plantillas, respuestas rápidas, canales y la cola de salida (`salidas`), que se lee con `SalidaDeMensajes` (arrendar y confirmar) como caso de uso interno sin ruta HTTP; el envío real
  la usará. La recepción de un mensaje de un contacto es el caso de uso interno `RecibirMensajes` (`ServicioMensajeria`), sin ruta HTTP; el
  E2E y la demo abren sus chats con `apps/api/examples/recibir_mensaje.rs`. Un chat nuevo nace `esperando`.
- Las tablas del chatbot del diseño (`docs/bd/modelo.txt`) no se borraron: quedan marcadas «chatbot: aparte, a futuro».
- Aviso: `sqlx::migrate!` no recompila al agregar un archivo de migración; tras sumar una, `touch` al `lib.rs` del crate `outbound` (o
  `cargo clean -p <crate>`) o la prueba no la ve.

## Estado verificado — 2026-12-16 (spec 027, rama `feature/registro-landing`)
- **Registro desde la landing** (parte de seguimiento y contactos del plan 024): `seguimiento_api::RegistrarDesdeLanding` y
  `contactos_api::RegistrarAceptacionDeLanding`. Contacto por teléfono y consentimiento (una fila por cobertura, con versión, texto e IP) en
  UNA transacción de contactos; lead con respuestas, oportunidad (reusa la abierta, decisión D8) y cadencia; idempotente por
  `(empresa, vía, id_externo)`, también a la vez; marca comprobada contra empresas y con clave foránea; auditoría `sistema` sin datos
  personales. El lead puede llegar incompleto y completarse con el mismo `id_externo` (`ResultadoRegistro`: quien llama avisa una sola vez,
  cuando `quedo_completo()`). Quien se dio de baja y vuelve a aceptar queda aceptado otra vez. Sin ruta HTTP: el receptor es de la spec 024.
  Cada prueba de seguridad se demostró fallando (evidencia en el informe de la pieza).
- **Interesados:** va SIN tablas nuevas, en otra pieza (mapa en la spec 027); aquí quedó resuelto por el lead incompleto.
- **Pendiente:** la ficha y la bandeja de seguimiento no dicen si el lead está incompleto (cambia DTO y OpenAPI).
- **Respondido por el dueño (2026-12-17):** con la marca archivada el lead se guarda igual, y quien se vuelve a registrar deja una nota en su historial.

## Campañas y registro de la 024 · B1 local · 18 de diciembre de 2026

- Rama `feature/spec-024-codigo` sobre la fase 5. Se trabaja en local hasta que el dueño integre esa fase. F24 sigue pendiente.
- Con PostgreSQL 18 se reprodujeron tres errores. Un 403 dejaba dos campañas al reintentar, se publicaba HTML sustituido sin revisar y la prueba perdía al solicitante. Las mismas pruebas pasaron al comprobar la lectura de la ficha antes de guardar, ligar la revisión al archivo y conservar el identificador firmado de quien pidió la prueba. Se comprueba también que un resultado tardío de la revisión anterior falla y que el clic de WhatsApp se conserva en el origen del lead.
- Un registro parcial y su envío completo comparten lead. Reintentar el del último cupo no reserva dos veces. Se probaron la atribución sin duplicar contactos, la paginación con marcas ocultas y la recuperación sin que una reserva vencida pueda cerrar la siguiente. El guion de medición se probó con un Pixel local de carga tardía.
- La verificación rápida y las pruebas seleccionadas de la ronda T10 salieron en 0. En esta carpeta, `target/continuidad-024/t10-rojo.log` conserva los tres fallos y `t10-http.log` el contraste. La comprobación posterior de la revisión tardía está en `t11-http.log`.
- Por resolver con el dueño en #96 está qué respuesta dar al rol que puede escribir y carece de lectura. Por ahora un 403 ocurre antes de escribir. También falta la respuesta de negocio al agotar los cupos después de guardar el lead. Se conserva el error reintentable.
- En #99 queda validar la apertura HTTP real del enlace y el dominio propio. La decisión X1 conserva solo la página en edición y la última aprobada. Faltan la caché de recursos inmutables, la integración posterior del generador y los otros bloques, la relación de IA de #54 y la aprobación visual. Los escenarios de B1 distinguen las 13 tablas actuales y los cuatro módulos de las 14 tablas y cinco módulos del alcance completo.

## Verificación de B1 y la integración web · 18 de diciembre de 2026

- En `5899d55` pasaron `scripts/verificar.sh --rapido`, `scripts/verificar.sh` (1.920 pruebas y 40 repeticiones de concurrencia) y `scripts/e2e.sh`. El registro no mostró pánicos. OWASP ZAP informó una alerta baja sobre el tipo de contenido de `medicion.js` y una informativa por respuestas 4xx. En el E2E de la página pública, Maestro confirmó que el registro rechazó el envío sin consentimiento y conservó un solo lead al reintentar.
- Se comprobaron las claves externas de empresa (#103) y la exigencia de una página antes de publicar una campaña con cuestionario (#104). Chats salta las filas ocupadas al cerrar salidas agotadas (#105, PR 107). El navegador ya puede enviar `x-request-id` a la API desde los orígenes habilitados (#106, PR 108). Ambos PR pasaron sus verificaciones en GitHub. B1 queda local hasta la integración de la fase 5 (PR 73).
- Con Keycloak, PostgreSQL 18 y proveedores de ensayo, la web `d882d9f` permitió generar tres piezas y recuperar la respuesta de un chat tras salir y volver. Tras perder un 202 y recargar, la imagen conservó su trabajo. En `742d959` se comprobaron las tres fichas sin etiquetas repetidas y la lectura del carrusel en Coordinación. En total pasaron seis recorridos de Maestro entre las dos versiones, 159 pruebas en la última compilación con Keycloak y 147 controles de la demo integrada en Brave.
- Informe local con capturas, accesos, recorridos y alcance en `.arnes/evidencia/integracion-18/index.html`. Comprobantes en `target/integracion-18/`. Siguen pendientes la descarga autorizada de las láminas, las decisiones de Coordinación y la integración de los módulos de demostración. No se publicó contenido en redes.

## Invitaciones por empresa y aceptación · 18 de diciembre de 2026

- En el frontend se entregaron los borradores 9 a 14 de Marketing, Coordinación y Atención. Los PR 15 y 16 de invitaciones parten del 12. Solo el dueño aprueba y fusiona. Los PR 107 y 108 de Rust tienen además su propia verificación y E2E locales en 0, con 1.565 y 1.564 pruebas respectivamente y 40 repeticiones en cada rama.
- Se probó en local la integración de las specs web 017 y 018 con la 013 de Rust. La versión conjunta `40271df` pasó 170 pruebas con Keycloak y 147 controles de la demo. En cinco recorridos de Maestro, Rosa invitó a Beto, le reenvió el correo, Beto aceptó y entró en Marketing, se rechazó la reutilización y Rosa anuló otra invitación. También fallaron con el 404 previsto el enlace anterior y el intento con correo ajeno. El buzón fue Mailpit. La opción de Google se ensayó con una cuenta verificada del Keycloak local.
- La API decide el rol vigente al entrar. Para una empresa, el rol Administrador abre `/administracion` tras elegir membresía. Una cuenta `admin-plataforma` puede listar empresas por la API, pero no tiene panel global en la web. La raíz corresponde a Gerencia.
- El HTML de esta ronda tiene 11 guiones de Maestro y 24 capturas de prueba. Las 29 rutas del panel se revisaron sobre las ramas de la entrega. Seis leen la función principal desde Rust, ocho mezclan datos reales y acciones pendientes, quince siguen en demo. Los comprobantes de esta parte están en `target/invitaciones-18/`. Se desmontaron los laboratorios locales de contenido e invitaciones.

## Una API para las 23 pantallas · 18 de diciembre de 2026

- Ricardo aprobó integrar 020, 023 y 024 B1 en una rama de prueba. En `feature/api-pantallas-23` el código `6e1cab1` pasó la verificación rápida y la completa con 2.019 pruebas, 40 repeticiones y 627 comprobaciones E2E. Las dos actualizaciones conservaron el rol de prueba tras reiniciar. ZAP mantiene una alerta baja de tipo de contenido en `medicion.js` y una informativa de respuestas 4xx. No hubo pánicos ni errores nuevos.
- El frontend `0bf29cc` pasó 207 pruebas con Keycloak y 147 controles de demo en Brave. Las ocho pantallas parciales y las quince de demo se comprobaron con la misma API. Pasaron siete guiones de Maestro y 92 mediciones en Chromium. Se volvió a leer el texto del chat en cola, se registró una llegada, se generó contenido sin ejecutar n8n y se confirmó una aprobación. Se comprobó el guardado de una interacción, un borrador editado y una cuenta de ensayo sin autorización externa.
- F30 pasa en local. Las 11 ramas web están en aprobación del dueño, PR 17 a 27 del frontend. El pedido de la API queda local mientras el PR 73 de fase 5 esté abierto. El siguiente paso es contrastar la base al integrarse esa fase y volver a verificar los cambios antes del PR remoto. Nada se fusionó ni se publicó en servicios externos.
- [Pedido y evidencia](specs/030-api-pantallas/pedido-de-cambios.md) y [guiones](specs/030-api-pantallas/maestro/README.md). Informe y ZIP locales en `.arnes/evidencia/pantallas-23/`. La consola de plataforma y las limitaciones de 023 y 024 siguen pendientes.

## 2026-12-18 · 031 · Generador local de campañas

- Sobre la API única, el código `c984cda` pasó la verificación completa y el E2E con PostgreSQL 18 de prueba. El verificador independiente confirmó las trazas. La web conjunta con 033 y 034 pasó 225 pruebas y cuatro recorridos de Maestro. La consola general quedó probada de forma local.
- F31 pasa en el alcance de [031](specs/031-generador-landing/pedido-de-cambios.md). Ricardo aprobó en local la entrada única y la casilla desmarcada. El alcance de 024, la revisión automática completa de navegador y la paridad del kit se detallan en el pedido. Se mantiene la dependencia de la fase 5 y la revisión del dueño antes de integrar.

## 2026-12-19 · B4 · Paridad local del generador

- La rama local `codex/b4-paridad` en `320b621c` y la 036 en `03a5676` pasaron la verificación independiente. Rust pasó 2 129 pruebas, 40 repeticiones y 694 comprobaciones E2E. El frontend del CRM quedó sin cambios.
- Las 11 secciones y los 21 componentes más Privacidad se comprobaron a 390 y 1440 px. Los 61 tramos de páginas y 53 de estados coincidieron con las dos excepciones del 18 de diciembre. Tras una captura rechazada por variación del degradado, dos corridas completas de páginas pasaron también el control de estabilidad. Maestro Web llegó al registro y produjo 12 capturas.
- [Pedido local de B4](specs/033-revision-local/pedido-de-cambios.md). Pendientes la aceptación visual y la integración que decide Ricardo. La revisión de la paleta se dejó para después. Sin publicación ni fusión.
