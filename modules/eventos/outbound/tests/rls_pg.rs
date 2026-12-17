//! Seguridad por fila de las siete tablas de eventos: una empresa no ve ni escribe lo de otra, y sin empresa fijada no se ve nada.
//! Cada tabla se prueba por separado y su mensaje dice cuál falló. Para demostrar que la prueba puede fallar se desactiva la
//! política de una tabla a propósito (`ALTER TABLE … DISABLE ROW LEVEL SECURITY`) y se ve caer su aserción; la evidencia va en la
//! entrega. Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use eventos_application::{CargarRecordatorio, GuardarEspera, GuardarRecordatorio};
use plataforma::bd;
use sqlx::AssertSqlSafe;

/// Las tablas con seguridad por fila, el cambio que una empresa ajena intentaría y una sentencia que intenta escribir en ellas con
/// la empresa `{a}` (ajena para quien escribe). La seguridad por fila rechaza antes que cualquier restricción, así que bastan las
/// columnas que cada tabla exige.
const TABLAS: [(&str, &str, &str); 7] = [
    (
        "eventos",
        "UPDATE eventos.eventos SET dirige = 'robado'",
        "INSERT INTO eventos.eventos (empresa_id, producto_id, porcentaje_separacion) VALUES ('{a}', gen_random_uuid(), 50)",
    ),
    (
        "fechas_evento",
        "UPDATE eventos.fechas_evento SET lugar = 'robado'",
        "INSERT INTO eventos.fechas_evento (empresa_id, producto_id, inicia_en, modalidad) VALUES ('{a}', gen_random_uuid(), now(), 'presencial')",
    ),
    (
        "inscripciones",
        "UPDATE eventos.inscripciones SET estado = 'cancelada'",
        "INSERT INTO eventos.inscripciones (empresa_id, fecha_evento_id, contacto_id, codigo, estado, acompanantes, registrada_en) VALUES ('{a}', gen_random_uuid(), gen_random_uuid(), 'X-0001', 'registrada', 0, now())",
    ),
    (
        "lista_espera",
        "UPDATE eventos.lista_espera SET ofrecido_en = now(), ofrecido_hasta = now() + interval '1 hour'",
        "INSERT INTO eventos.lista_espera (empresa_id, fecha_evento_id, contacto_id, desde) VALUES ('{a}', gen_random_uuid(), gen_random_uuid(), now())",
    ),
    (
        "recordatorios",
        "UPDATE eventos.recordatorios SET estado = 'cancelado'",
        "INSERT INTO eventos.recordatorios (empresa_id, fecha_evento_id, momento, programado_para, estado) VALUES ('{a}', gen_random_uuid(), 'x', now(), 'programado')",
    ),
    (
        "recordatorio_envios",
        "SELECT 1 FROM eventos.recordatorio_envios",
        "INSERT INTO eventos.recordatorio_envios (empresa_id, recordatorio_id, inscripcion_id) VALUES ('{a}', gen_random_uuid(), gen_random_uuid())",
    ),
    (
        "auditoria",
        "SELECT 1 FROM eventos.auditoria",
        "INSERT INTO eventos.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ('{a}', 'sistema', 'x', 'x', 'hecho')",
    ),
];

/// Una empresa con una fila en cada tabla de eventos, hechas con los adaptadores reales.
async fn con_datos(b: &Bases) -> Entorno {
    let e = entorno(b, 3).await;
    let ev = crear_evento(b, &e, "Taller", 0, Some(1)).await;
    let w = escritura(b);
    let h = eventos_application::GuardarInscripcion::inscribir(
        &w,
        e.empresa,
        &autor(),
        &pedida(&ev, e.contactos[0], 0, true),
    )
    .await
    .unwrap();
    GuardarEspera::anotar(&w, e.empresa, &autor(), ev.fecha, e.contactos[1], hora(1))
        .await
        .unwrap();
    let recordatorio = CargarRecordatorio::de_fecha(&w, e.empresa, ev.fecha)
        .await
        .unwrap()[0]
        .id;
    GuardarRecordatorio::registrar_envio(&w, e.empresa, &autor(), recordatorio, h.id, None)
        .await
        .unwrap();
    e
}

