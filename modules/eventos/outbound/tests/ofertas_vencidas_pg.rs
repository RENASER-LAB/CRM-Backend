//! El buscador del trabajo que vence ofertas (020-E12) en PostgreSQL 18: encuentra en todas las empresas las fechas con una
//! oferta vencida sin atender, deja de verlas en cuanto se ofrece de nuevo, y su permiso (`app.trabajador = 'eventos'`) solo
//! deja VER la lista de espera: no escribe en ella, no ve las demás tablas y otro trabajador no la ve. Para demostrar que estas
//! pruebas pueden fallar se rompe a propósito la política `del_trabajador_ver` de la migración 0003 (la evidencia va en la
//! entrega). Necesitan `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use eventos_application::{BuscarOfertasVencidas, FechaConOfertaVencida, GuardarEspera};
use eventos_outbound::OfertasVencidasPg;
use kernel::EmpresaId;
use plataforma::bd;
use sqlx::{AssertSqlSafe, PgPool};

/// Una empresa con un evento de 1 cupo libre, 3 personas esperando y el cupo ofrecido a la primera a `hora(10)` (vence a
/// `hora(22)`).
async fn con_oferta(b: &Bases) -> (Entorno, FechaConOfertaVencida) {
    let e = entorno(b, 4).await;
    let ev = con_un_cupo_libre(b, &e).await;
    escritura(b)
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(10))
        .await
        .unwrap()
        .unwrap();
    let candidata = FechaConOfertaVencida {
        empresa: e.empresa,
        fecha: ev.fecha,
    };
    (e, candidata)
}

/// Lo que el buscador encuentra a esa hora, solo de esas empresas (otras pruebas corren en la misma base a la vez).
async fn encontradas(b: &Bases, ahora: i64, empresas: &[EmpresaId]) -> Vec<FechaConOfertaVencida> {
    OfertasVencidasPg::nuevo(b.app.clone())
        .fechas_con_ofertas_vencidas(hora(ahora), u16::MAX)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| empresas.contains(&c.empresa))
        .collect()
}

#[tokio::test]
async fn encuentra_las_fechas_con_oferta_vencida_de_todas_las_empresas_y_olvida_las_ya_atendidas() {
    // Aceptación: 020-E12
    let Some(b) = bases().await else { return };
    let (a, fecha_a) = con_oferta(&b).await;
    let (o, fecha_o) = con_oferta(&b).await;
    let empresas = [a.empresa, o.empresa];
    assert!(
        encontradas(&b, 21, &empresas).await.is_empty(),
        "todavía vigentes"
    );
    let mut las_dos = encontradas(&b, 22, &empresas).await;
    las_dos.sort_by_key(|c| c.empresa.valor());
    let mut esperadas = vec![fecha_a, fecha_o];
    esperadas.sort_by_key(|c| c.empresa.valor());
    assert_eq!(
        las_dos, esperadas,
        "a las 12 horas justas ya vencieron, en las dos empresas"
    );
    // Se atiende la de la primera empresa (oferta nueva): deja de aparecer; la otra sigue.
    escritura(&b)
        .ofrecer_siguiente(a.empresa, &autor(), fecha_a.fecha, hora(23))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(encontradas(&b, 23, &empresas).await, vec![fecha_o]);
}

