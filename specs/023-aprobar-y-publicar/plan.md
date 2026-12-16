# 023 · Plan técnico de aprobar y publicar

**Estado:** BORRADOR por aprobar. Parte de `spec.md` (con sus 17 preguntas abiertas). Donde el plan depende de una respuesta lo dice con
«(depende de P#)» y escribe la opción recomendada; si el dueño elige otra, cambia solo esa línea. Sin código hasta que el dueño apruebe
el plan en un artifact. **No suma ningún crate:** todo sale de lo ya aprobado (`axum`, `tokio`, `sqlx`, `time`, `uuid`, `serde_json`).
No hay cliente HTTP de Meta ni de TikTok: por eso este plan no necesita leer la documentación de sus API (se leerá en la spec de las
cuentas reales, con enlaces).

## 1. Hallazgos que cambian el plan
1. **`publicacion_revisiones` ya está migrada** (`modules/publicaciones/outbound/migrations/0001_publicaciones.sql:83-97`, con `GRANT
   SELECT, INSERT`, línea 136). Falta un índice único para que no haya dos decisiones del mismo envío (R4).
2. **No existen** `publicacion_destinos`, `destino_metricas`, `aprobacion_formatos`, `canales` ni `integraciones` como migraciones. Los
   canales no son de `publicaciones` (ARCH-04): hace falta un módulo (P13).
3. **La publicación no guarda cuándo quedó por aprobar**, y `publicacion_revisiones.enviada_en` es obligatoria: hay que sumar una columna.
4. **El trabajador de 012 lee entre empresas** con una política `app.trabajador = '<nombre>'` (`ia` y `notificaciones`:
   `modules/ia/outbound/migrations/0001_ia.sql:177-183`). El de salidas usa el mismo mecanismo, y como las demás tablas tienen RLS por
   empresa, **reclama solo en `publicacion_destinos`** y vuelve a comprobar lo demás con la empresa fijada (§6).
5. **El frontend y la 012 chocan en un punto** (qué pasa con lo que no necesita aprobación, P1) y en otro dato de TikTok (P10); el plan
   escribe la recomendada y el código lo deja en una sola función de dominio (`motivo_de_aprobacion`) para cambiarla sin tocar el resto.
6. **Doble efecto de una llamada externa:** publicar no se puede deshacer. Por eso el estado `publicando` con arriendo, `sin_confirmar` y la
   verificación se copian de n8n (spec, «Cómo publica hoy n8n»), y el simulador permite probarlos con fallos provocados.

## 2. Módulos y crates (según `arquitectura.md` §2-3)
```text
modules/canales/           NUEVO (P13). Esquema `canales`: canales e integraciones (sin secretos)
  api/         canales_api: ConsultaCanales (canal por id, canales de una marca, estado, requiere_autorizacion), tipos CanalId, Plataforma
  domain/      Canal (estado conectado|desconectado, requiere_autorizacion), Plataforma (facebook|instagram|tiktok|whatsapp)
  application/ casos: crear_canal_simulado, desconectar, marcar_requiere_autorizacion; puertos Guardar…/Leer…
  inbound/     /v1/empresas/{e}/canales (listar, crear, estado, requiere-autorizacion)
  outbound/    SQLx + migrations/0001_canales.sql
modules/publicaciones/     EXISTE; se amplía
  api/         sin cambios (no hay eventos ni consultas para otros módulos todavía)
  domain/      + Revision, Decision, Nota, Destino, EstadoDestino, Ubicacion, ReglasAprobacion, LimitesRed, PoliticaReintento, Falta
  application/ + use_cases/{aprobacion, salida, reglas_aprobacion, publicar, verificar, medir, consultas_salida}.rs; puertos nuevos
  inbound/     + handlers de comandos y consultas (rutas del §5)
  outbound/    + SQLx (destinos, intentos, métricas, reglas, revisiones), LeerCanales sobre canales_api, red_simulada.rs; migraciones 0005 y 0006
apps/api/      + trabajador_salidas.rs (mismo patrón que trabajador_publicaciones.rs), composición, configuración
```
`architecture-tests` suma el crate nuevo, `canales` en `MODULOS_CQRS` y las pruebas nuevas del §9. `apps/api/tests/sentencias.rs`, el tope de
viajes de cada ruta nueva.

## 3. Tablas
`docs/bd/` es el diseño aprobado y **no se edita** en esta spec: cada diferencia queda escrita en el encabezado de la migración, como
hizo 012 en `0001_publicaciones.sql:5-18`. Todas con RLS `por_empresa` (patrón de `0001_publicaciones.sql:100-125`) y `FORCE`, sin `DELETE`
para `crm_app`. Una migración ya fusionada no se edita.

| Tabla | Migración | Del diseño | Lo que se suma al diseño (y por qué) |
|---|---|---|---|
| `publicaciones.publicacion_revisiones` | 0005 | sí, ya migrada | índice único `(empresa_id, publicacion_id, enviada_en)`: una sola decisión por envío (R4). Sin `UPDATE` ni `DELETE`. CHECK `decision = 'devuelta' ⇒ nota no vacía` (R3) |
| `publicaciones.publicaciones` | 0005 | sí, ya migrada | columna `enviada_a_aprobar_en timestamptz` (la usa `enviada_en` de la revisión; se llena al pasar a `por_aprobar`, y las filas ya `por_aprobar` toman `creado_en`); `GRANT UPDATE (estado, enviada_a_aprobar_en)` en lugar de solo `estado` |
| `publicaciones.aprobacion_formatos` | 0005 | sí | columna `requiere boolean NOT NULL`: sin ella, apagar una regla pediría `DELETE`. Sin fila = valor inicial (`flyer`, `leads`, `reel`); la fila se escribe al cambiar la regla (R6) |
| `publicaciones.aprobacion_reglas` | 0005 | **no** (depende de P16-A) | `empresa_id` PK, `revisar_todo boolean`: el interruptor «Revisar todo» del prototipo |
| `publicaciones.publicacion_destinos` | 0006 | sí | estados ampliados a `programada, publicando, reintento, sin_confirmar, publicada, fallida, cancelada` (depende de P8-A); columnas `intentos smallint`, `siguiente_intento_en`, `arrendado_hasta`, `enlace` (el permalink de n8n) y `detalle` (avisos como «enviado a la bandeja de TikTok»); CHECK de coherencia (`publicada ⇒ id_externo y publicada_en`; `fallida ⇒ error`; `programada ⇒ programada_para`); índice parcial `(estado, programada_para)` para el reclamo; FK a `publicaciones` y a `canales.canales (empresa_id, id)` (claves foráneas entre módulos, aprobado el 2026-12-15) |
| `publicaciones.destino_intentos` | 0006 | **no** (n8n `publish_attempt`) | `id`, `empresa_id`, `destino_id`, `n`, `modo` (`simulado`), `solicitud jsonb`, `respuesta jsonb`, `estado`, `creado_en`. Solo `INSERT`. Nunca guarda tokens ni textos completos de la red: la solicitud lleva ids, red y largos, no el caption |
| `publicaciones.destino_metricas` | 0006 | sí | CHECK de las cuatro cifras `>= 0`; `GRANT UPDATE` solo de las cuatro cifras (medir dos veces el mismo día reemplaza la fila) |
| `publicaciones.metas_publicacion` | — | sí | solo si P14-B (de lectura); si no, no se migra |
| `canales.canales`, `canales.integraciones` | `canales` 0001 | sí | sin `cuentas_anuncios` ni `cuenta_anuncios_id` (llegan con anuncios); `integraciones` queda lista pero sin escritura ni lectura de `secreto_ref` en esta spec; `UNIQUE (empresa_id, id)` en canales para las FK |
| `usuarios.permisos` / `rol_permisos` | `usuarios` 0010 (el siguiente libre) | sí | los permisos nuevos del §7, igual que 0007 y 0009 |

**Sin DELETE:** quitar un destino = estado `cancelada` (queda el rastro); volver a agregarlo reutiliza la fila por su clave única.

### Máquina de estados del destino (depende de P8-A y P7-A)
| Desde | Hacia | Quién | Condición |
|---|---|---|---|
| — | `programada` | programar o aprobar | la publicación no está descartada; canal conectado; ubicación válida; hora no pasada (R5, R18) |
| `programada` | `publicando` | trabajador (reclamo) | `programada_para ≤ ahora`, publicación `aprobada`, modo ≠ `pausado`; `intentos + 1`, `arrendado_hasta = ahora + arriendo` |
| `reintento` | `publicando` | trabajador | `siguiente_intento_en ≤ ahora` |
| `publicando` | `publicada` | trabajador | la red devolvió `Publicada`; guarda `id_externo`, `enlace`, `publicada_en` |
| `publicando` | `fallida` | trabajador | `Rechazada` (error legible) o `intentos` llegó al tope |
| `publicando` | `sin_confirmar` | trabajador | `Incierta`, o el arriendo venció (el servicio cayó) |
| `publicando` | `reintento` | trabajador | `LimiteDeRed { vuelve_en }` (no cuenta como intento) |
| `sin_confirmar` | `publicada` | verificación | la cuenta ya lo tiene (el comienzo del texto coincide, como n8n) |
| `sin_confirmar` | `reintento` | verificación | no aparece y `intentos < 3` |
| `sin_confirmar` | `fallida` | verificación | no aparece y se llegó al tope |
| `fallida` | `programada` | persona con permiso (reintentar) | hora desde ahora; no pide aprobación otra vez (`estado-espacio.ts:116-126`) |
| `programada`, `reintento` | `cancelada` | persona con permiso, o devolver | — |

Cualquier otra transición es un error de dominio (`TransicionNoPermitida`), con su prueba.

## 4. Dominio (`publicaciones-domain`, sin Tokio, SQLx ni Axum; ARCH-01 y ARCH-05)
- `Estado` (ya existe): se suman `aprobar()` (`PorAprobar → Aprobada`), `devolver()` (`PorAprobar → ConCambios`) y, según P3-A, `reabrir_para_agente()`
  (`ConCambios → Borrador`). El agente conserva solo `tras_el_agente` (R7); no hay camino del agente a `Aprobada`.
- `Nota`: texto recortado, no vacío, con tope (se propone el mismo de los demás textos libres; se fija al implementar).
- `Revision { decision, nota, revisor, enviada_en, decidida_en }`: la hora viene de afuera (reloj), no se pide dentro.
- `Destino` y `EstadoDestino` con métodos de intención: `reclamar(ahora, arriendo)`, `publicada(id_externo, enlace, ahora)`, `rechazada(error)`,
  `quedar_sin_confirmar()`, `reintentar_a(hora)`, `verificada(encontrada: Option<…>, politica)`, `cancelar()`, `reprogramar(hora)`. Sin setters.
- `ReglasAprobacion { revisar_todo, formatos_que_requieren }` y `motivo_de_aprobacion(formato, canales_destino) -> Option<MotivoAprobacion>`:
  la misma lógica de `piezas.ts:114-126` (revisar todo, formato marcado, canal que requiere autorización), sin los textos (los pone el adaptador de entrada).
- `LimitesRed` por `Plataforma`, con los números de n8n (Instagram 2200 y 10 láminas; TikTok 90, 4000 y 35) y los de Facebook **sin fijar**
  hasta leer su documentación oficial: mientras tanto, Facebook usa el tope de `reglas_red` de la marca y no inventa otro. Son datos de la
  red, en un solo lugar.
- `validar_salida(publicacion, destinos, canales, reglas_red, ahora) -> Result<(), Vec<Falta>>`: las faltas de `loQueFalta` (`piezas.ts:177-192`) más
  las del §3 de la spec (R5), cada una con su variante y su texto de negocio.
- `PoliticaDeReintento { max_intentos: 3, espera_para_verificar: 5 min }` (depende de P7-A), como valores con nombre.

## 5. Puertos (SOLID: chicos y por intención; `application` solo conoce puertos)
**Entrada** (`ports/inbound`, uno por intención): `AprobarPublicacion`, `DevolverPublicacion`, `FijarDestinos`, `CancelarDestino`,
`ReintentarDestino`, `FijarReglasAprobacion`, y de lectura `ConsultasSalida`, `ConsultasCalendario`, `ConsultasReglas`, `ConsultasMetricas`.

**Salida de escritura** (`Guardar…`/`Cola…`): `DecidirPublicacion` (una sola operación atómica: cambia el estado con `WHERE estado = 'por_aprobar'`,
inserta la revisión y deja los destinos; devuelve `YaDecidida` si no tocó fila), `GuardarDestinos`, `ColaSalidas` (`soltar_arriendos_vencidos`,
`reclamar`, `marcar_publicada`, `marcar_rechazada`, `marcar_incierta`, `marcar_reintento`, `marcar_verificada`, `cancelar`, `reprogramar`),
`GuardarIntento`, `GuardarMetricas`, `GuardarReglasAprobacion`, `RegistrarAuditoria` (ya existe).

**Salida de lectura** (`Leer…`, vistas por SQL, sin entidades; §8 de `arquitectura.md`): `LeerBandeja`, `LeerRevisiones`, `LeerDestinos`, `LeerCalendario`,
`LeerReglasAprobacion`, `LeerMetricas`.

**Hacia la red** (el contrato que el adaptador real implementará después):
```text
PublicarEnRed::publicar(SolicitudPublicacion) -> ResultadoPublicacion
  SolicitudPublicacion { clave_idempotencia (= id del destino), red, ubicacion, cuenta_externa (id_externo del canal),
                         texto, hashtags, laminas: Vec<LaminaPublica> }      // sin tokens: la credencial es del adaptador real
  ResultadoPublicacion = Publicada { id_externo, enlace } | Rechazada { motivo } | Incierta { motivo } | LimiteDeRed { vuelve_en }
VerificarEnRed::buscar_reciente(cuenta_externa, red, comienzo_del_texto, desde) -> Option<Hallazgo { id_externo, enlace }>
MedirEnRed::medir(cuenta_externa, red, id_externo, dia) -> Metricas { alcance, visualizaciones, interacciones, clics }
```
`LaminaPublica` lleva el `archivo_id`; la URL pública que exigen Instagram y TikTok (n8n: R2 con dominio verificado,
`docs/conectar-meta-tiktok.md:3,56`) es asunto del adaptador real y de `archivos`, no de esta fase.

**Hacia otros módulos, por su API:** `LeerCanales` (implementado en `publicaciones-outbound` sobre `canales_api::ConsultaCanales`),
`empresas_api::ConsultaEmpresas::zona_horaria` y `estado`, `usuarios_api` para la membresía de quien decide, `Reloj` y `NuevoId`
(ya existen en `ports/outbound/entorno.rs`).

## 6. Adaptadores
- **`publicaciones-outbound/src/red_simulada.rs`** implementa los tres puertos de red y es el único adaptador (R13).
  - `id_externo = "sim-<red>-<id del destino>"` y `enlace = "https://simulado.local/<red>/<id_externo>"`: salen de la clave, así repetir la entrega devuelve lo mismo
    también tras reiniciar (R15). Una tabla en memoria acotada (tope fijo, la más vieja sale primero) recuerda qué se «publicó» para que `buscar_reciente` responda.
  - **Fallos provocados** por canal, desde configuración: `rechazar`, `incierta` (con `salio: true|false` para probar las dos salidas de la verificación),
    `limite` (con su espera) y `lenta` (se pasa del tiempo máximo). Cada uno con `veces: N` («falla N veces y luego sale»), para probar reintentos. Solo existe en el modo `simulado`.
  - Aplica los **límites de cada red** como los aplicaría la red (texto, láminas, y los 5 borradores de TikTok cada 24 h si P11-A), devolviendo `Rechazada` o `LimiteDeRed`.
  - `medir` devuelve cifras deterministas derivadas de `(id_externo, dia)`, no negativas.
  - Tiempo máximo por llamada y ningún `unwrap`; el motivo del rechazo es un texto fijo del simulador, nunca algo que venga de fuera.
- **Prueba de arquitectura** (R13): ningún archivo de `modules/**/src` ni `apps/**/src` contiene `graph.facebook.com`, `open.tiktokapis.com` ni `reqwest` en el código de publicar; con un caso negativo (un archivo de prueba con la dirección debe fallar).
- **Cuando el dueño apruebe cuentas reales:** una spec nueva trae `RedMeta` y `RedTiktok` (con `plataforma::cliente_http`, ya aprobado), leyendo sus API oficiales
  con enlace, detrás de los mismos puertos; no cambia ni el dominio ni los casos de uso.

## 7. Permisos (depende de P4-A)
Se suman **al final** de `kernel::Permiso` (así no se mueve ninguno existente; `shared/kernel/src/permiso.rs:42-58`):
`PublicacionesAprobar` («publicaciones:aprobar»), `PublicacionesProgramar` («publicaciones:programar»), `PublicacionesReglas` («publicaciones:reglas») y,
si P13-A, `CanalesVer` («canales:ver») y `CanalesManejar` («canales:manejar»).
- **Roles base iniciales** (`permisos_iniciales`, `modules/usuarios/domain/src/permisos.rs:50-76`): `aprobar` y `reglas`: Coordinación de marketing y Administrador;
  `programar`: Marketing, Coordinación, Gerencia y Administrador; `canales:ver` lo ven todos los roles base con publicaciones; `canales:manejar`: Administrador.
  Atención al cliente, ninguno de publicaciones. El Administrador ya tiene todos (`Permiso::TODOS`).
- **Migración de `usuarios` (la siguiente libre; hoy faltaría la 0010)** que los suma a `usuarios.permisos` y a los `rol_permisos` de las empresas ya creadas, sin tocar lo que el Administrador ya ajustó (calca `0007` y `0009`).
- **AVISO a la sesión «crm backend» antes de tocar** `shared/kernel/src/permiso.rs`, `modules/usuarios/**` y el catálogo (es suyo); hay una prueba de integración que compara el
  enum con la tabla y se actualiza junto.

## 8. Rutas (bajo `/v1/empresas/{empresa_id}/…`, con sesión; errores por `ErrorHttp`; el cuerpo, con `JsonValido`)
| Método y ruta | Qué hace | Permiso | Respuestas |
|---|---|---|---|
| `PUT …/publicaciones/{id}/destinos` | fija los destinos `[{canal_id, ubicacion}]` y la hora (sin hora = ahora); reemplaza los que no han salido (P2-A, P6-A) | programar | 200 con los destinos; 404; 409 si no está `por_aprobar` ni `con_cambios`; 422 |
| `POST …/publicaciones/{id}/aprobar` | aprueba; `{programada_para?, quitar_destinos?, nota?}` | aprobar | 200 `{estado, revision, destinos}`; 404; 409 (`ya_decidida`); 422 (con la lista de faltas) |
| `POST …/publicaciones/{id}/devolver` | devuelve con `{nota}` obligatoria | aprobar | 200; 404; 409; 422 (nota vacía) |
| `POST …/publicaciones/{id}/destinos/{destino_id}/reintentar` | `fallida → programada` | programar | 200; 404; 409 |
| `POST …/publicaciones/{id}/destinos/{destino_id}/cancelar` | cancela un destino que no ha salido | programar | 200; 404; 409 |
| `PUT …/publicaciones/aprobacion/formatos/{formato}` | `{requiere: bool}`, idempotente | reglas | 200; 422 (formato desconocido) |
| `PUT …/publicaciones/aprobacion/revisar-todo` | `{activo: bool}` (P16-A) | reglas | 200 |
| `GET …/publicaciones?estado=&salida=` | lista (ya existe): suma `estado = con_cambios \| aprobada` y `salida = fallida \| sin_confirmar` | ver | 200 paginado con cursor |
| `GET …/publicaciones/{id}` | detalle (ya existe): suma `revisiones`, `destinos` y `motivo_de_aprobacion` | ver | 200; 404 |
| `GET …/publicaciones/calendario?desde=&hasta=&marca=` | destinos por día y hora de la empresa, con `choques` | ver | 200; 422 si el rango pasa de un tope |
| `GET …/publicaciones/destinos/{destino_id}/metricas?desde=&hasta=` | cifras diarias | ver | 200 |
| `GET …/publicaciones/aprobacion/reglas` | `revisar_todo`, formatos y canales con autorización | ver | 200 |
| `GET/POST …/canales`, `PUT …/canales/{id}/estado`, `PUT …/canales/{id}/requiere-autorizacion` (módulo `canales`, P13-A) | ver, crear simulados, desconectar, marcar «aprueba Coordinación» | `canales:ver`, `canales:manejar`, `publicaciones:reglas` | 200/201; 404; 409 (canal ya existe); 422 |

Reglas comunes: ids por `RutaValida`; `x-request-id` como clave de idempotencia de cada comando (repetirlo devuelve el mismo resultado, como el pedido de 012);
los segmentos fijos (`calendario`, `aprobacion`, `destinos`) no chocan con `{id}` porque un id es un UUID; paginación con `Pagina` y `Limite`; el cuerpo y las listas con tope;
nada de detalles internos en los errores. `docs/api/openapi.json` se actualiza a mano (el contrato `apps/api/tests/contrato.rs` falla si falta una ruta) y el escaneo de ZAP del E2E no
debe sacar ningún 500.

## 9. Casos de uso (`publicaciones-application`)
- **`aprobar` y `devolver`** (`use_cases/aprobacion.rs`): comprueba `Permiso::PublicacionesAprobar` con `Actor::puede` y `Acceso::registrar` (P5 si cambia), carga la publicación por el puerto de
  lectura de la empresa (otra empresa = 404), pide al dominio la transición y la revisión, valida la salida (`validar_salida`) y llama a **`DecidirPublicacion`** (una transacción corta).
  Si devuelve `YaDecidida`, responde 409. Escribe la auditoría con `Autor` de la persona. No hace llamadas externas (ARCH-06).
- **`fijar_destinos`, `cancelar_destino`, `reintentar_destino`** (`salida.rs`): permiso de programar; cargan canales por `LeerCanales`, el reloj y la zona de la empresa; llaman al dominio.
- **`fijar_reglas`** (`reglas_aprobacion.rs`): permiso de reglas; escribe y audita; idempotente.
- **`publicar_siguiente`** (`publicar.rs`, lo llama el trabajador): (1) `soltar_arriendos_vencidos`; (2) `reclamar` un destino (transacción corta); (3) con la empresa fijada, relee la
  publicación, el canal y la empresa y comprueba que siguen vigentes (publicación `aprobada`, canal `conectado`, empresa `activa`; si no, lo suelta o lo cancela con su motivo); (4) arma la
  `SolicitudPublicacion`; (5) **sin transacción abierta** llama a `PublicarEnRed` con tiempo máximo; (6) en una transacción corta guarda el intento y el estado nuevo según el resultado. Un resultado que no
  se pueda guardar deja el arriendo vencer: el destino pasa a `sin_confirmar`, nunca se reenvía a ciegas. Escribe la auditoría con `Autor::sistema()`.
- **`verificar_pendientes`** (`verificar.rs`): toma `sin_confirmar` de más de 5 minutos, llama a `VerificarEnRed` y decide `publicada` o `reintento` o `fallida` (n8n WF-10U).
- **`medir_pendientes`** (`medir.rs`): destinos `publicada` de los últimos 7 días sin fila de hoy → `MedirEnRed` → `GuardarMetricas` (P12-A).
- **Consultas** (`consultas_salida.rs`, solo puertos `Leer…`): bandeja, detalle, calendario con `choques` (misma cuenta y misma hora, como `agendaPorHoras`, `piezas.ts:55-61`), reglas y métricas.
  Lo ajeno es 404; lo no permitido, 403 con su traza.

## 10. Trabajo en segundo plano (ARCH-07)
`apps/api/src/trabajador_salidas.rs`: el mismo patrón de `trabajador_publicaciones.rs` (una tarea de Tokio supervisada; `intervalo`, `por_vuelta`, espera creciente tras error de la cola,
relanzado si entra en pánico, apagado que corta el pedido en curso porque su arriendo vence y la cola lo retoma). En cada vuelta, en este orden y cada paso acotado:
`soltar_arriendos_vencidos` → `verificar_pendientes` → hasta `por_vuelta` veces `publicar_siguiente` → `medir_pendientes`.
Configuración nueva en `platform::config::Config` (variables, con valor por defecto y validación al arrancar): `PUBLICAR_MODO` (`simulado` | `pausado`; cualquier otro, incluido `en_vivo`, falla),
`PUBLICAR_INTERVALO_SEGUNDOS`, `PUBLICAR_POR_VUELTA`, `PUBLICAR_ARRIENDO_SEGUNDOS`, `PUBLICAR_MAX_INTENTOS`, `PUBLICAR_ESPERA_VERIFICAR_SEGUNDOS` y `PUBLICAR_FALLAS_SIMULADAS` (JSON por canal).
El mismo ciclo puede dispararse a mano en las pruebas (`publicar_siguiente` es una función pública) para no depender de esperas.
La salida de lo programado cuando el modo es `pausado`: no toca nada y la cola se conserva.

## 11. Seguridad
RLS `por_empresa` y `FORCE`; el reclamo con la política `app.trabajador = 'publicaciones'` solo sobre `publicacion_destinos` (el trabajador no lee otras tablas de otra empresa); `crm_app` sin `DELETE`
y `UPDATE` solo de las columnas del §3; consultas parametrizadas; ningún secreto en base, solicitud, intento ni trazas (`integraciones.secreto_ref` ni se lee); los textos de la publicación, de la nota y de
los errores son datos no confiables (se acotan y no se interpretan); el 404 por lo ajeno no revela si existe; el modo `en_vivo` no existe en el código.

## 12. Requisito → dónde se implementa → cómo se prueba
| Req. | Dónde | Prueba |
|---|---|---|
| R1 solo `por_aprobar`, 409 y carrera | `DecidirPublicacion` (`UPDATE … WHERE estado = 'por_aprobar'`) | caso de uso (409) + integración: dos aprobaciones a la vez, gana una |
| R2 aprobar | `aprobar`, `Estado::aprobar` | dominio, caso de uso con dobles, integración (revisión + destinos en la misma transacción; si falla un destino, nada queda) |
| R3 devolver con nota | `Nota`, CHECK de la migración | dominio (vacía, solo espacios, tope), integración (el CHECK rechaza), HTTP 422 |
| R4 revisión inmutable y una por envío | GRANT, índice único | integración: `UPDATE`, `DELETE` y la segunda decisión fallan |
| R5 completo para salir | `validar_salida` | dominio: una prueba por cada falta; HTTP 422 con la lista |
| R6 reglas por empresa | `ReglasAprobacion`, `aprobacion_formatos` | dominio (los casos de `motivoDeAprobacion`), integración, HTTP (idempotente) |
| R7 el agente no aprueba | dominio | prueba que debe fallar: no hay método del agente hacia `Aprobada` ni `ConCambios` |
| R8 permisos | `Actor::puede`, `Acceso::registrar` | caso de uso (403 con traza, 404 ajeno), HTTP con un rol sin el permiso, prueba de que quitarle el permiso a Coordinación la deja sin aprobar |
| R9 auditoría | `RegistrarAuditoria` | integración: una fila por comando, sin textos completos |
| R10 destinos | `Destino`, `fijar_destinos` | dominio, caso de uso, integración (única por canal+ubicación; una `cancelada` se reactiva) |
| R11 solo lo aprobado y a su hora | `reclamar`, `publicar_siguiente` | integración (no sale lo de otra hora, lo no aprobado, lo de empresa suspendida, canal desconectado, modo `pausado`) |
| R12 reclamo atómico | `FOR UPDATE SKIP LOCKED` + arriendo | integración: dos tareas a la vez, un solo reclamo; arriendo vencido → `sin_confirmar` |
| R13 puerto y simulador | `PublicarEnRed`, `red_simulada.rs` | arquitectura (direcciones de Meta y TikTok, con caso negativo), contrato del simulador, prueba de que `en_vivo` falla |
| R14 máquina de estados | `EstadoDestino` | dominio: cada transición válida y cada inválida |
| R15 idempotencia | clave = id del destino | caso de uso (entregar dos veces = un `id_externo`), HTTP (mismo `x-request-id`) |
| R16 errores y verificación | `publicar_siguiente`, `verificar_pendientes` | casos de uso con el simulador: rechazo → `fallida`; incierta que salió → `publicada`; incierta que no → `reintento` → `publicada`; tope → `fallida` |
| R17 límites por red | `LimitesRed` | dominio (en el límite y uno más) |
| R18 hora | zona de la empresa | dominio y HTTP: pasado = 422; una hora de Lima se guarda en UTC y vuelve en Lima |
| R19 métricas | `medir_pendientes`, `destino_metricas` | integración (medir dos veces = una fila; cifras ≥ 0, CHECK) |
| R20 lecturas CQRS | puertos `Leer…` | `architecture-tests/tests/consultas.rs` y el tope de viajes de `sentencias.rs` |
| R21 seguridad | RLS, GRANT | integración con dos empresas; sin `app.trabajador` el reclamo no ve nada; prueba que busca tokens en trazas y base |
| R22 trabajo acotado | `trabajador_salidas.rs` | prueba del trabajador (apagado, pánico, error de cola), como la del de publicaciones |

### Pruebas, en los cinco tipos
1. **Unitarias:** dominio sin base ni red (estados, `Nota`, `Destino`, `ReglasAprobacion`, `LimitesRed`, `validar_salida`) y casos de uso con dobles de los puertos (incluido el simulador).
2. **Integración** (PostgreSQL 18 de prueba, una base por implementador): migraciones de `publicaciones`, `canales` y `usuarios`; RLS; CHECK, UNIQUE y GRANT; el reclamo concurrente; la atomicidad de aprobar.
3. **Aceptación:** `modules/publicaciones/inbound/tests/aceptacion_023.rs`, una prueba por cada `023-R` con su id en el nombre, por HTTP real contra la base.
4. **E2E** (`scripts/e2e.sh`, sección «Aprobar y publicar»): el servicio real con PostgreSQL y Keycloak locales y `PUBLICAR_MODO=simulado`: el recorrido completo del criterio 2 de la spec, más
   un canal con falla provocada (`fallida`), otro incierto (`sin_confirmar → publicada`) y repetir la entrega sin duplicar. **Sin red real**: no hay a dónde salir.
5. **Seguridad:** 401 sin sesión, 403 con un rol sin el permiso (con la negación registrada), 404 de otra empresa, RLS entre dos empresas, entradas hostiles en la nota, el texto y los parámetros,
   cuerpos grandes, `GRANT` sin `DELETE` ni `UPDATE` de revisiones, y que ninguna traza ni fila lleve un token. Cada regla, además, con su prueba demostrada fallando.

## 13. Coordinación con la sesión «crm backend» (`AGENTS.md`, «Varios agentes en paralelo»)
Avisar **antes** de tocar, con qué y por qué: `shared/kernel/src/permiso.rs` e ids nuevos (permisos y `CanalId`, `DestinoId`); `modules/usuarios/**` (migración y `permisos_iniciales`);
`platform/src/config.rs`; `apps/api/` (composición, trabajador y configuración); `Cargo.toml` y `Cargo.lock` (el módulo `canales`); `architecture-tests/`;
`docs/api/openapi.json`; `scripts/e2e.sh`; `funcionalidades.json`, `PROGRESO.md` y `AGENTS.md` (fila nueva en «Piezas que ya existen»: el puerto `PublicarEnRed`); y las API públicas
(`canales_api`, y `publicaciones_api` si se agrega algo). Antes de cada commit, `specs/012-agente-publicaciones/compartido.sh` (lista lo compartido que está en el índice).
Al abrir el PR se avisa: número, rama base y archivos compartidos. Nada de esto empieza hasta que el dueño apruebe el plan; el aviso va con el primer commit de código.

## 14. Piezas que ya existen y se reutilizan (no se reescriben)
`bd::conectar/migrar/transaccion_de`, `error_almacen`, `viola_unica` y `viola_foranea` (`platform/src/bd.rs`); `ErrorHttp`, `JsonValido`, `RutaValida`, `ConsultaValida` y `ActorActual`
(`platform/src/http.rs`); `kernel::Actor`, `Acceso::registrar`, `Permiso`, `Version`, `Limite`, `Pagina` e `id!`; `ResolverActor`, `Reloj`, `NuevoId` y `RegistrarAuditoria` de
`publicaciones-application`; el patrón de cola de `publicaciones-outbound/src/cola.rs` y del trabajador (`apps/api/src/trabajador_publicaciones.rs`); `reglas_red`;
`empresas_api::ConsultaEmpresas`; `usuarios_api::ConsultaPersonas`; `archivos_api`; `ClienteHttp` (no se usa: no hay llamadas reales).
