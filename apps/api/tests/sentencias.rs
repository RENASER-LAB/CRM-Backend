//! Cuenta cuántos viajes a PostgreSQL hace cada ruta de `/v1` (spec 006) y falla si alguna manda más que su tope. Si
//! alguien agrega una consulta de más, esta prueba lo dice con la lista de sentencias de esa ruta.
//!
//! Cómo se cuenta: SQLx deja un evento de `tracing` con el destino `sqlx::query` por cada sentencia que ejecuta
//! (nivel DEBUG; ver `QueryLogger` en sqlx-core 0.9.1). Aquí un suscriptor los guarda. SQLx no registra el `BEGIN`, así
//! que se suma uno por cada transacción, y cada transacción de [`plataforma::bd`] empieza con un `set_config`.
//! Un viaje es entonces: cada sentencia registrada (incluido `COMMIT`) más un `BEGIN` por transacción.
//!
//! Va en su propio binario y con un solo hilo: el suscriptor se fija con `set_default`, que es por hilo, y `tracing`
//! guarda por proceso el interés de cada punto de registro (como en `platform/tests/trazas.rs`).
//!
//! Necesita la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se salta, salvo con
//! `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_pub;
#[path = "sentencias/salidas.rs"]
mod salidas;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app_con, correo, pedir_como, slug};
use kernel::{EmpresaId, MarcaId};
use serde_json::{Value, json};
#[path = "sentencias/registro.rs"]
mod registro;
use registro::{Registro, viajes};
use tracing_subscriber::layer::SubscriberExt;

// 035 conserva el presupuesto previo y mide por separado lo que necesita una subida.
// Cada lectura nueva es BEGIN, ámbito de empresa, SELECT y COMMIT. Una agenda cubre toda la lista.
// La revisión y la aprobación comprueban dos veces la agenda y la ficha la consulta al responder. El candado y el INSERT
// de hallazgos usan la propia transacción. Descartar y aprobar también comprueban la versión bajo candado.
const AGENDA: usize = 4;
const ORIGINAL: usize = 4;
const RONDA: usize = 4;

/// El tope de viajes de cada ruta, medido con una persona ya enlazada (salvo donde el nombre diga otra cosa). Bajarlo
/// es bienvenido; subirlo exige explicar en el commit qué consulta nueva hace falta.
///
/// Pieza C (auditoría, 013-R9): cada comando que cambia algo suma el `INSERT` de su fila de auditoría, en la MISMA
/// transacción. Antes → ahora: usuarios, +1 (ya tenían transacción): agregar 8 → 9, cambiar rol 7 → 8, suspender 7 → 8 y
/// activar 7 → 8; suspender lo ya suspendido sigue en 7 porque no cambia nada y no anota nada. Empresas escribía sin
/// transacción y la tabla de auditoría tiene seguridad por fila, así que además del `INSERT` suma `BEGIN`, `set_config` y
/// `COMMIT` (3 más): crear 7 → 11, editar 3 → 7, suspender 3 → 7, activar 3 → 7 y suspender lo ya suspendido 3 → 6 (sin
/// `INSERT`). La ruta nueva de leer la auditoría (`GET …/auditoria`) medía 11 con dos módulos (con los trece, 55: issue #132): dos de identidad, una para el estado de la
/// empresa y, por cada uno de los dos módulos, `BEGIN`, `set_config`, `SELECT` y `COMMIT` (la tabla tiene seguridad por
/// fila). Al juntar con la pieza A (permisos): cambiar los permisos de un rol (`PUT …/roles/{rol}/permisos`) también se
/// anota (D3), así que suma el `INSERT` de su fila: 7 → 8, sin `BEGIN` ni `COMMIT` de más porque ya corría en una
/// transacción. La fila sale de lo que el mismo `WITH` borró e insertó (`RETURNING`), sin lecturas nuevas. El resto de las
/// rutas de A (el catálogo y la lectura de los permisos de un rol) conserva su tope.
///
/// Contactos (spec 015): una lectura de contacto es UNA sentencia (el contacto, sus identidades y su consentimiento vigente
/// salen juntos), así que las lecturas miden igual que las de usuarios (7: dos de identidad, una para el estado de la
/// empresa y `BEGIN`, `set_config`, `SELECT` y `COMMIT`). Crear (9) suma la lectura del contacto ya creado y el `INSERT`
/// de su auditoría; editar (8) y registrar un consentimiento (8), el `INSERT` de la auditoría. La auditoría de la empresa
/// suma el tercer módulo (`BEGIN`, `set_config`, `SELECT` y `COMMIT`): 11 → 15.
/// Agregar una identidad (10) suma a editar el `INSERT` de la identidad; quitar la principal de su tipo (11) suma el `DELETE`
/// y el `UPDATE` que promueve a la siguiente.
///
/// Chats (spec 017), medido: la auditoría suma el cuarto módulo (15 → 19; con seguimiento, el quinto, 23). Una lectura del equipo es una transacción (4:
/// `BEGIN`, `set_config`, el `SELECT` y `COMMIT`) más los dos viajes de identidad y el estado de la empresa: líneas, bandeja
/// (UNA sentencia), respuestas rápidas y plantillas miden 7; el detalle de un chat corre cuatro sentencias (cabecera, mensajes,
/// pases y notas): 10. Una transición (`tomar`, `resolver`) carga el chat (4 viajes) y lo
/// guarda con su fila de auditoría (`BEGIN`, `set_config`, `UPDATE`, `INSERT` y `COMMIT`): 12; `pasar` suma la lectura de las
/// membresías del destino (1): 13. Responder y anotar: 12 (cargar y guardar mensaje, salida y último mensaje en UNA
/// sentencia). `GET …/asesores` mide 7 (la consulta a usuarios es una transacción); `…/leido` 8
/// (un `UPDATE` y su auditoría, sin cargar el chat); `…/reenviar` 17: cargar el mensaje (4), cargar su chat (4) y guardar el
/// reenvío (bloqueo de la salida, la sentencia y la auditoría: 6), más los 3 de identidad y empresa; un mensaje con plantilla suma
/// los 4 de leer la plantilla. La administración (`chats:administrar`) es una transacción
/// con su auditoría: crear una plantilla o una respuesta rápida mide 8 y editarlas 8; crear un número 10 (la sentencia que
/// crea el canal, la línea y sus usos, más el responsable por la API de usuarios) y editarlo 12 (el `UPDATE` con versión, el
/// nombre y los usos).
///
/// Seguimiento (spec 018, 018-R17), medido con un Administrador ya enlazado (2 viajes de identidad y 1 para el estado de la
/// empresa en todas). Lecturas: cada una pregunta además la zona horaria de la empresa a `empresas-api` (un viaje). La bandeja
/// (13) hace dos sentencias en su transacción (las cuentas y las filas) y lee los contactos por `contactos_api` en una sola
/// lectura por lotes; el kanban (12) y la ficha (13, con la línea de tiempo en una segunda sentencia) igual. Tareas de hoy y
/// resumen (8) son una sola sentencia y, con la lista de hoy vacía, no leen contactos. El rendimiento (12) suma la lectura del
/// equipo con `seguimiento:manejar` a `usuarios-api` (otra transacción: 4). Comandos: mover de etapa y marcar una tarea (8) son
/// una sentencia con su `INSERT` de auditoría; cambiar asesor (9) suma la pregunta a usuarios por su API de si el asesor tiene
/// la membresía activa; registrar una interacción (9) suma el `INSERT` de `atender`, porque la primera marca la atención; crear
/// (15) incluye buscar o crear el contacto por `contactos_api` (su propia transacción y su auditoría). Con los dos, la auditoría de la
/// empresa suma el quinto módulo: 19 → 23.
///
/// Filtro por marca (spec 028), medido: cada lectura y cada comando de chats y de seguimiento suma la lectura de las marcas que ve
/// la persona (`usuarios` por su API: una transacción de 4 viajes, `BEGIN`, `set_config`, el `SELECT` y `COMMIT`, como en
/// publicaciones): +4 en todas. En chats, los comandos que cargan el chat solo la hacen si el número tiene marca (el de esta
/// prueba la tiene: el tope es el peor caso); `…/leido`, que no carga el chat, la hace siempre, porque el filtro va dentro de su
/// `UPDATE`. Lo que no lee chats ni seguimiento (`asesores`, `respuestas-rapidas` y la administración) no cambia.
///
/// Marcas que ve la persona, sin viaje extra (issue #49, punto 3), medido con un Administrador: `usuarios.membresias_de` trae las
/// marcas asignadas junto con las membresías, en el viaje de identidad que ya se hacía (migración 0022), y
/// `MarcasVisibles::de_actor` decide con el actor. Quien ve todas (Administrador, Gerencia y quien no tiene marcas asignadas) ya no
/// pregunta nada: -4 en cada ruta de publicaciones, ventas, eventos, anuncios, campañas, chats y seguimiento que las leía, y -8 en
/// las que las preguntaban dos veces (crear, editar y las fechas de eventos, y casi todas las de campañas). `pasar` y cambiar el
/// asesor bajan 7 (21 → 14 y 17 → 10): la del actor no cuesta nada y la de la persona de destino pasa de 4 viajes a 1, porque
/// `usuarios.marcas_de_personas` es una sola sentencia. Los topes de campañas siguen expresados con sus constantes, con la base
/// rebajada lo mismo. Quien SÍ tiene marcas asignadas (fila «persona con marcas asignadas») sigue preguntando, porque falta quitar
/// las marcas archivadas y eso lo sabe `empresas` (ARCH-04: `usuarios` no lee sus tablas): 1 viaje para sus marcas y 4 para las
/// activas de la empresa, en vez de 4 y 4 (15 → 12). La lista de asesores de un chat pregunta las marcas de todos en UNA lectura
/// (`usuarios.marcas_de_personas` y una sola consulta de marcas activas): 63 → 16 con los siete asesores de la prueba, y ya no
/// crece con su cantidad.
/// La única ruta `GET` que puede escribir, además de identidad: anota «Se abrió» (issue #99).
const VISITA_QUE_ANOTA: &str = "GET /l/{codigo}/ (primera visita con la marca de prueba)";