/// Corre `sql` en una transacción de `crm_app` con `app.trabajador` fijado a `trabajador` (o sin fijar) y devuelve cuántas filas
/// de la lista de espera de esas empresas ve.
async fn visibles(pool: &PgPool, trabajador: Option<&str>, empresas: &[EmpresaId]) -> i64 {
    let mut tx = pool.begin().await.unwrap();
    if let Some(t) = trabajador {
        sqlx::query("SELECT set_config('app.trabajador', $1, true)")
            .bind(t)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let ids: Vec<uuid::Uuid> = empresas.iter().map(|e| e.valor()).collect();
    sqlx::query_scalar("SELECT COUNT(*) FROM eventos.lista_espera WHERE empresa_id = ANY($1)")
        .bind(ids)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn solo_el_trabajador_de_eventos_ve_la_lista_de_todas_las_empresas() {
    // Seguridad: aislamiento entre empresas del trabajador de ofertas (020-E12)
    let Some(b) = bases().await else { return };
    let (a, _) = con_oferta(&b).await;
    let (o, _) = con_oferta(&b).await;
    let empresas = [a.empresa, o.empresa];
    assert_eq!(
        visibles(&b.app, Some("eventos"), &empresas).await,
        6,
        "3 por empresa"
    );
    assert_eq!(
        visibles(&b.app, None, &empresas).await,
        0,
        "sin empresa ni trabajador, nada"
    );
    assert_eq!(
        visibles(&b.app, Some("ia"), &empresas).await,
        0,
        "otro trabajador no la ve"
    );
    assert_eq!(visibles(&b.app, Some(""), &empresas).await, 0);
    // Con la empresa fijada (lo que usa ofrecer) solo se ve la propia.
    let mut tx = bd::transaccion_de(&b.app, a.empresa).await.unwrap();
    let propias: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM eventos.lista_espera")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(propias, 3);
}

#[tokio::test]
async fn el_trabajador_no_puede_escribir_la_lista_ni_ver_otras_tablas() {
    // Seguridad: el permiso del trabajador de ofertas es solo de lectura y solo de la lista de espera (020-E12)
    let Some(b) = bases().await else { return };
    let (a, candidata) = con_oferta(&b).await;
    let trabajador = |sql: String| {
        let pool = b.app.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("SELECT set_config('app.trabajador', 'eventos', true)")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query(AssertSqlSafe(sql)).execute(&mut *tx).await
        }
    };
    let cambio = trabajador(format!(
        "UPDATE eventos.lista_espera SET ofrecido_en = NULL, ofrecido_hasta = NULL WHERE empresa_id = '{}'",
        a.empresa.valor()
    ))
    .await
    .unwrap();
    assert_eq!(cambio.rows_affected(), 0, "no actualiza ninguna oferta");
    let alta = trabajador(format!(
        "INSERT INTO eventos.lista_espera (empresa_id, fecha_evento_id, contacto_id, desde) VALUES ('{}', '{}', '{}', now())",
        a.empresa.valor(),
        candidata.fecha.valor(),
        a.contactos[0].valor()
    ))
    .await;
    assert!(alta.is_err(), "no inserta en la lista");
    for tabla in [
        "inscripciones",
        "fechas_evento",
        "eventos",
        "recordatorios",
        "auditoria",
    ] {
        let mut tx = b.app.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.trabajador', 'eventos', true)")
            .execute(&mut *tx)
            .await
            .unwrap();
        let n: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM eventos.{tabla} WHERE empresa_id = '{}'",
            a.empresa.valor()
        )))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(n, 0, "el trabajador no ve eventos.{tabla}");
    }
}

/// Reproduce #72 con páginas de una fecha. Dos ofertas vencen a la vez y la primera sigue pendiente entre pasadas.
#[tokio::test]
async fn el_buscador_avanza_aunque_la_primera_fecha_siga_pendiente() {
    // Aceptación: 020-E12
    let Some(b) = bases().await else { return };
    let (_, a) = con_oferta(&b).await;
    let (_, otra) = con_oferta(&b).await;
    let buscador = OfertasVencidasPg::nuevo(b.app.clone());
    let pendientes = encontradas(&b, 22, &[a.empresa, otra.empresa]).await;
    assert_eq!(pendientes.len(), 2);
    let total = buscador
        .fechas_con_ofertas_vencidas(hora(22), u16::MAX)
        .await
        .unwrap()
        .len();
    let mut vistas = Vec::new();
    // Otras pruebas pueden crear y atender fechas mientras recorremos el lote.
    let copia = buscador.clone();
    for turno in 0..(2 * total + 10) {
        // Las copias del mismo trabajador comparten la posición. Un lote de cero no debe borrarla.
        let lector = if turno % 2 == 0 { &buscador } else { &copia };
        assert!(
            lector
                .fechas_con_ofertas_vencidas(hora(22), 0)
                .await
                .unwrap()
                .is_empty()
        );
        let pagina = lector.fechas_con_ofertas_vencidas(hora(22), 1).await.unwrap();
        assert!(pagina.len() <= 1);
        if let Some(f) = pagina.first().filter(|f| pendientes.contains(f)) {
            vistas.push(*f);
        }
        if vistas.len() == 3 {
            break;
        }
    }
    assert_eq!(vistas.len(), 3, "el recorrido debe reiniciarse");
    assert_ne!(
        vistas[0], vistas[1],
        "el primer lote no puede bloquear el segundo"
    );
    assert_eq!(vistas[0], vistas[2]);
}