/// Cuántas filas ve una sentencia de conteo dentro de la empresa dada.
async fn contar_como(b: &Bases, empresa: kernel::EmpresaId, sql: &str) -> i64 {
    let mut tx = bd::transaccion_de(&b.app, empresa).await.unwrap();
    sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn ninguna_tabla_de_eventos_deja_ver_ni_escribir_lo_de_otra_empresa() {
    // Seguridad: aislamiento por empresa de las siete tablas de eventos, RLS
    // Aceptación: 020-E11
    let Some(b) = bases().await else { return };
    let (a, otra) = (con_datos(&b).await, entorno(&b, 1).await);
    for (tabla, cambio, escribir) in TABLAS {
        // 1. La dueña de los datos los ve: la prueba no pasa por una tabla vacía.
        let propias = contar_como(&b, a.empresa, &format!("SELECT count(*) FROM eventos.{tabla}")).await;
        assert!(
            propias > 0,
            "{tabla}: la empresa dueña no ve sus propias filas ({propias})"
        );
        // 2. Otra empresa no ve ninguna de esas filas.
        let sql = format!(
            "SELECT count(*) FROM eventos.{tabla} WHERE empresa_id = '{}'",
            a.empresa.valor()
        );
        let ajenas = contar_como(&b, otra.empresa, &sql).await;
        assert_eq!(ajenas, 0, "{tabla}: otra empresa ve {ajenas} filas ajenas");
        // 3. No puede cambiarlas: la sentencia no toca ninguna fila.
        let mut tx = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
        let sql = format!("{cambio} WHERE empresa_id = '{}'", a.empresa.valor());
        let tocadas = sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await
            .map(|r| r.rows_affected())
            .unwrap_or(0);
        assert_eq!(tocadas, 0, "{tabla}: otra empresa cambió {tocadas} filas ajenas");
        drop(tx);
        // 4. No puede escribir con el id de la ajena.
        let mut tx = bd::transaccion_de(&b.app, otra.empresa).await.unwrap();
        let sentencia = escribir.replace("{a}", &a.empresa.valor().to_string());
        let r = sqlx::query(AssertSqlSafe(sentencia)).execute(&mut *tx).await;
        let rechazada =
            matches!(&r, Err(sqlx::Error::Database(d)) if d.message().contains("row-level security"));
        assert!(
            rechazada,
            "{tabla}: la base dejó escribir con otra empresa o falló por otra razón: {r:?}"
        );
        drop(tx);
        // 5. Sin empresa fijada no se ve nada.
        let sin_empresa: i64 =
            sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM eventos.{tabla}")))
                .fetch_one(&b.app)
                .await
                .unwrap();
        assert_eq!(
            sin_empresa, 0,
            "{tabla}: sin empresa fijada se ven {sin_empresa} filas"
        );
    }
}

#[tokio::test]
async fn crm_app_no_borra_ni_cambia_lo_que_no_le_toca() {
    // Seguridad: mínimo privilegio. crm_app no borra (borrar es desactivar) y solo actualiza las columnas que el flujo cambia.
    let Some(b) = bases().await else { return };
    let a = con_datos(&b).await;
    let mut tx = bd::transaccion_de(&b.app, a.empresa).await.unwrap();
    for sentencia in [
        "DELETE FROM eventos.inscripciones",
        "DELETE FROM eventos.lista_espera",
        "DELETE FROM eventos.recordatorios",
        "UPDATE eventos.inscripciones SET codigo = 'X-9999'",
        "UPDATE eventos.inscripciones SET contacto_id = gen_random_uuid()",
        "UPDATE eventos.fechas_evento SET producto_id = gen_random_uuid()",
        "UPDATE eventos.auditoria SET accion = 'borrada'",
        "DELETE FROM eventos.auditoria",
        "TRUNCATE eventos.recordatorio_envios",
    ] {
        let r = sqlx::query(AssertSqlSafe(sentencia.to_owned()))
            .execute(&mut *tx)
            .await;
        assert!(r.is_err(), "crm_app pudo ejecutar: {sentencia}");
        tx = bd::transaccion_de(&b.app, a.empresa).await.unwrap();
    }
}