const TOPES: &[(&str, usize)] = &[
    ("POST /v1/empresas", 11),
    ("GET /v1/empresas", 3),
    ("GET /v1/empresas/{id} (primer pedido: enlaza la cuenta)", 6),
    ("GET /v1/empresas/{id}", 3),
    // Ventas y eventos suman su auditoría (spec 020): una transacción de 4 viajes cada una, 23 → 31.
    // Anuncios y campañas añaden dos lecturas con seguridad por empresa, cuatro viajes por módulo (024).
    ("GET /v1/empresas/{id}/auditoria", 55),
    ("PATCH /v1/empresas/{id}", 7),
    ("POST /v1/empresas/{id}/suspender", 7),
    ("POST /v1/empresas/{id}/suspender (ya suspendida)", 6),
    ("POST /v1/empresas/{id}/activar", 7),
    ("GET /v1/empresas/{id}/roles", 7),
    // 9 de agregar (8 y el `INSERT` de su fila de auditoría) + 5 del aviso por correo (spec 010): leer el nombre de la
    // empresa (1) y encolar en la transacción de su empresa (BEGIN, set_config, INSERT y COMMIT). El trabajador manda el
    // correo después y no cuenta aquí.
    ("POST /v1/empresas/{id}/usuarios", 14),
    ("GET /v1/empresas/{id}/usuarios", 7),
    ("GET /v1/empresas/{id}/usuarios/{usuario}", 7),
    // Cambiar el rol y suspender toman antes el candado de los Administradores de la empresa (013-R15): una sentencia más,
    // 8 → 9 (y 7 → 8 lo ya suspendido). Medido sobre Ana, que no es Administrador: el conteo de los que quedan y la anulación de
    // sus invitaciones (013-R16) solo corren cuando un Administrador activo deja de serlo. Reactivar no toma el candado.
    ("PATCH /v1/empresas/{id}/usuarios/{usuario}", 9),
    ("POST /v1/empresas/{id}/usuarios/{usuario}/suspender", 9),
    (
        "POST /v1/empresas/{id}/usuarios/{usuario}/suspender (ya suspendida)",
        8,
    ),
    ("POST /v1/empresas/{id}/usuarios/{usuario}/activar", 8),
    // Marcas de una persona (spec 019): leerlas mide 7, como las otras lecturas de usuarios. Asignarlas mide 13: reconocer a la
    // persona (3), el estado de la empresa (1), las marcas activas de empresas (4, su propia transacción) y la transacción de
    // escribir (5: bloquear la membresía, reemplazar el conjunto, anotar la auditoría y cerrar, con su BEGIN).
    ("PUT /v1/empresas/{id}/usuarios/{usuario}/marcas", 13),
    ("GET /v1/empresas/{id}/usuarios/{usuario}/marcas", 7),
    // Marcas (spec 012, T1): 3 de reconocer a la persona, 1 de leer la empresa y la marca en su transacción de empresa
    // (BEGIN, set_config, sentencia, COMMIT). Archivar y activar cargan la marca antes (otra transacción) para aplicar el
    // método del dominio y luego guardan el estado.
    ("POST /v1/empresas/{id}/marcas", 8),
    ("GET /v1/empresas/{id}/marcas", 7),
    ("GET /v1/empresas/{id}/marcas/{marca}", 7),
    ("PATCH /v1/empresas/{id}/marcas/{marca}", 8),
    ("POST /v1/empresas/{id}/marcas/{marca}/archivar", 12),
    (
        "POST /v1/empresas/{id}/marcas/{marca}/archivar (ya archivada)",
        11,
    ),
    ("POST /v1/empresas/{id}/marcas/{marca}/activar", 12),
    // Publicaciones (spec 012, T9), medido con una persona ya enlazada: 15 al pedir (empresa, marca, encolar y auditoría, cada
    // uno en su transacción de empresa), 7 al listar (empresa y página) y 10 al ver (empresa y la publicación con sus láminas,
    // hashtags y avisos en una sola transacción).
    //
    // Spec 019: pedir, listar y ver suman las marcas que ve la persona (`marcas_visibles` de usuarios, una transacción de
    // empresa de 4 viajes: BEGIN, set_config, SELECT y COMMIT): pedir 15 → 19, listar 7 → 11 y ver 10 → 14 y cómo va un pedido 7 → 11.
    ("POST /v1/empresas/{id}/publicaciones/pedidos", 15),
    ("GET /v1/empresas/{id}/publicaciones", 7),
    ("GET /v1/empresas/{id}/publicaciones/{publicacion}", 10),
    // Studios (spec 041), medido con una persona ya enlazada. Desde #119 la membresía trae sus marcas y quien ve todas no gasta el viaje
    // a usuarios: las lecturas bajan a 7 (reconocer a la persona, leer la empresa y la página). Pedir (17) suma leer la marca, los
    // materiales y su transacción de escritura con la auditoría; cancelar (12), aprobar y devolver (13, con su revisión) cargan la
    // producción y la guardan; el perfil (12) guarda con versión; leerlo (11) suma comprobar que la marca existe (4). Registrar un
    // material mide hasta rechazar la ruta (422): ahí se detiene antes de medir el video y antes de guardar nada.
    ("POST /v1/empresas/{id}/studios/producciones", 17),
    ("GET /v1/empresas/{id}/studios/producciones", 7),
    ("GET /v1/empresas/{id}/studios/producciones/{produccion}", 7),
    ("POST /v1/empresas/{id}/studios/materiales", 7),
    ("GET /v1/empresas/{id}/studios/materiales", 7),
    ("PUT /v1/empresas/{id}/studios/marcas/{marca}/perfil", 12),
    ("GET /v1/empresas/{id}/studios/marcas/{marca}/perfil", 11),
    ("GET /v1/empresas/{id}/studios/producciones/{produccion}/video", 7),
    (
        "POST /v1/empresas/{id}/studios/producciones/{produccion}/cancelar",
        12,
    ),
    (
        "POST /v1/empresas/{id}/studios/producciones/{produccion}/aprobar",
        13,
    ),
    (
        "POST /v1/empresas/{id}/studios/producciones/{produccion}/devolver",
        13,
    ),
    // Cómo va un pedido, medido: 7 como listar (reconocer a la persona, leer la empresa y leer el trabajo de la cola de IA, cada
    // lectura en su transacción de empresa) y, desde la spec 019, 4 más por las marcas que ve la persona: 11.
    ("GET /v1/empresas/{id}/publicaciones/pedidos/{trabajo}", 7),
    // Spec 023, una pieza de la marca visible con un destino.
    ("GET /v1/empresas/{id}/publicaciones/{publicacion}/salida", 19),
    ("GET /v1/empresas/{id}/publicaciones/calendario", 8),
    ("GET /v1/empresas/{id}/publicaciones/cuentas", 7),
    (
        "GET /v1/empresas/{id}/publicaciones/{publicacion}/laminas/{orden}/imagen",
        11,
    ),
    ("GET /v1/empresas/{id}/publicaciones/no-salieron", 8),
    ("GET /v1/empresas/{id}/publicaciones/aprobacion/reglas", 8),
    (
        "GET /v1/empresas/{id}/publicaciones/destinos/{destino}/metricas",
        8,
    ),
    // Los dos se miden con `vistos`, que suma leer lo programado antes de cambiarlo (25 → 26 y 29 → 30).
    ("PUT /v1/empresas/{id}/publicaciones/{publicacion}/destinos", 26),
    ("POST /v1/empresas/{id}/publicaciones/{publicacion}/aprobar", 30),
    (
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/destinos/{destino}/reintentar",
        25,
    ),
    (
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/destinos/{destino}/cancelar",
        17,
    ),
    (
        "POST /v1/empresas/{id}/publicaciones/{publicacion}/salida-directa",
        33,
    ),
    ("POST /v1/empresas/{id}/publicaciones/{publicacion}/devolver", 20),
    (
        "PUT /v1/empresas/{id}/publicaciones/aprobacion/formatos/{formato}",
        19,
    ),
    ("PUT /v1/empresas/{id}/publicaciones/aprobacion/revisar-todo", 19),
    ("GET /v1/permisos", 2),
    ("GET /v1/empresas/{id}/roles/{rol}/permisos", 7),
    ("PUT /v1/empresas/{id}/roles/{rol}/permisos", 8),
    // Invitaciones (spec 013, pieza B), medido con una invitación por Google (sin Keycloak): CUPO_INVITAR, CUPO_LISTAR y
    // CUPO_CAMBIAR se explican en `recorrer`.
    ("POST /v1/empresas/{id}/invitaciones", CUPO_INVITAR),
    ("GET /v1/empresas/{id}/invitaciones", CUPO_LISTAR),
    (
        "POST /v1/empresas/{id}/invitaciones/{invitacion}/reenviar",
        CUPO_REENVIAR,
    ),
    (
        "POST /v1/empresas/{id}/invitaciones/{invitacion}/anular",
        CUPO_CAMBIAR,
    ),
    ("POST /v1/invitaciones/aceptar", CUPO_ACEPTAR),
    // Chats: lectura del equipo.
    ("GET /v1/empresas/{id}/lineas", 7),
    ("GET /v1/empresas/{id}/conversaciones", 7),
    ("GET /v1/empresas/{id}/conversaciones/{chat}", 10),
    ("GET /v1/empresas/{id}/respuestas-rapidas", 7),
    ("GET /v1/empresas/{id}/plantillas", 7),
    ("GET /v1/empresas/{id}/asesores", 7),
    // Issue #49, punto 3: una persona con marcas asignadas (Atención al cliente) y la lista de asesores de un chat, con sus siete
    // asesores (cinco de ellos con marcas asignadas). Antes medían 15 y 63; el porqué está en la nota de arriba.
    (
        "GET /v1/empresas/{id}/conversaciones (persona con marcas asignadas)",
        12,
    ),
    ("GET /v1/empresas/{id}/asesores?chat=", 16),
    // Chats: administración (`chats:administrar`).
    ("POST /v1/empresas/{id}/lineas", 10),
    ("PATCH /v1/empresas/{id}/lineas/{linea}", 12),
    // Canales de redes (spec 026): una lectura del Administrador (7) y una transacción con su auditoría cada escritura.
    ("GET /v1/empresas/{id}/canales", 7),
    ("POST /v1/empresas/{id}/canales", 8),
    ("PATCH /v1/empresas/{id}/canales/{canal}", 8),
    ("POST /v1/empresas/{id}/plantillas", 8),
    ("PATCH /v1/empresas/{id}/plantillas/{plantilla}", 8),
    ("POST /v1/empresas/{id}/respuestas-rapidas", 8),
    ("PATCH /v1/empresas/{id}/respuestas-rapidas/{respuesta}", 8),
    // Chats: comandos del equipo.
    ("POST /v1/empresas/{id}/conversaciones/{chat}/tomar", 12),
    ("POST /v1/empresas/{id}/conversaciones/{chat}/mensajes", 12),
    ("POST /v1/empresas/{id}/conversaciones/{chat}/notas", 12),
    ("POST /v1/empresas/{id}/conversaciones/{chat}/leido", 8),
    ("POST /v1/empresas/{id}/mensajes/{mensaje}/reenviar", 17),
    // Issue #49 (028-R7): `pasar` y cambiar el asesor leen también qué marcas ve la persona de destino (`usuarios` por su API:
    // una transacción de 4 viajes, como cualquier lectura de marcas): 17 → 21 y 13 → 17. La de quien actúa ya estaba contada; si
    // se asigna a sí mismo se reutiliza y no suma.
    ("POST /v1/empresas/{id}/conversaciones/{chat}/pasar", 14),
    ("POST /v1/empresas/{id}/conversaciones/{chat}/resolver", 12),
    ("POST /v1/empresas/{id}/contactos", 9),
    ("GET /v1/empresas/{id}/contactos", 7),
    ("GET /v1/empresas/{id}/contactos?q=", 7),
    ("GET /v1/empresas/{id}/contactos/{contacto}", 7),
    ("PATCH /v1/empresas/{id}/contactos/{contacto}", 8),
    ("POST /v1/empresas/{id}/contactos/{contacto}/consentimiento", 8),
    ("POST /v1/empresas/{id}/contactos/{contacto}/identidades", 10),
    (
        "DELETE /v1/empresas/{id}/contactos/{contacto}/identidades/{identidad}",
        11,
    ),
    // Issue #51: crear comprueba que la marca sea de la empresa con la API de empresas, en su propia transacción
    // (BEGIN, set_config, sentencia, COMMIT): +4.
    ("POST /v1/empresas/{id}/seguimiento/oportunidades", 19),
    ("GET /v1/empresas/{id}/seguimiento/leads", 13),
    ("GET /v1/empresas/{id}/seguimiento/kanban", 12),
    (
        "GET /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}",
        13,
    ),
    ("GET /v1/empresas/{id}/seguimiento/tareas-hoy", 8),
    ("GET /v1/empresas/{id}/seguimiento/resumen", 8),
    ("GET /v1/empresas/{id}/seguimiento/rendimiento", 12),
    ("POST /v1/empresas/{id}/seguimiento/interacciones", 9),
    (
        "PATCH /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}/etapa",
        8,
    ),
    (
        "PATCH /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}/asesor",
        10,
    ),
    ("POST /v1/empresas/{id}/seguimiento/tareas/{tarea}/hecha", 8),
    // Ventas (spec 020, T6), medidos: cada comando suma el permiso, el pedido bloqueado, sus marcas y su auditoría; la captura
    // suma el guardado del archivo (hash, registro y bytes) antes del pago.
    ("POST /v1/empresas/{id}/productos", 8),
    ("PATCH /v1/empresas/{id}/productos/{producto}", 12),
    ("GET /v1/empresas/{id}/productos", 15),
    ("POST /v1/empresas/{id}/pedidos/{pedido}/enlaces", 18),
    // La página de pago (spec 029): el enlace suma los ítems del pedido y el límite de la inscripción; verla busca primero la empresa
    // del código.
    ("POST /v1/empresas/{id}/pedidos/{pedido}/enlaces (página)", 24),
    ("GET /v1/pagar/{codigo}", 12),
    ("POST /v1/empresas/{id}/pedidos/{pedido}/pagos", 23),
    ("GET /v1/empresas/{id}/pagos/{pago}/captura", 10),
    // La revisión pregunta además la separación al evento (spec 020, T5): los ítems del pedido y el porcentaje, dos
    // transacciones cortas de 4 viajes; el enganche que confirma la inscripción corre dentro de la del pago.
    ("POST /v1/empresas/{id}/pagos/{pago}/revision", 31),
    ("POST /v1/empresas/{id}/pagos/{pago}/reembolsos", 18),
    ("POST /v1/empresas/{id}/reembolsos/{reembolso}/aprobacion", 21),
    // Rechazar una devolución (aclarado 24), medido: como aprobarla, sin el aviso al enganche.
    ("POST /v1/empresas/{id}/reembolsos/{reembolso}/rechazo", 18),
    // Anular suma el enganche de eventos (spec 020, T5): busca y bloquea las inscripciones del pedido en la misma transacción.
    ("POST /v1/empresas/{id}/pedidos/{pedido}/anulacion", 19),
    // Eventos (spec 020, T6), medidos: cada comando suma el permiso, las marcas, el producto (por la API de ventas) y su
    // auditoría; inscribir crea además el pedido en la misma transacción, y cancelar lo anula (aclarado 22). Las vistas de pagos
    // leen por lotes (un lote aquí) con el cobro de ventas y los contactos en un viaje cada uno. Las que reciben una fecha o una
    // inscripción del evento la leen antes para comprobar que es de ese evento.
    ("POST /v1/empresas/{id}/eventos", 27),
    ("GET /v1/empresas/{id}/eventos", 16),
    ("GET /v1/empresas/{id}/eventos/resumen", 12),
    ("GET /v1/empresas/{id}/eventos/{producto}", 15),
    ("PATCH /v1/empresas/{id}/eventos/{producto}", 30),
    ("POST /v1/empresas/{id}/eventos/{producto}/fechas", 27),
    ("PATCH /v1/empresas/{id}/eventos/{producto}/fechas/{fecha}", 37),
    ("POST /v1/empresas/{id}/inscripciones", 24),
    ("GET /v1/empresas/{id}/eventos/{producto}/inscripciones", 23),
    ("GET /v1/empresas/{id}/pagos/excepciones", 20),
    ("GET /v1/empresas/{id}/pagos/confirmados", 20),
    ("GET /v1/empresas/{id}/cobranza", 20),
    ("GET /v1/empresas/{id}/pagos/por-revisar", 20),
    // Las devoluciones por aprobar (aclarado 27), medido: identidad y empresa, una lectura de ventas y otra de contactos.
    ("GET /v1/empresas/{id}/reembolsos/por-aprobar", 10),
    ("POST /v1/empresas/{id}/eventos/{producto}/check-in", 18),
    ("GET /v1/empresas/{id}/eventos/{producto}/puerta", 30),
    ("DELETE /v1/empresas/{id}/inscripciones/{inscripcion}/llegada", 14),
    ("POST /v1/empresas/{id}/inscripciones/{inscripcion}/llegada", 18),
    ("POST /v1/empresas/{id}/eventos/{producto}/grupo", 16),
    ("POST /v1/empresas/{id}/eventos/{producto}/lista-espera", 20),
    ("GET /v1/empresas/{id}/eventos/{producto}/lista-espera", 13),
    (
        "POST /v1/empresas/{id}/eventos/{producto}/lista-espera/ofrecer",
        20,
    ),
    (
        "POST /v1/empresas/{id}/inscripciones/{inscripcion}/cancelacion",
        22,
    ),
    ("POST /v1/empresas/{id}/productos (campaña)", 8),
    ("POST /v1/empresas/{id}/marcas/{marca}/recursos", 12),
    ("GET /v1/empresas/{id}/marcas/{marca}/recursos", 7),
    ("POST /v1/empresas/{id}/anuncios/cuentas", 16),
    ("PATCH /v1/empresas/{id}/anuncios/cuentas/{cuenta}", 13),
    ("GET /v1/empresas/{id}/anuncios/cuentas", 7),
    ("POST /v1/empresas/{id}/campanas", 31),
    // Además de las marcas, resuelve productos autorizados antes del límite y carga el avance en bloque.
    ("GET /v1/empresas/{id}/campanas", 23 + AGENDA),
    ("PATCH /v1/empresas/{id}/campanas/{campana}", 39),
    ("PUT /v1/empresas/{id}/campanas/{campana}/landing", 37),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/landing/pagina",
        47 + AGENDA,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/landing/revision",
        41 + 3 * AGENDA + ORIGINAL + 2,
    ),
    (
        "GET /v1/empresas/{id}/campanas/{campana}/landing/revision",
        19 + AGENDA + ORIGINAL + RONDA,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/pasos/{paso}",
        41 + 2 * AGENDA,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/pasos/{paso} (aprobar)",
        42 + 3 * AGENDA + ORIGINAL + 1,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/landing/revision/hallazgos/{hallazgo}/descartar",
        41 + 2 * AGENDA + RONDA + 1,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/landing/aprobar",
        42 + 3 * AGENDA + ORIGINAL + 1,
    ),
    (
        "GET /v1/empresas/{id}/campanas/{campana}/landing/html-final",
        19 + AGENDA + ORIGINAL,
    ),
    ("GET /v1/empresas/{id}/campanas/{campana}/pasos", 19 + AGENDA),
    ("POST /v1/empresas/{id}/campanas/{campana}/prueba", 19 + AGENDA),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/comprobaciones/{clave}",
        36 + 2 * AGENDA,
    ),
    (
        "POST /v1/empresas/{id}/campanas/{campana}/comprobaciones/{clave} (meta)",
        42 + 2 * AGENDA,
    ),
    // La lectura pública y la marca firmada comprueban además el estado de la empresa antes de servir o registrar.
    ("POST /l/{codigo}/registro (marca de prueba)", 28),
    ("GET /v1/empresas/{id}/campanas/{campana}", 23 + AGENDA),
    ("POST /v1/empresas/{id}/campanas/{campana}/publicar", 38 + AGENDA),
    ("GET /l/{codigo}/", 12),
    ("GET /l/{codigo}/ (primera visita con la marca de prueba)", 22),
    ("GET /l/{codigo}/medicion.js", 23),
    ("POST /l/{codigo}/registro (parcial)", 48),
    ("POST /l/{codigo}/registro (completo)", 60),
    ("POST /v1/empresas/{id}/campanas/{campana}/terminar", 33 + AGENDA),
    // Documentos (spec 025). La subida comprueba una marca y un rol. Los cambios también leen la vista final.
    ("POST /v1/empresas/{id}/documentos", 25),
    ("GET /v1/empresas/{id}/documentos", 7),
    ("GET /v1/empresas/{id}/documentos/{documento}", 7),
    ("PUT /v1/empresas/{id}/documentos/{documento}/roles", 19),
    ("POST /v1/empresas/{id}/documentos/{documento}/archivar", 16),
    ("POST /v1/empresas/{id}/documentos/{documento}/reactivar", 16),
    ("POST /v1/empresas/{id}/documentos/{documento}/reintentar", 16),
];

