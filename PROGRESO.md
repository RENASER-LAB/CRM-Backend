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

## Spec 023 en revisión · 2026-12-18 · `feature/spec-023`
- Coordinación aprueba o devuelve con nota. Solo quien pidió la pieza puede darle salida directa cuando las reglas lo permiten.
  Las entregas y métricas de Instagram, Facebook y TikTok se simulan localmente. P13 usa `conversaciones_api::ConsultaCanales`.
- La decisión conserva los destinos validados. Si cambiaron, se revierte con 409. Un pedido repetido de destinos o de reglas
  conserva el cambio posterior de otra persona. Las horas explícitas en el pasado se rechazan y omitir la hora permite publicar ya.
- Pruebas negativas en PostgreSQL 18 desechable. Sin comprobar el autor, `solo_quien_pidio_la_pieza_puede_darle_salida_directa`
  obtuvo 200 cuando esperaba 403. Sin RLS en `publicacion_destinos`, `cada_empresa_ve_lo_suyo_y_nadie_borra` vio una fila ajena
  cuando esperaba cero. Ambas pasaron con las protecciones activas.
- `scripts/verificar.sh --rapido` salió en 0. Se comprobaron las 13 rutas nuevas con `apps/api/tests/sentencias.rs`.
  Al evitar la segunda carga de la pieza, el reintento manual bajó de 38 a 29 viajes en la prueba con un destino.
- En la revisión se reprodujeron cuatro fallos y pasaron las 144 pruebas seleccionadas tras corregirlos. La red simulada
  distingue el feed de una historia con el mismo texto (#76). El calendario marca el choque aunque el límite oculte la
  segunda salida (#77). Las reglas conservan el primer identificador enviado por el cliente aunque el valor ya coincida
  (#78). Devolver con una nota que contiene NUL responde 422 y deja la pieza intacta (#79).
- **R10 pendiente.** Falta decidir cómo reprogramar una salida después de aprobar. El plan describe la asignación de
  destinos antes de aprobar y las operaciones de cancelar o reintentar.
- **P3-A pendiente.** La devolución conserva la nota y el historial. Para regenerar la misma publicación, falta resolver cómo
  actualizar su contenido sin debilitar los permisos que protege la spec 012. El E2E actual devuelve una pieza y aprueba otra.
  F23 queda pendiente de ese recorrido y de la decisión de reprogramación.
- En `ff7c2f5`, el 18 de diciembre, la verificación rápida, la completa y el E2E local salieron en 0. Se ejecutaron
  1.663 pruebas y 40 repeticiones de concurrencia. El arnés registró 293 escenarios con prueba y 214 marcas de seguridad.
  Se revisaron los cambios con otro modelo y un verificador independiente comprobó la ejecución.
- La prueba de auditoría compara el rol antes y después de un fallo (#93). El E2E exige un 422 para el flyer que supera
  el tope de Facebook, una sola aprobación de la imagen válida y una sola entrega por red en el simulador (#100).
- ZAP solo informó respuestas 4xx. Las 20.055 líneas del registro incluyen los 11 fallos de correo esperados y ningún
  pánico. La revisión de concurrencia dejó #91 pendiente de reproducir. Ninguna entrega salió a una red real.