// Los topes de las invitaciones (013, pieza B), medidos con una persona ya enlazada: 2 viajes de identidad y 1 para el estado de
// la empresa en las de la empresa. Listar es una transacción con una sentencia (7: BEGIN, set_config, SELECT y COMMIT). Anular es una
// transacción con el `UPDATE` y el `INSERT` de su auditoría (8). Invitar suma la pregunta de si ya es miembro, el `INSERT` de la
// invitación y el de su auditoría, más el aviso por correo: el nombre de la empresa y encolar en su transacción (14). Reenviar es el
// `UPDATE`, el `INSERT` de la auditoría y el aviso (13). Aceptar no tiene empresa: 2 de identidad, 4 de buscar la invitación por su
// token (BEGIN, set_config, SELECT y COMMIT), 1 del estado de la empresa y 8 de la transacción de aceptar (BEGIN, set_config, el
// `UPDATE` de la invitación, la persona, la membresía y las dos filas de auditoría, y COMMIT): 15.
const CUPO_INVITAR: usize = 14;
const CUPO_LISTAR: usize = 7;
const CUPO_REENVIAR: usize = 13;
const CUPO_CAMBIAR: usize = 8;
const CUPO_ACEPTAR: usize = 15;

/// Ventas (spec 020, T6): productos, enlaces, pagos con captura, revisión, reembolsos y anulación. El pedido se siembra con SQL
/// (crearlo es de eventos). Los dos pedidos con cuerpo binario (la captura y su lectura) se miden aparte de `medir`, que habla JSON.
async fn ventas(m: &mut Medidor<'_>, admin: &str, gerencia: &str, empresa: &str, marca: &str) {
    let pool = comun::pool_migrado().await.unwrap();
    let empresa_id = EmpresaId::desde(empresa.rsplit('/').next().unwrap().parse().unwrap());
    let marca_id = MarcaId::desde(marca.rsplit('/').next().unwrap().parse().unwrap());
    let ok = StatusCode::OK;
    let producto = m
        .medir(
            "POST /v1/empresas/{id}/productos",
            StatusCode::CREATED,
            admin,
            Method::POST,
            &format!("{empresa}/productos"),
            Some(json!({"marca_id": marca_id.valor(), "nombre": "Retiro", "tipo": "evento", "precio_centimos": 28000, "moneda": "PEN"})),
        )
        .await;
    let producto_id = producto["id"].as_str().unwrap().to_owned();
    m.medir(
        "PATCH /v1/empresas/{id}/productos/{producto}",
        ok,
        admin,
        Method::PATCH,
        &format!("{empresa}/productos/{producto_id}"),
        Some(json!({"estado": "a_la_venta"})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/productos",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/productos"),
        None,
    )
    .await;
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa_id).await.unwrap();
    let contacto: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa_id.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let pedido: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, estado, moneda) VALUES ($1, $2, 'abierto', 'PEN') RETURNING id",
    )
    .bind(empresa_id.valor())
    .bind(contacto)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento) VALUES ($1, $2, $3, 1, 280, 0)",
    )
    .bind(empresa_id.valor())
    .bind(pedido)
    .bind(producto_id.parse::<uuid::Uuid>().unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    m.medir(
        "POST /v1/empresas/{id}/pedidos/{pedido}/enlaces",
        StatusCode::CREATED,
        admin,
        Method::POST,
        &format!("{empresa}/pedidos/{pedido}/enlaces"),
        Some(json!({"tipo": "total", "url": "https://pago.example/abc", "enviado": true})),
    )
    .await;
    // El enlace a la página de pago y la página misma (spec 029), sin sesión aunque aquí viaje el token.
    let pagina = m
        .medir(
            "POST /v1/empresas/{id}/pedidos/{pedido}/enlaces (página)",
            StatusCode::CREATED,
            admin,
            Method::POST,
            &format!("{empresa}/pedidos/{pedido}/enlaces"),
            Some(json!({"tipo": "total"})),
        )
        .await;
    let codigo = pagina["url"].as_str().unwrap().rsplit('/').next().unwrap();
    m.medir(
        "GET /v1/pagar/{codigo}",
        ok,
        admin,
        Method::GET,
        &format!("/v1/pagar/{codigo}"),
        None,
    )
    .await;
    // La captura: cuerpo binario, medido a mano.
    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
    let ruta = format!("{empresa}/pedidos/{pedido}/pagos?via=yape&monto_centimos=28000&operacion=OP-1");
    let pago = m
        .medir_crudo(
            "POST /v1/empresas/{id}/pedidos/{pedido}/pagos",
            StatusCode::CREATED,
            admin,
            Method::POST,
            &ruta,
            Some("image/png"),
            png,
        )
        .await;
    let pago_id = serde_json::from_slice::<Value>(&pago).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    m.medir_crudo(
        "GET /v1/empresas/{id}/pagos/{pago}/captura",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/pagos/{pago_id}/captura"),
        None,
        vec![],
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/pagos/{pago}/revision",
        ok,
        admin,
        Method::POST,
        &format!("{empresa}/pagos/{pago_id}/revision"),
        Some(json!({"decision": "aprobar"})),
    )
    .await;
    let reembolso = m
        .medir(
            "POST /v1/empresas/{id}/pagos/{pago}/reembolsos",
            StatusCode::CREATED,
            admin,
            Method::POST,
            &format!("{empresa}/pagos/{pago_id}/reembolsos"),
            Some(json!({"monto_centimos": 1000, "motivo": "Pagó dos veces"})),
        )
        .await;
    m.medir(
        "POST /v1/empresas/{id}/reembolsos/{reembolso}/aprobacion",
        ok,
        gerencia,
        Method::POST,
        &format!(
            "{empresa}/reembolsos/{}/aprobacion",
            reembolso["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    // Otra devolución (sin medir: su ruta ya se midió), que Gerencia rechaza con su motivo (aclarado 24).
    let (s, otro, _) = pedir_como(
        m.app,
        Some(admin),
        Method::POST,
        &format!("{empresa}/pagos/{pago_id}/reembolsos"),
        Some(json!({"monto_centimos": 1000, "motivo": "Pagó dos veces"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{otro}");
    m.medir(
        "GET /v1/empresas/{id}/reembolsos/por-aprobar",
        ok,
        gerencia,
        Method::GET,
        &format!("{empresa}/reembolsos/por-aprobar"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/reembolsos/{reembolso}/rechazo",
        ok,
        gerencia,
        Method::POST,
        &format!("{empresa}/reembolsos/{}/rechazo", otro["id"].as_str().unwrap()),
        Some(json!({"motivo": "No pagó dos veces"})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/pedidos/{pedido}/anulacion",
        StatusCode::NO_CONTENT,
        admin,
        Method::POST,
        &format!("{empresa}/pedidos/{pedido}/anulacion"),
        None,
    )
    .await;
}

/// Campañas, anuncios y el receptor de registro (spec 024, B1). Mide cada ruta nueva con la persona ya enlazada: las lecturas
/// y los comandos con sesión, y la landing pública (sin sesión, la misma que manda la persona que se registra).
async fn campanas(m: &mut Medidor<'_>, admin: &str, empresa: &str, marca: &str) {
    let (ok, creado) = (StatusCode::OK, StatusCode::CREATED);
    let marca_id = marca.rsplit('/').next().unwrap().to_owned();
    let p = m.medir("POST /v1/empresas/{id}/productos (campaña)", creado, admin, Method::POST, &format!("{empresa}/productos"),
        Some(json!({"marca_id": marca_id, "nombre": "Taller medido", "tipo": "evento", "precio_centimos": 100, "moneda": "PEN"}))).await;
    let digitos = || uuid::Uuid::now_v7().as_u128().to_string()[..15].to_owned();
    let px = m
        .medir(
            "POST /v1/empresas/{id}/marcas/{marca}/recursos",
            creado,
            admin,
            Method::POST,
            &format!("{marca}/recursos"),
            Some(json!({"tipo": "pixel_meta", "nombre": "pixel", "texto": digitos(), "detalle": "Pixel"})),
        )
        .await;
    m.medir(
        "GET /v1/empresas/{id}/marcas/{marca}/recursos",
        ok,
        admin,
        Method::GET,
        &format!("{marca}/recursos"),
        None,
    )
    .await;
    let cuenta = m.medir("POST /v1/empresas/{id}/anuncios/cuentas", creado, admin, Method::POST, &format!("{empresa}/anuncios/cuentas"),
        Some(json!({"plataforma": "meta", "nombre": "Cuenta", "id_externo": format!("act_{}", digitos()), "pixel_recurso_id": px["id"]}))).await;
    m.medir(
        "PATCH /v1/empresas/{id}/anuncios/cuentas/{cuenta}",
        ok,
        admin,
        Method::PATCH,
        &format!("{empresa}/anuncios/cuentas/{}", cuenta["id"].as_str().unwrap()),
        Some(json!({"nombre": "Cuenta medida"})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/anuncios/cuentas",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/anuncios/cuentas"),
        None,
    )
    .await;
    let c = m.medir("POST /v1/empresas/{id}/campanas", creado, admin, Method::POST, &format!("{empresa}/campanas"),
        Some(json!({"producto_id": p["id"], "cuenta_anuncios_id": cuenta["id"], "nombre": "Medida", "frase": "Hola"}))).await;
    let ruta = format!("{empresa}/campanas/{}", c["id"].as_str().unwrap());
    let codigo = c["codigo"].as_str().unwrap().to_owned();
    let f = m.medir("PATCH /v1/empresas/{id}/campanas/{campana}", ok, admin, Method::PATCH, &ruta,
        Some(json!({"version": 1, "producto_id": p["id"], "cuenta_anuncios_id": cuenta["id"], "nombre": "Medida", "frase": "Hola"}))).await;
    let landing = json!({"version": f["version"], "titular": "T", "descripcion": "D", "registro": "cuestionario", "prefijo_eventos": "M", "etapas":[{"nombre":"Entro","disparador":"entro"}],
        "consentimiento": {"version": "v1", "texto": "Acepto", "cubre": [{"finalidad": "promociones", "canal": "whatsapp"}]},
        "preguntas": [{"paso": 1, "orden": 1, "etiqueta": "Nombre", "tipo": "nombre"}, {"paso": 1, "orden": 2, "etiqueta": "WhatsApp", "tipo": "whatsapp"}]});
    let f = m
        .medir(
            "PUT /v1/empresas/{id}/campanas/{campana}/landing",
            ok,
            admin,
            Method::PUT,
            &format!("{ruta}/landing"),
            Some(landing),
        )
        .await;
    m.medir_crudo(
        "POST /v1/empresas/{id}/campanas/{campana}/landing/pagina",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/landing/pagina"),
        Some("text/html"),
        br#"<html><body>25/12/1999<form><input name="nombre"><input type="tel"><button>Enviar</button></form></body></html>"#.to_vec(),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/landing/revision",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/landing/revision"),
        None,
    )
    .await;
    let informe = m
        .medir(
            "GET /v1/empresas/{id}/campanas/{campana}/landing/revision",
            ok,
            admin,
            Method::GET,
            &format!("{ruta}/landing/revision"),
            None,
        )
        .await;
    let h = informe["hallazgos"][0]["id"].as_str().unwrap();
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/landing/revision/hallazgos/{hallazgo}/descartar",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/landing/revision/hallazgos/{h}/descartar"),
        Some(json!({"motivo":"Es una fecha histórica"})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/pasos/{paso}",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/pasos/enlace"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/pasos/{paso} (aprobar)",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/pasos/aprobar"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/landing/aprobar",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/landing/aprobar"),
        Some(json!({"mapeo":{}})),
    )
    .await;
    m.medir_crudo(
        "GET /v1/empresas/{id}/campanas/{campana}/landing/html-final",
        ok,
        admin,
        Method::GET,
        &format!("{ruta}/landing/html-final"),
        None,
        vec![],
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/campanas/{campana}/pasos",
        ok,
        admin,
        Method::GET,
        &format!("{ruta}/pasos"),
        None,
    )
    .await;
    let prueba = m
        .medir(
            "POST /v1/empresas/{id}/campanas/{campana}/prueba",
            ok,
            admin,
            Method::POST,
            &format!("{ruta}/prueba"),
            None,
        )
        .await;
    // Issue #99: la primera visita con la marca de prueba anota «Se abrió».
    let visita = format!("/l/{codigo}/?prueba={}", prueba["marca_prueba"].as_str().unwrap());
    m.medir_crudo(VISITA_QUE_ANOTA, ok, admin, Method::GET, &visita, None, vec![])
        .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/comprobaciones/{clave}",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/comprobaciones/abrio"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/comprobaciones/{clave} (meta)",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/comprobaciones/meta"),
        None,
    )
    .await;
    let preguntas = &f["landing"]["preguntas"];
    let envio = |r: uuid::Uuid, completo: bool, marca: Option<&str>| {
        let mut e = json!({"registro_id": r, "paso": 1, "completo": completo, "consentimiento_version": "v1", "acepta_privacidad": true,
            "respuestas": {preguntas[0]["id"].as_str().unwrap(): "Ana", preguntas[1]["id"].as_str().unwrap(): "900000012"}});
        if let Some(mp) = marca {
            e["marca_prueba"] = json!(mp);
        }
        e
    };
    let registro = format!("/l/{codigo}/registro");
    m.medir(
        "POST /l/{codigo}/registro (marca de prueba)",
        StatusCode::ACCEPTED,
        admin,
        Method::POST,
        &registro,
        Some(envio(uuid::Uuid::now_v7(), true, prueba["marca_prueba"].as_str())),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/campanas/{campana}",
        ok,
        admin,
        Method::GET,
        &ruta,
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/publicar",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/publicar"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/campanas",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/campanas"),
        None,
    )
    .await;
    m.medir_crudo(
        "GET /l/{codigo}/",
        ok,
        admin,
        Method::GET,
        &format!("/l/{codigo}/"),
        None,
        vec![],
    )
    .await;
    m.medir_crudo(
        "GET /l/{codigo}/medicion.js",
        ok,
        admin,
        Method::GET,
        &format!("/l/{codigo}/medicion.js"),
        None,
        vec![],
    )
    .await;
    let r = uuid::Uuid::now_v7();
    m.medir(
        "POST /l/{codigo}/registro (parcial)",
        StatusCode::ACCEPTED,
        admin,
        Method::POST,
        &registro,
        Some(envio(r, false, None)),
    )
    .await;
    m.medir(
        "POST /l/{codigo}/registro (completo)",
        StatusCode::ACCEPTED,
        admin,
        Method::POST,
        &registro,
        Some(envio(r, true, None)),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/campanas/{campana}/terminar",
        ok,
        admin,
        Method::POST,
        &format!("{ruta}/terminar"),
        None,
    )
    .await;
}

/// Eventos (spec 020, T6): las 21 rutas, en el orden de un evento real (crear, inscribir, puerta, grupo, lista de espera,
/// cancelar y cambiar la fecha). Los contactos se siembran con SQL (son de otro módulo).
async fn eventos(m: &mut Medidor<'_>, admin: &str, empresa: &str, marca: &str) {
    let pool = comun::pool_migrado().await.unwrap();
    let empresa_id = EmpresaId::desde(empresa.rsplit('/').next().unwrap().parse().unwrap());
    let (ok, creado, vacio) = (StatusCode::OK, StatusCode::CREATED, StatusCode::NO_CONTENT);
    let fecha =
        json!({"inicia_en": "2031-03-01T15:00:00Z", "modalidad": "presencial", "lugar": "Lima", "cupos": 1});
    let cuerpo = json!({
        "marca_id": marca.rsplit('/').next().unwrap(), "nombre": "Taller medido", "precio_centimos": 28000, "moneda": "PEN",
        "porcentaje_separacion": 50, "fecha": fecha
    });
    let ev = m
        .medir(
            "POST /v1/empresas/{id}/eventos",
            creado,
            admin,
            Method::POST,
            &format!("{empresa}/eventos"),
            Some(cuerpo),
        )
        .await;
    let producto = ev["producto_id"].as_str().unwrap().to_owned();
    let f = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let evento = format!("{empresa}/eventos/{producto}");
    m.medir(
        "GET /v1/empresas/{id}/eventos",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/eventos"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/eventos/resumen",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/eventos/resumen"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/eventos/{producto}",
        ok,
        admin,
        Method::GET,
        &evento,
        None,
    )
    .await;
    m.medir(
        "PATCH /v1/empresas/{id}/eventos/{producto}",
        ok,
        admin,
        Method::PATCH,
        &evento,
        Some(json!({"dirige": "Ana"})),
    )
    .await;
    let otra = json!({"inicia_en": "2031-04-01T15:00:00Z", "modalidad": "virtual", "enlace": "https://meet.example/x"});
    m.medir(
        "POST /v1/empresas/{id}/eventos/{producto}/fechas",
        creado,
        admin,
        Method::POST,
        &format!("{evento}/fechas"),
        Some(otra),
    )
    .await;
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa_id).await.unwrap();
    let mut contactos = vec![];
    for _ in 0..2 {
        let c: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Medida') RETURNING id",
        )
        .bind(empresa_id.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        contactos.push(c);
    }
    tx.commit().await.unwrap();
    let ins = m
        .medir(
            "POST /v1/empresas/{id}/inscripciones",
            creado,
            admin,
            Method::POST,
            &format!("{empresa}/inscripciones"),
            Some(json!({"fecha_id": f, "contacto_id": contactos[0], "acompanantes": 0})),
        )
        .await;
    let i = ins["id"].as_str().unwrap().to_owned();
    let inscripcion = format!("{empresa}/inscripciones/{i}");
    m.medir(
        "GET /v1/empresas/{id}/eventos/{producto}/inscripciones",
        ok,
        admin,
        Method::GET,
        &format!("{evento}/inscripciones"),
        None,
    )
    .await;
    for (nombre, ruta) in [
        ("GET /v1/empresas/{id}/pagos/excepciones", "pagos/excepciones"),
        ("GET /v1/empresas/{id}/pagos/confirmados", "pagos/confirmados"),
        ("GET /v1/empresas/{id}/pagos/por-revisar", "pagos/por-revisar"),
        ("GET /v1/empresas/{id}/cobranza", "cobranza"),
    ] {
        m.medir(nombre, ok, admin, Method::GET, &format!("{empresa}/{ruta}"), None)
            .await;
    }
    m.medir(
        "POST /v1/empresas/{id}/eventos/{producto}/check-in",
        ok,
        admin,
        Method::POST,
        &format!("{evento}/check-in"),
        Some(json!({"codigo": ins["codigo"]})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/eventos/{producto}/puerta",
        ok,
        admin,
        Method::GET,
        &format!("{evento}/puerta?buscar=medida"),
        None,
    )
    .await;
    m.medir(
        "DELETE /v1/empresas/{id}/inscripciones/{inscripcion}/llegada",
        vacio,
        admin,
        Method::DELETE,
        &format!("{inscripcion}/llegada"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/inscripciones/{inscripcion}/llegada",
        ok,
        admin,
        Method::POST,
        &format!("{inscripcion}/llegada"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/eventos/{producto}/grupo",
        ok,
        admin,
        Method::POST,
        &format!("{evento}/grupo"),
        Some(json!({"inscripciones": [i]})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/eventos/{producto}/lista-espera",
        creado,
        admin,
        Method::POST,
        &format!("{evento}/lista-espera"),
        Some(json!({"fecha_id": f, "contacto_id": contactos[1]})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/eventos/{producto}/lista-espera",
        ok,
        admin,
        Method::GET,
        &format!("{evento}/lista-espera"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/eventos/{producto}/lista-espera/ofrecer",
        ok,
        admin,
        Method::POST,
        &format!("{evento}/lista-espera/ofrecer"),
        Some(json!({"fecha_id": f})),
    )
    .await;
    // A quien ya llegó no se le cancela (020-E14): antes se deshace la llegada que se acaba de medir.
    let llegada = format!("{inscripcion}/llegada");
    let (s, r, _) = pedir_como(m.app, Some(admin), Method::DELETE, &llegada, None).await;
    assert_eq!(s, vacio, "{r}");
    m.medir(
        "POST /v1/empresas/{id}/inscripciones/{inscripcion}/cancelacion",
        vacio,
        admin,
        Method::POST,
        &format!("{inscripcion}/cancelacion"),
        None,
    )
    .await;
    let nueva =
        json!({"inicia_en": "2031-03-02T15:00:00Z", "modalidad": "presencial", "lugar": "Cusco", "cupos": 1});
    m.medir(
        "PATCH /v1/empresas/{id}/eventos/{producto}/fechas/{fecha}",
        ok,
        admin,
        Method::PATCH,
        &format!("{evento}/fechas/{f}"),
        Some(nueva),
    )
    .await;
}

/// La carpeta de archivos de esta corrida: ahí quedan las capturas y la imagen que se mide.
static CARPETA: std::sync::LazyLock<std::path::PathBuf> = std::sync::LazyLock::new(|| {
    std::env::temp_dir().join(format!("sentencias-capturas-{}", uuid::Uuid::new_v4()))
});

/// Una ruta medida: su nombre y las sentencias que mandó.
struct Medicion {
    nombre: &'static str,
    sentencias: Vec<String>,
}

/// Hace los pedidos y guarda, de los medidos, qué sentencias mandó cada uno.
struct Medidor<'a> {
    app: &'a Router,
    registro: &'a Registro,
    mediciones: Vec<Medicion>,
}

impl Medidor<'_> {
    /// Un pedido medido: guarda sus sentencias bajo `nombre` y devuelve el cuerpo. Exige el estado esperado, para no
    /// medir un error.
    async fn medir(
        &mut self,
        nombre: &'static str,
        esperado: StatusCode,
        token: &str,
        metodo: Method,
        ruta: &str,
        cuerpo: Option<Value>,
    ) -> Value {
        self.registro.tomar();
        let (estado, cuerpo, _) = pedir_como(self.app, Some(token), metodo, ruta, cuerpo).await;
        let sentencias = self.registro.tomar();
        assert_eq!(estado, esperado, "{nombre}: {cuerpo}");
        self.mediciones.push(Medicion { nombre, sentencias });
        cuerpo
    }

    /// Como [`Medidor::medir`] pero con cuerpo binario (la captura de un pago): devuelve los bytes de la respuesta. Lleva los
    /// mismos datos que `medir` más el tipo y los bytes del cuerpo.
    #[allow(clippy::too_many_arguments)]
    async fn medir_crudo(
        &mut self,
        nombre: &'static str,
        esperado: StatusCode,
        token: &str,
        metodo: Method,
        ruta: &str,
        tipo: Option<&str>,
        cuerpo: Vec<u8>,
    ) -> Vec<u8> {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder()
            .method(metodo)
            .uri(ruta)
            .header("authorization", format!("Bearer {token}"));
        if let Some(t) = tipo {
            req = req.header("content-type", t);
        }
        self.registro.tomar();
        let r = self
            .app
            .clone()
            .oneshot(req.body(axum::body::Body::from(cuerpo)).unwrap())
            .await
            .unwrap();
        let estado = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        let sentencias = self.registro.tomar();
        assert_eq!(estado, esperado, "{nombre}: {}", String::from_utf8_lossy(&bytes));
        self.mediciones.push(Medicion { nombre, sentencias });
        bytes
    }
}

/// Carga como dueño de las tablas un número de WhatsApp (distinto en cada corrida: el teléfono es único) en la empresa, que la
/// app no puede escribir, y devuelve ese teléfono. El número es de esa marca (spec 028): así los comandos de chats miden también
/// la lectura de las marcas que ve la persona, que solo se hace si el número tiene marca.
async fn sembrar_chats(empresa: &str, marca: &str) -> (String, uuid::Uuid) {
    let telefono = comun::chats::telefono();
    let linea = uuid::Uuid::new_v4();
    let url = std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap();
    let dueno = plataforma::bd::conectar(&url, 1).await.unwrap();
    comun::chats::sembrar_numero(
        &dueno,
        empresa,
        linea,
        &telefono,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    )
    .await;
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(empresa.parse().unwrap()))
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE conversaciones.canales SET marca_id = '{marca}' WHERE empresa_id = '{empresa}' AND plataforma = 'whatsapp'"
    )))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    dueno.close().await;
    (telefono, linea)
}

/// Un contacto escribe al número: abre su chat con la recepción de mensajes (no tiene ruta HTTP, así que no se mide) y devuelve
/// el id del chat.
async fn contacto_escribe(empresa: &str, linea: uuid::Uuid, tel: &str, id: &str) -> String {
    use conversaciones_application::{EntranteDeContacto, RecibirMensajes};
    let pool = comun::pool_migrado().await.unwrap();
    let empresas = std::sync::Arc::new(empresas_application::ServicioConsultasEmpresas::nuevo(
        empresas_outbound::LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let (contactos, _) = crm_api::servicios_de_contactos(&pool, &empresas);
    let servicio = crm_api::encolador_de_plantillas(&pool, &empresas, &contactos);
    let r = servicio
        .recibir_mensaje(
            EmpresaId::desde(empresa.parse().unwrap()),
            kernel::CanalId::desde(linea),
            EntranteDeContacto {
                telefono_contacto: tel.to_owned(),
                tema: None,
                tipo: "texto".into(),
                contenido: Some("Hola".into()),
                id_externo: id.to_owned(),
                enviado_en: None,
            },
        )
        .await
        .unwrap();
    r.conversacion.valor().to_string()
}

/// Deja un mensaje del equipo como fallido y su salida terminada, como lo haría quien envía (no existe todavía): el dueño de las
/// tablas lo escribe directo. No se mide.
async fn dejar_fallido(empresa: &str, mensaje: &str) {
    let url = std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap();
    let dueno = plataforma::bd::conectar(&url, 1).await.unwrap();
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(empresa.parse().unwrap()))
        .await
        .unwrap();
    for sentencia in [
        format!("UPDATE conversaciones.mensajes SET estado_entrega = 'fallido' WHERE id = '{mensaje}'"),
        format!("UPDATE conversaciones.salidas SET estado = 'terminada' WHERE mensaje_id = '{mensaje}'"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sentencia))
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    dueno.close().await;
}

/// El id de un rol, de la lista que devolvió `GET …/roles`.
fn id_de_rol(roles: &Value, nombre: &str) -> String {
    roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["nombre"] == nombre)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// El token del último correo de invitación que la empresa le mandó a esa persona (64 hexadecimales después de `token=`), leído
/// de la cola de notificaciones. Solo sirve para que la medición de aceptar tenga con qué aceptar.
async fn token_de_invitacion(pool: &sqlx::PgPool, empresa: &str, destinatario: &str) -> String {
    let id = EmpresaId::desde(uuid::Uuid::parse_str(empresa).unwrap());
    let mut tx = plataforma::bd::transaccion_de(pool, id).await.unwrap();
    let cuerpo: String = sqlx::query_scalar(
        "SELECT cuerpo FROM notificaciones.envios WHERE destinatario_correo = $1 AND clave LIKE 'invitacion:%' ORDER BY creado_en DESC LIMIT 1",
    )
    .bind(destinatario)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let i = cuerpo.find("token=").unwrap() + "token=".len();
    cuerpo[i..].chars().take_while(char::is_ascii_hexdigit).collect()
}

/// La tabla de Markdown de las mediciones, para pegarla en la spec.
fn tabla(mediciones: &[Medicion]) -> String {
    mediciones.iter().fold(
        "| Ruta | Sentencias registradas | Viajes |\n|---|---|---|".to_owned(),
        |t, m| {
            format!(
                "{t}\n| {} | {} | {} |",
                m.nombre,
                m.sentencias.len(),
                viajes(&m.sentencias)
            )
        },
    )
}

/// Las cuatro rutas de publicaciones (spec 012, T9), con Rosa (Administradora): pedir una, ver cómo va ese pedido, y ver y
/// listar una que ya está por aprobar (se guarda por el puerto de escritura, fuera de lo medido). `marca` es la ruta de la marca de la empresa.
async fn publicaciones(m: &mut Medidor<'_>, token: &str, empresa: &str, marca: &str, autor: &str) {
    let pool = comun::pool_migrado().await.unwrap();
    let empresa_id = EmpresaId::desde(empresa.rsplit('/').next().unwrap().parse().unwrap());
    let marca_id = MarcaId::desde(marca.rsplit('/').next().unwrap().parse().unwrap());
    let base = format!("{empresa}/publicaciones");
    let aceptado = m
        .medir(
            "POST /v1/empresas/{id}/publicaciones/pedidos",
            StatusCode::ACCEPTED,
            token,
            Method::POST,
            &format!("{base}/pedidos"),
            Some(json!({"marca": marca_id.valor(), "formato": "imagen", "tema": "Cómo fijar tu precio"})),
        )
        .await;
    m.medir(
        "GET /v1/empresas/{id}/publicaciones/pedidos/{trabajo}",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}/pedidos/{}", aceptado["trabajo"].as_str().unwrap()),
        None,
    )
    .await;
    let autor = autor.parse().unwrap();
    let p = comun_pub::por_aprobar(&pool, empresa_id, marca_id, autor, 1).await;
    m.medir(
        "GET /v1/empresas/{id}/publicaciones",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}?estado=por_aprobar&limite=5"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/publicaciones/{publicacion}",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}/{p}"),
        None,
    )
    .await;
    salidas::recorrer(m, token, &pool, empresa_id, marca_id, autor, p).await;
}

/// Las rutas de Studios (spec 041), con Rosa (Administradora): pedir una producción, verla, listarla, cancelarla, el perfil de
/// marca y los materiales. Aprobar y devolver miden una producción puesta en revisión por el dueño de las tablas (el trabajador
/// que la produce no corre aquí). El material se guarda por el puerto de escritura, fuera de lo medido.
async fn studios(m: &mut Medidor<'_>, token: &str, empresa: &str, marca: &str) {
    let pool = comun::pool_migrado().await.unwrap();
    let empresa_id = EmpresaId::desde(empresa.rsplit('/').next().unwrap().parse().unwrap());
    let marca_id = MarcaId::desde(marca.rsplit('/').next().unwrap().parse().unwrap());
    let base = format!("{empresa}/studios");
    let material = comun_pub::material_de_studios(&pool, empresa_id, marca_id).await;
    let pedido = json!({"marca_id": marca_id.valor(), "modo": "reels", "formato": "vertical", "orden": "Un reel", "duracion_ms": 30_000, "material_ids": [material]});
    let aceptado = m
        .medir(
            "POST /v1/empresas/{id}/studios/producciones",
            StatusCode::ACCEPTED,
            token,
            Method::POST,
            &format!("{base}/producciones"),
            Some(pedido.clone()),
        )
        .await;
    let id = aceptado["id"].as_str().unwrap().to_owned();
    m.medir(
        "GET /v1/empresas/{id}/studios/producciones",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}/producciones?limite=5"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/studios/producciones/{produccion}",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}/producciones/{id}"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/studios/materiales",
        StatusCode::UNPROCESSABLE_ENTITY,
        token,
        Method::POST,
        &format!("{base}/materiales"),
        Some(json!({"marca_id": marca_id.valor(), "ruta": "../no.mp4", "con_permiso_uso": true})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/studios/materiales",
        StatusCode::OK,
        token,
        Method::GET,
        &format!("{base}/materiales?limite=5"),
        None,
    )
    .await;
    let perfil = format!("{base}/marcas/{}/perfil", marca_id.valor());
    m.medir("PUT /v1/empresas/{id}/studios/marcas/{marca}/perfil", StatusCode::NO_CONTENT, token, Method::PUT, &perfil, Some(json!({"publico": "Contadores", "voz": "Cercana", "paleta": "", "tipografia": "", "ofertas": "", "referencias": "", "version": 0})))
        .await;
    m.medir(
        "GET /v1/empresas/{id}/studios/marcas/{marca}/perfil",
        StatusCode::OK,
        token,
        Method::GET,
        &perfil,
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/studios/producciones/{produccion}/cancelar",
        StatusCode::OK,
        token,
        Method::POST,
        &format!("{base}/producciones/{id}/cancelar"),
        None,
    )
    .await;
    for (accion, cuerpo, nombre) in [
        (
            "aprobar",
            json!({}),
            "POST /v1/empresas/{id}/studios/producciones/{produccion}/aprobar",
        ),
        (
            "devolver",
            json!({"nota": "más corto"}),
            "POST /v1/empresas/{id}/studios/producciones/{produccion}/devolver",
        ),
    ] {
        let (_, a, _) = pedir_como(
            m.app,
            Some(token),
            Method::POST,
            &format!("{base}/producciones"),
            Some(pedido.clone()),
        )
        .await;
        let otra = a["id"].as_str().unwrap().to_owned();
        let version = comun_pub::producir_en_revision(empresa_id, otra.parse().unwrap()).await;
        if accion == "aprobar" {
            // El video de una producción en revisión: su archivo no está en esta prueba (404), pero mide lo que hace la ruta antes de
            // leerlo: el permiso, las marcas y buscar la ruta en la base.
            m.medir(
                "GET /v1/empresas/{id}/studios/producciones/{produccion}/video",
                StatusCode::NOT_FOUND,
                token,
                Method::GET,
                &format!("{base}/producciones/{otra}/video"),
                None,
            )
            .await;
        }
        let mut c = cuerpo;
        c["version"] = json!(version);
        m.medir(
            nombre,
            StatusCode::OK,
            token,
            Method::POST,
            &format!("{base}/producciones/{otra}/{accion}"),
            Some(c),
        )
        .await;
    }
}

/// Un pedido por ruta, en el orden que cada una necesita: primero las de usuarios, que una empresa suspendida corta, y
/// al final las de empresas.
async fn recorrer(app: &Router, registro: &Registro, pool: &sqlx::PgPool) -> Vec<Medicion> {
    let mut m = Medidor {
        app,
        registro,
        mediciones: Vec::new(),
    };
    let ok = StatusCode::OK;

    // Admin-plataforma crea la empresa y le suma, sin medir, dos personas.
    let creada = m
        .medir(
            "POST /v1/empresas",
            StatusCode::CREATED,
            comun::ADMIN,
            Method::POST,
            "/v1/empresas",
            Some(json!({"nombre": "Renaser", "slug": slug()})),
        )
        .await;
    let a = creada["id"].as_str().unwrap().to_owned();
    let (rosa, juan) = (correo("rosa"), correo("juan"));
    let rosa_id = agregar(app, &a, &rosa, "Administrador").await;
    let juan_id = agregar(app, &a, &juan, "Gerencia").await;

    // Rosa, Administradora: la primera vez se enlaza su cuenta; después se la reconoce.
    let t = format!("persona:{rosa}");
    let empresa = format!("/v1/empresas/{a}");
    m.medir(
        "GET /v1/empresas/{id} (primer pedido: enlaza la cuenta)",
        ok,
        &t,
        Method::GET,
        &empresa,
        None,
    )
    .await;
    m.medir("GET /v1/empresas/{id}", ok, &t, Method::GET, &empresa, None)
        .await;
    let roles = m
        .medir(
            "GET /v1/empresas/{id}/roles",
            ok,
            &t,
            Method::GET,
            &format!("{empresa}/roles"),
            None,
        )
        .await;
    // Invitaciones: invitar (Google, sin Keycloak), listar, reenviar, anular y aceptar con la sesión de quien se invitó.
    let invitaciones = format!("{empresa}/invitaciones");
    let marketing = id_de_rol(&roles, "Marketing");
    let invitada = m
        .medir(
            "POST /v1/empresas/{id}/invitaciones",
            StatusCode::CREATED,
            &t,
            Method::POST,
            &invitaciones,
            Some(json!({"correo": correo("inv"), "nombre": "Invitada Uno", "rol_id": marketing, "acceso": "google"})),
        )
        .await;
    m.medir(
        "GET /v1/empresas/{id}/invitaciones",
        ok,
        &t,
        Method::GET,
        &invitaciones,
        None,
    )
    .await;
    let id_invitada = invitada["id"].as_str().unwrap().to_owned();
    // Pasa el minuto de espera entre dos envíos (013-R14) para medir el reenvío bueno, no el 429.
    comun::envejecer_el_envio(pool, &a, &id_invitada).await;
    m.medir(
        "POST /v1/empresas/{id}/invitaciones/{invitacion}/reenviar",
        ok,
        &t,
        Method::POST,
        &format!("{invitaciones}/{id_invitada}/reenviar"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/invitaciones/{invitacion}/anular",
        ok,
        &t,
        Method::POST,
        &format!("{invitaciones}/{id_invitada}/anular"),
        None,
    )
    .await;
    let (aceptante, _) = (correo("acepta"), ());
    pedir_como(
        app,
        Some(&t),
        Method::POST,
        &invitaciones,
        Some(json!({"correo": aceptante, "nombre": "Acepta Dos", "rol_id": marketing, "acceso": "google"})),
    )
    .await;
    let token = token_de_invitacion(pool, &a, &aceptante).await;
    m.medir(
        "POST /v1/invitaciones/aceptar",
        ok,
        &format!("persona:{aceptante}"),
        Method::POST,
        "/v1/invitaciones/aceptar",
        Some(json!({"token": token})),
    )
    .await;
    let usuarios = format!("{empresa}/usuarios");
    let nueva = json!({"correo": correo("ana"), "nombre": "Ana", "rol_id": id_de_rol(&roles, "Marketing")});
    let ana = m
        .medir(
            "POST /v1/empresas/{id}/usuarios",
            StatusCode::CREATED,
            &t,
            Method::POST,
            &usuarios,
            Some(nueva),
        )
        .await;
    let ana = format!("{usuarios}/{}", ana["usuario_id"].as_str().unwrap());
    m.medir(
        "GET /v1/empresas/{id}/usuarios",
        ok,
        &t,
        Method::GET,
        &usuarios,
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/usuarios/{usuario}",
        ok,
        &t,
        Method::GET,
        &format!("{usuarios}/{juan_id}"),
        None,
    )
    .await;
    let cambio = json!({"version": 1, "rol_id": id_de_rol(&roles, "Gerencia")});
    m.medir(
        "PATCH /v1/empresas/{id}/usuarios/{usuario}",
        ok,
        &t,
        Method::PATCH,
        &ana,
        Some(cambio),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/usuarios/{usuario}/suspender",
        ok,
        &t,
        Method::POST,
        &format!("{ana}/suspender"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/usuarios/{usuario}/suspender (ya suspendida)",
        ok,
        &t,
        Method::POST,
        &format!("{ana}/suspender"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/usuarios/{usuario}/activar",
        ok,
        &t,
        Method::POST,
        &format!("{ana}/activar"),
        None,
    )
    .await;

    // Rosa, Administradora, maneja las marcas de su empresa.
    let marcas = format!("{empresa}/marcas");
    let marca = m
        .medir(
            "POST /v1/empresas/{id}/marcas",
            StatusCode::CREATED,
            &t,
            Method::POST,
            &marcas,
            Some(json!({"nombre": "Escuela Renaser", "nombre_corto": "Escuela", "color": "#c8102e"})),
        )
        .await;
    let marca = format!("{marcas}/{}", marca["id"].as_str().unwrap());
    m.medir("GET /v1/empresas/{id}/marcas", ok, &t, Method::GET, &marcas, None)
        .await;
    m.medir(
        "GET /v1/empresas/{id}/marcas/{marca}",
        ok,
        &t,
        Method::GET,
        &marca,
        None,
    )
    .await;
    m.medir(
        "PATCH /v1/empresas/{id}/marcas/{marca}",
        ok,
        &t,
        Method::PATCH,
        &marca,
        Some(json!({"version": 1, "color": "#00ff00"})),
    )
    .await;
    for (nombre, accion) in [
        ("POST /v1/empresas/{id}/marcas/{marca}/archivar", "archivar"),
        (
            "POST /v1/empresas/{id}/marcas/{marca}/archivar (ya archivada)",
            "archivar",
        ),
        ("POST /v1/empresas/{id}/marcas/{marca}/activar", "activar"),
    ] {
        m.medir(nombre, ok, &t, Method::POST, &format!("{marca}/{accion}"), None)
            .await;
    }

    // Marcas de una persona (spec 019): asignar una marca a Ana y leerlas. Ana es Gerencia: sigue viendo todas.
    let marca_de_ana = json!({"marcas": [marca.rsplit('/').next().unwrap()]});
    m.medir(
        "PUT /v1/empresas/{id}/usuarios/{usuario}/marcas",
        ok,
        &t,
        Method::PUT,
        &format!("{ana}/marcas"),
        Some(marca_de_ana),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/usuarios/{usuario}/marcas",
        ok,
        &t,
        Method::GET,
        &format!("{ana}/marcas"),
        None,
    )
    .await;

    publicaciones(&mut m, &t, &empresa, &marca, &rosa_id).await;
    studios(&mut m, &t, &empresa, &marca).await;
    ventas(&mut m, &t, &format!("persona:{juan}"), &empresa, &marca).await;
    eventos(&mut m, &t, &empresa, &marca).await;
    campanas(&mut m, &t, &empresa, &marca).await;

    // Los permisos: el catálogo, los de un rol y su cambio (un comando que escribe en una sola sentencia).
    m.medir("GET /v1/permisos", ok, &t, Method::GET, "/v1/permisos", None)
        .await;
    let de_rol = format!(
        "{empresa}/roles/{}/permisos",
        id_de_rol(&roles, "Coordinación de marketing")
    );
    m.medir(
        "GET /v1/empresas/{id}/roles/{rol}/permisos",
        ok,
        &t,
        Method::GET,
        &de_rol,
        None,
    )
    .await;
    let nuevos = json!({"version": 1, "permisos": ["personas:ver", "roles:ver"]});
    m.medir(
        "PUT /v1/empresas/{id}/roles/{rol}/permisos",
        ok,
        &t,
        Method::PUT,
        &de_rol,
        Some(nuevos),
    )
    .await;

    // Contactos: crear (con dos identidades), listar, buscar, ver, editar y registrar un consentimiento.
    let contactos = format!("{empresa}/contactos");
    let creado = m
        .medir(
            "POST /v1/empresas/{id}/contactos",
            StatusCode::CREATED,
            &t,
            Method::POST,
            &contactos,
            Some(json!({"nombre": "Rosa Quispe", "telefono": "+51987654321", "correo": "rosa.q@renaser.pe"})),
        )
        .await;
    let contacto = format!("{contactos}/{}", creado["id"].as_str().unwrap());
    m.medir(
        "GET /v1/empresas/{id}/contactos",
        ok,
        &t,
        Method::GET,
        &format!("{contactos}?limite=5"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/contactos?q=",
        ok,
        &t,
        Method::GET,
        &format!("{contactos}?q=rosa%2098765"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/contactos/{contacto}/consentimiento",
        StatusCode::CREATED,
        &t,
        Method::POST,
        &format!("{contacto}/consentimiento"),
        Some(json!({"finalidad": "promociones", "canal": "whatsapp", "otorgado": true, "fuente": "manual"})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/contactos/{contacto}",
        ok,
        &t,
        Method::GET,
        &contacto,
        None,
    )
    .await;
    m.medir(
        "PATCH /v1/empresas/{id}/contactos/{contacto}",
        ok,
        &t,
        Method::PATCH,
        &contacto,
        Some(json!({"version": 1, "nombre": "Rosa Quispe Ríos"})),
    )
    .await;

    // Identidades editables: agregar un teléfono y quitar la principal (la peor: además promueve a otra).
    let principal = creado["identidades"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["tipo"] == "telefono")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    m.medir(
        "POST /v1/empresas/{id}/contactos/{contacto}/identidades",
        StatusCode::CREATED,
        &t,
        Method::POST,
        &format!("{contacto}/identidades"),
        Some(json!({"version": 2, "tipo": "telefono", "valor": "+51911111111"})),
    )
    .await;
    m.medir(
        "DELETE /v1/empresas/{id}/contactos/{contacto}/identidades/{identidad}",
        ok,
        &t,
        Method::DELETE,
        &format!("{contacto}/identidades/{principal}?version=3"),
        None,
    )
    .await;

    // Chats (spec 017): un número y dos personas que atienden. La siembra no se mide.
    let luis = correo("luis");
    let luis_id = agregar(app, &a, &luis, "Atención al cliente").await;
    let (_, numero_de_chats) = sembrar_chats(&a, marca.rsplit('/').next().unwrap()).await;
    let creado = StatusCode::CREATED;
    let chat = contacto_escribe(&a, numero_de_chats, "+51955500001", "wamid.m1").await;
    let equipo = |resto: &str| format!("{empresa}/{resto}");
    for (nombre, ruta) in [
        ("GET /v1/empresas/{id}/lineas", "lineas"),
        ("GET /v1/empresas/{id}/canales", "canales"),
        ("GET /v1/empresas/{id}/conversaciones", "conversaciones?limite=5"),
        ("GET /v1/empresas/{id}/respuestas-rapidas", "respuestas-rapidas"),
        ("GET /v1/empresas/{id}/plantillas", "plantillas"),
    ] {
        m.medir(nombre, ok, &t, Method::GET, &equipo(ruta), None).await;
    }
    let de_chat = |resto: &str| equipo(&format!("conversaciones/{chat}/{resto}"));
    m.medir(
        "POST /v1/empresas/{id}/conversaciones/{chat}/tomar",
        ok,
        &t,
        Method::POST,
        &de_chat("tomar"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/conversaciones/{chat}/mensajes",
        creado,
        &t,
        Method::POST,
        &de_chat("mensajes"),
        Some(json!({"contenido": "Hola, ¿en qué te ayudo?"})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/conversaciones/{chat}/notas",
        creado,
        &t,
        Method::POST,
        &de_chat("notas"),
        Some(json!({"texto": "Prefiere llamadas"})),
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/conversaciones/{chat}",
        ok,
        &t,
        Method::GET,
        &equipo(&format!("conversaciones/{chat}")),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/asesores",
        ok,
        &t,
        Method::GET,
        &equipo("asesores"),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/conversaciones/{chat}/leido",
        StatusCode::NO_CONTENT,
        &t,
        Method::POST,
        &de_chat("leido"),
        None,
    )
    .await;
    // Un mensaje que quien envía (todavía no existe) da por fallido, para reenviarlo.
    let otro = pedir_como(
        app,
        Some(&t),
        Method::POST,
        &de_chat("mensajes"),
        Some(json!({"contenido": "Segundo"})),
    )
    .await
    .1;
    let fallido = otro["id"].as_str().unwrap().to_owned();
    dejar_fallido(&a, &fallido).await;
    m.medir(
        "POST /v1/empresas/{id}/mensajes/{mensaje}/reenviar",
        ok,
        &t,
        Method::POST,
        &equipo(&format!("mensajes/{fallido}/reenviar")),
        None,
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/conversaciones/{chat}/pasar",
        ok,
        &t,
        Method::POST,
        &de_chat("pasar"),
        Some(json!({"a": luis_id, "nota": "Pregunta por grupos"})),
    )
    .await;
    // Administración (spec 017, D8): alta y edición de un número, una plantilla y una respuesta rápida.
    let linea = m
        .medir(
            "POST /v1/empresas/{id}/lineas",
            creado,
            &t,
            Method::POST,
            &equipo("lineas"),
            Some(
                json!({"nombre": "Escuela", "telefono": comun::chats::telefono(), "responsable_id": luis_id,
                        "usos": ["ventas"]}),
            ),
        )
        .await;
    let linea = linea["id"].as_str().unwrap().to_owned();
    m.medir(
        "PATCH /v1/empresas/{id}/lineas/{linea}",
        ok,
        &t,
        Method::PATCH,
        &equipo(&format!("lineas/{linea}")),
        Some(json!({"version": 1, "nombre": "Escuela 2", "usos": ["soporte"]})),
    )
    .await;
    let canal = m
        .medir(
            "POST /v1/empresas/{id}/canales",
            creado,
            &t,
            Method::POST,
            &equipo("canales"),
            Some(
                json!({"plataforma": "facebook", "nombre": "Escuela", "id_externo": comun::chats::externo()}),
            ),
        )
        .await;
    let canal = canal["id"].as_str().unwrap().to_owned();
    m.medir(
        "PATCH /v1/empresas/{id}/canales/{canal}",
        ok,
        &t,
        Method::PATCH,
        &equipo(&format!("canales/{canal}")),
        Some(json!({"version": 1, "nombre": "Escuela 2", "requiere_autorizacion": true})),
    )
    .await;
    // Documentos de la IA (spec 025), con el Administrador: subir con un rol, verlos, cambiar sus roles, archivar y reactivar.
    let id_marca = marca.rsplit('/').next().unwrap();
    let documento = m
        .medir(
            "POST /v1/empresas/{id}/documentos",
            StatusCode::ACCEPTED,
            &t,
            Method::POST,
            &equipo("documentos"),
            Some(json!({"titulo": "Guía", "origen": "guia-sentencias", "texto": "Delegar es confiar.", "roles": [marketing], "marca_id": id_marca})),
        )
        .await;
    let documento = documento["id"].as_str().unwrap().to_owned();
    m.medir(
        "GET /v1/empresas/{id}/documentos",
        ok,
        &t,
        Method::GET,
        &equipo("documentos"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas/{id}/documentos/{documento}",
        ok,
        &t,
        Method::GET,
        &equipo(&format!("documentos/{documento}")),
        None,
    )
    .await;
    m.medir(
        "PUT /v1/empresas/{id}/documentos/{documento}/roles",
        ok,
        &t,
        Method::PUT,
        &equipo(&format!("documentos/{documento}/roles")),
        Some(json!({"roles": [id_de_rol(&roles, "Gerencia")]})),
    )
    .await;
    for (nombre, accion) in [
        (
            "POST /v1/empresas/{id}/documentos/{documento}/archivar",
            "archivar",
        ),
        (
            "POST /v1/empresas/{id}/documentos/{documento}/reactivar",
            "reactivar",
        ),
    ] {
        m.medir(
            nombre,
            ok,
            &t,
            Method::POST,
            &equipo(&format!("documentos/{documento}/{accion}")),
            None,
        )
        .await;
    }
    // Simula el último fallo del trabajador, fuera de la medición, para probar el reintento permitido.
    let mut tx = plataforma::bd::transaccion_de(pool, EmpresaId::desde(a.parse().unwrap()))
        .await
        .unwrap();
    sqlx::query("UPDATE ia.documentos SET estado = 'fallido' WHERE id = $1")
        .bind(documento.parse::<uuid::Uuid>().unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    m.medir(
        "POST /v1/empresas/{id}/documentos/{documento}/reintentar",
        ok,
        &t,
        Method::POST,
        &equipo(&format!("documentos/{documento}/reintentar")),
        None,
    )
    .await;
    let plantilla = m
        .medir(
            "POST /v1/empresas/{id}/plantillas",
            creado,
            &t,
            Method::POST,
            &equipo("plantillas"),
            Some(json!({"linea_id": linea, "nombre": "aviso", "idioma": "es", "categoria": "utilidad", "cuerpo": "Hola"})),
        )
        .await;
    m.medir(
        "PATCH /v1/empresas/{id}/plantillas/{plantilla}",
        ok,
        &t,
        Method::PATCH,
        &equipo(&format!("plantillas/{}", plantilla["id"].as_str().unwrap())),
        Some(json!({"version": 1, "cuerpo": "Hola de nuevo"})),
    )
    .await;
    let respuesta = m
        .medir(
            "POST /v1/empresas/{id}/respuestas-rapidas",
            creado,
            &t,
            Method::POST,
            &equipo("respuestas-rapidas"),
            Some(json!({"titulo": "Saludo", "texto": "Hola"})),
        )
        .await;
    m.medir(
        "PATCH /v1/empresas/{id}/respuestas-rapidas/{respuesta}",
        ok,
        &t,
        Method::PATCH,
        &equipo(&format!(
            "respuestas-rapidas/{}",
            respuesta["id"].as_str().unwrap()
        )),
        Some(json!({"version": 1, "texto": "Hola de nuevo"})),
    )
    .await;
    // Otro chat, que Rosa toma sin medir, para resolverlo.
    for (id, tel, nombre, accion, cuerpo) in [(
        "wamid.m3",
        "+51955500003",
        "POST /v1/empresas/{id}/conversaciones/{chat}/resolver",
        "resolver",
        Some(json!({"motivo": "inscrito"})),
    )] {
        let otro = contacto_escribe(&a, numero_de_chats, tel, id).await;
        pedir_como(
            app,
            Some(&t),
            Method::POST,
            &equipo(&format!("conversaciones/{otro}/tomar")),
            None,
        )
        .await;
        m.medir(
            nombre,
            ok,
            &t,
            Method::POST,
            &equipo(&format!("conversaciones/{otro}/{accion}")),
            cuerpo,
        )
        .await;
    }
    // Seguimiento: crear una oportunidad, leerla de todas las formas, y moverla, asignarla, marcar una tarea y anotar una
    // interacción.
    let seg = format!("{empresa}/seguimiento");
    // La marca tiene que ser de la empresa (issue #51): se usa la que se creó arriba.
    let abierta = m
        .medir(
            "POST /v1/empresas/{id}/seguimiento/oportunidades",
            StatusCode::CREATED,
            &t,
            Method::POST,
            &format!("{seg}/oportunidades"),
            Some(json!({"telefono": "+51911222333", "marca_id": id_marca, "origen": "landing"})),
        )
        .await;
    // Dos más, sin medir: la bandeja y el kanban leen los contactos de las tres con UNA lectura por lotes, no una por contacto.
    for tel in ["+51911222444", "+51911222555"] {
        let cuerpo = json!({"telefono": tel, "marca_id": id_marca});
        let ruta = format!("{seg}/oportunidades");
        let (s, _, _) = pedir_como(app, Some(&t), Method::POST, &ruta, Some(cuerpo)).await;
        assert_eq!(s, StatusCode::CREATED);
    }
    let oportunidad = format!(
        "{seg}/oportunidades/{}",
        abierta["oportunidad"]["id"].as_str().unwrap()
    );
    let tarea = abierta["tareas"][0]["id"].as_str().unwrap().to_owned();
    for (nombre, ruta) in [
        (
            "GET /v1/empresas/{id}/seguimiento/leads",
            format!("{seg}/leads?limite=5"),
        ),
        (
            "GET /v1/empresas/{id}/seguimiento/kanban",
            format!("{seg}/kanban"),
        ),
        (
            "GET /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}",
            oportunidad.clone(),
        ),
        (
            "GET /v1/empresas/{id}/seguimiento/tareas-hoy",
            format!("{seg}/tareas-hoy"),
        ),
        (
            "GET /v1/empresas/{id}/seguimiento/resumen",
            format!("{seg}/resumen"),
        ),
        (
            "GET /v1/empresas/{id}/seguimiento/rendimiento",
            format!("{seg}/rendimiento"),
        ),
    ] {
        m.medir(nombre, ok, &t, Method::GET, &ruta, None).await;
    }
    m.medir(
        "POST /v1/empresas/{id}/seguimiento/interacciones",
        StatusCode::CREATED,
        &t,
        Method::POST,
        &format!("{seg}/interacciones"),
        Some(json!({"oportunidad_id": abierta["oportunidad"]["id"], "tipo": "llamada", "texto": "Contestó"})),
    )
    .await;
    m.medir(
        "PATCH /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}/etapa",
        ok,
        &t,
        Method::PATCH,
        &format!("{oportunidad}/etapa"),
        Some(json!({"version": 1, "etapa": "contactado"})),
    )
    .await;
    m.medir(
        "PATCH /v1/empresas/{id}/seguimiento/oportunidades/{oportunidad}/asesor",
        ok,
        &t,
        Method::PATCH,
        &format!("{oportunidad}/asesor"),
        Some(json!({"version": 2, "asesor_id": juan_id})),
    )
    .await;
    m.medir(
        "POST /v1/empresas/{id}/seguimiento/tareas/{tarea}/hecha",
        ok,
        &t,
        Method::POST,
        &format!("{seg}/tareas/{tarea}/hecha"),
        Some(json!({})),
    )
    .await;

    // Issue #49, punto 3: una persona CON marcas asignadas (Atención al cliente con la marca de prueba) y la lista de asesores de
    // un chat, que antes preguntaba las marcas de cada asesor. Se siembran cuatro asesores más para que se note el lote.
    let marca_id = marca.rsplit('/').next().unwrap();
    let marta = correo("marta");
    let marta_id = agregar(app, &a, &marta, "Atención al cliente").await;
    for nombre in ["pedro", "sara", "tito", "uma"] {
        let id = agregar(app, &a, &correo(nombre), "Atención al cliente").await;
        let (estado, cuerpo, _) = pedir_como(
            app,
            Some(&t),
            Method::PUT,
            &format!("{empresa}/usuarios/{id}/marcas"),
            Some(json!({"marcas": [marca_id]})),
        )
        .await;
        assert_eq!(estado, ok, "{cuerpo}");
    }
    let (estado, cuerpo, _) = pedir_como(
        app,
        Some(&t),
        Method::PUT,
        &format!("{empresa}/usuarios/{marta_id}/marcas"),
        Some(json!({"marcas": [marca_id]})),
    )
    .await;
    assert_eq!(estado, ok, "{cuerpo}");
    let de_marta = format!("persona:{marta}");
    // El primer pedido enlaza su cuenta: no se mide.
    let (estado, cuerpo, _) = pedir_como(app, Some(&de_marta), Method::GET, &empresa, None).await;
    assert_eq!(estado, ok, "{cuerpo}");
    m.medir(
        "GET /v1/empresas/{id}/conversaciones (persona con marcas asignadas)",
        ok,
        &de_marta,
        Method::GET,
        &equipo("conversaciones?limite=5"),
        None,
    )
    .await;
    let asesores = m
        .medir(
            "GET /v1/empresas/{id}/asesores?chat=",
            ok,
            &t,
            Method::GET,
            &equipo(&format!("asesores?chat={chat}")),
            None,
        )
        .await;
    // Todos ven la marca del chat (la tienen asignada o ven todas): la lista no pierde a nadie por leerla en lote.
    assert_eq!(asesores.as_array().unwrap().len(), 7, "{asesores}");

    // Admin-plataforma: la lista, la auditoría, la edición y los estados de la empresa.
    let admin = comun::ADMIN;
    m.medir(
        "GET /v1/empresas/{id}/auditoria",
        ok,
        admin,
        Method::GET,
        &format!("{empresa}/auditoria?limite=5"),
        None,
    )
    .await;
    m.medir(
        "GET /v1/empresas",
        ok,
        admin,
        Method::GET,
        "/v1/empresas?limite=5",
        None,
    )
    .await;
    let edicion = json!({"version": 1, "nombre": "Renaser SAC"});
    m.medir(
        "PATCH /v1/empresas/{id}",
        ok,
        admin,
        Method::PATCH,
        &empresa,
        Some(edicion),
    )
    .await;
    for (nombre, accion) in [
        ("POST /v1/empresas/{id}/suspender", "suspender"),
        ("POST /v1/empresas/{id}/suspender (ya suspendida)", "suspender"),
        ("POST /v1/empresas/{id}/activar", "activar"),
    ] {
        m.medir(
            nombre,
            ok,
            admin,
            Method::POST,
            &format!("{empresa}/{accion}"),
            None,
        )
        .await;
    }
    m.mediciones
}

#[tokio::test(flavor = "current_thread")]
async fn cada_ruta_manda_como_maximo_sus_viajes_a_la_base() {
    // Aceptación: 025-R17
    // Aceptación: 018-A24
    // Aceptación: 015-A19
    let keycloak = comun::keycloak().await;
    let Some(pool) = comun::pool_migrado().await else {
        return;
    };
    // Con carpeta de archivos propia: las capturas de pago de ventas se guardan de verdad y se miden.
    let app = crm_api::aplicacion_con_archivos(
        pool.clone(),
        std::time::Duration::from_secs(10),
        keycloak,
        Some(CARPETA.clone()),
    )
    .unwrap();
    let registro = Registro::default();
    let _guardia = tracing::subscriber::set_default(tracing_subscriber::registry().with(registro.clone()));
    tracing::callsite::rebuild_interest_cache();

    let mediciones = recorrer(&app, &registro, &pool).await;
    eprintln!("\n{}", tabla(&mediciones));

    let nombres: Vec<_> = mediciones.iter().map(|m| m.nombre).collect();
    let topes: Vec<_> = TOPES.iter().map(|(n, _)| *n).collect();
    let mut a_comparar = nombres.clone();
    a_comparar.sort_unstable();
    let mut esperados = topes.clone();
    esperados.sort_unstable();
    assert_eq!(
        a_comparar, esperados,
        "cada ruta medida tiene su tope, y al revés"
    );

    // CQRS ligero: un `GET` es una consulta y no escribe nada (salvo enlazar la cuenta de Keycloak a la persona la primera
    // vez, que es de identidad y no de la consulta). La única otra excepción la decidió el dueño el 21/12/2026 (issue #99): la
    // primera visita con la marca de prueba anota «Se abrió», como ya lo hace el dominio propio.
    let escritas: Vec<String> = mediciones
        .iter()
        .filter(|m| m.nombre.starts_with("GET") && m.nombre != VISITA_QUE_ANOTA)
        .flat_map(|m| {
            m.sentencias
                .iter()
                .filter(|s| !s.contains("identidad."))
                .filter(|s| {
                    ["INSERT", "UPDATE", "DELETE"]
                        .iter()
                        .any(|w| s.to_uppercase().contains(w))
                })
                .map(|s| format!("{}: {s}", m.nombre))
        })
        .collect();
    assert!(escritas.is_empty(), "un GET escribió:\n{}", escritas.join("\n"));

    let excedidas: Vec<String> = mediciones
        .iter()
        .filter_map(|m| {
            let tope = TOPES.iter().find(|(n, _)| *n == m.nombre).map(|(_, t)| *t)?;
            let n = viajes(&m.sentencias);
            (n > tope).then(|| {
                format!(
                    "{}: {n} viajes, el tope es {tope}\n  {}",
                    m.nombre,
                    m.sentencias.join("\n  ")
                )
            })
        })
        .collect();
    assert!(
        excedidas.is_empty(),
        "rutas que mandan más de lo permitido:\n{}",
        excedidas.join("\n")
    );
}

#[test]
fn los_viajes_suman_un_begin_por_transaccion() {
    let s = |t: &str| t.to_owned();
    assert_eq!(viajes(&[]), 0);
    assert_eq!(viajes(&[s("SELECT 1")]), 1);
    assert_eq!(
        viajes(&[
            s("SELECT set_config('app.empresa_id', $1, true)"),
            s("SELECT 1"),
            s("COMMIT")
        ]),
        4
    );
}

/// La lectura por lotes de `contactos-api` es UNA sentencia de lectura: una transacción de la empresa (`BEGIN`, `set_config` y
/// `COMMIT`) y un solo `SELECT`, sea cual sea la cantidad de ids (015-A27). Con una lista vacía no toca la base.
#[tokio::test(flavor = "current_thread")]
async fn los_resumenes_por_lotes_son_una_sola_sentencia() {
    use contactos_api::ConsultaContactos;
    use empresas_application::ServicioConsultasEmpresas;
    use empresas_outbound::LecturaEmpresasPg;
    use kernel::{ContactoId, EmpresaId};
    use std::sync::Arc;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let registro = Registro::default();
    let _guardia = tracing::subscriber::set_default(tracing_subscriber::registry().with(registro.clone()));
    tracing::callsite::rebuild_interest_cache();
    let empresa = comun::crear_empresa(&app).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut ids = Vec::new();
    for n in 0..10 {
        let (s, c, _) = pedir_como(
            &app,
            Some(comun::ADMIN),
            Method::POST,
            &format!("/v1/empresas/{empresa}/contactos"),
            Some(json!({"telefono": format!("+5198000000{n}")})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        ids.push(ContactoId::desde(
            uuid::Uuid::parse_str(c["id"].as_str().unwrap()).unwrap(),
        ));
    }
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let (_, consultas) = crm_api::servicios_de_contactos(&pool, &empresas);
    let empresa = EmpresaId::desde(uuid::Uuid::parse_str(&empresa).unwrap());
    registro.tomar();
    let r = consultas.resumenes(empresa, &ids).await.unwrap();
    let sentencias = registro.tomar();
    assert_eq!(r.len(), 10);
    let lecturas = sentencias
        .iter()
        .filter(|s| s.to_uppercase().starts_with("SELECT C.ID"))
        .count();
    assert_eq!(
        lecturas,
        1,
        "una sola lectura para 10 ids:\n{}",
        sentencias.join("\n")
    );
    assert!(
        viajes(&sentencias) <= 4,
        "{} viajes:\n{}",
        viajes(&sentencias),
        sentencias.join("\n")
    );
    registro.tomar();
    assert!(consultas.resumenes(empresa, &[]).await.unwrap().is_empty());
    assert!(registro.tomar().is_empty(), "una lista vacía no toca la base");
}

/// La consulta pública de canales (`conversaciones-api`) es UNA sentencia de lectura por llamada: una transacción de la empresa
/// (`BEGIN`, `set_config` y `COMMIT`) y un solo `SELECT`, y `de_marca` trae a lo más 200 aunque la marca tenga más (026-A14).
#[tokio::test(flavor = "current_thread")]
async fn la_consulta_publica_de_canales_es_una_sola_sentencia_y_tiene_tope() {
    // Aceptación: 026-A14
    use conversaciones_api::{ConsultaCanales, TOPE_DE_CANALES};
    use kernel::CanalId;
    let Some((app, pool)) = app_con(comun::keycloak().await).await else {
        return;
    };
    let Some(url) = std::env::var("TEST_DATABASE_URL_MIGRACIONES").ok() else {
        return;
    };
    let registro = Registro::default();
    let _guardia = tracing::subscriber::set_default(tracing_subscriber::registry().with(registro.clone()));
    tracing::callsite::rebuild_interest_cache();
    let empresa = comun::crear_empresa(&app).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, marca, _) = pedir_como(
        &app,
        Some(comun::ADMIN),
        Method::POST,
        &format!("/v1/empresas/{empresa}/marcas"),
        Some(json!({"nombre": "Escuela", "nombre_corto": "ER", "color": "#c8102e"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{marca}");
    let marca = marca["id"].as_str().unwrap().to_owned();
    // 250 canales de la marca, cargados como dueño de las tablas en una sola sentencia.
    let dueno = plataforma::bd::conectar(&url, 2).await.unwrap();
    let mut tx = plataforma::bd::transaccion_de(&dueno, EmpresaId::desde(empresa.parse().unwrap()))
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo, marca_id)
         SELECT '{empresa}', 'facebook', 'Canal ' || n, 'masa-{empresa}-' || n, '{marca}' FROM generate_series(1, 250) n"
    )))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let consulta = crm_api::consulta_de_canales(&pool);
    let (e, m) = (
        EmpresaId::desde(empresa.parse().unwrap()),
        MarcaId::desde(marca.parse().unwrap()),
    );
    registro.tomar();
    let r = consulta.de_marca(e, m).await.unwrap();
    let sentencias = registro.tomar();
    assert_eq!(r.len(), TOPE_DE_CANALES);
    let lecturas = sentencias
        .iter()
        .filter(|s| s.to_uppercase().starts_with("SELECT ID"))
        .count();
    assert_eq!(lecturas, 1, "una sola lectura:\n{}", sentencias.join("\n"));
    assert!(
        viajes(&sentencias) <= 4,
        "{} viajes:\n{}",
        viajes(&sentencias),
        sentencias.join("\n")
    );
    let id = CanalId::desde(r[0].id.valor());
    registro.tomar();
    assert!(consulta.canal(e, id).await.unwrap().is_some());
    let sentencias = registro.tomar();
    let lecturas = sentencias
        .iter()
        .filter(|s| s.to_uppercase().starts_with("SELECT ID"))
        .count();
    assert_eq!(lecturas, 1, "una sola lectura:\n{}", sentencias.join("\n"));
    assert!(
        viajes(&sentencias) <= 4,
        "{} viajes:\n{}",
        viajes(&sentencias),
        sentencias.join("\n")
    );
}
