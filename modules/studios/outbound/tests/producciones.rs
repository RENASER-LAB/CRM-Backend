//! Escribir producciones en PostgreSQL: idempotencia por clave, cambio con versión, aislamiento por empresa y mínimo privilegio.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod comun_pg;

use comun_pg::{auditoria, empresa, marca, material, pool_migrado, produccion};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use studios_application::ports::outbound::{BuscarProduccion, Cambio, Creada, EscribirProducciones};
use uuid::Uuid;

use studios_outbound::EscrituraProduccionesPg;

#[tokio::test]
async fn repetir_la_clave_devuelve_la_misma_produccion_y_no_crea_otra() {
    // Aceptación: 041-R1
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let primera = repo
        .crear(&produccion(e, m, "clave-1", vec![mat]), &auditoria())
        .await
        .unwrap();
    let segunda = repo
        .crear(&produccion(e, m, "clave-1", vec![mat]), &auditoria())
        .await
        .unwrap();
    let (Creada::Nueva(id), Creada::Repetida { id: otra_vez, estado }) = (primera, segunda) else {
        panic!("{primera:?} {segunda:?}")
    };
    assert_eq!(id, otra_vez);
    assert_eq!(
        estado,
        studios_domain::Estado::Pendiente,
        "responde el estado real"
    );
    let filas: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones WHERE empresa_id = $1")
        .bind(e.valor())
        .fetch_one(&mut *transaccion_de(&pool, e).await.unwrap())
        .await
        .unwrap();
    assert_eq!(filas, 1);
}

/// Atajo para crear una marca justo después de la empresa.
trait ConMarca {
    async fn pipe_marca(self, pool: &sqlx::PgPool) -> (EmpresaId, kernel::MarcaId);
}
impl ConMarca for EmpresaId {
    async fn pipe_marca(self, pool: &sqlx::PgPool) -> (EmpresaId, kernel::MarcaId) {
        (self, marca(pool, self).await)
    }
}

#[tokio::test]
async fn cambiar_con_una_version_vieja_es_conflicto_y_no_escribe() {
    // Aceptación: 041-R10
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo
        .crear(&produccion(e, m, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    let mut p = repo.buscar(e, id).await.unwrap().unwrap();
    p.cancelar().unwrap();
    assert_eq!(
        repo.cambiar(&p, p.version(), None, &auditoria()).await.unwrap(),
        Cambio::Hecho
    );
    // La versión leída ya no es la guardada.
    assert_eq!(
        repo.cambiar(&p, p.version(), None, &auditoria()).await.unwrap(),
        Cambio::Conflicto
    );
    let guardada = repo.buscar(e, id).await.unwrap().unwrap();
    assert_eq!(guardada.estado().como_texto(), "cancelada");
    assert_eq!(guardada.version(), 2);
    let auditorias: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM studios.auditoria WHERE empresa_id = $1 AND entidad_id = $2",
    )
    .bind(e.valor())
    .bind(id)
    .fetch_one(&mut *transaccion_de(&pool, e).await.unwrap())
    .await
    .unwrap();
    assert_eq!(auditorias, 2, "pedir y cancelar dejan auditoría; el conflicto no");
}

#[tokio::test]
async fn otra_empresa_no_ve_ni_escribe_y_sin_empresa_fijada_no_hay_nada() {
    // Aceptación: 041-R14
    // Seguridad: aislamiento por empresa en la base
    let Some(pool) = pool_migrado().await else { return };
    let (a, ma) = empresa(&pool).await.pipe_marca(&pool).await;
    let b = empresa(&pool).await;
    let mat = material(&pool, a, ma).await;
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo
        .crear(&produccion(a, ma, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    assert!(
        repo.buscar(b, id).await.unwrap().is_none(),
        "otra empresa no la ve"
    );
    // Con la empresa B fijada, ni leer ni cambiar filas de A.
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let vistas: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(vistas, 0);
    let tocadas = sqlx::query("UPDATE studios.producciones SET estado = 'cancelada' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(tocadas, 0);
    let insertar = sqlx::query(
        "INSERT INTO studios.producciones (empresa_id, marca_id, solicitante_id, modo, formato, orden, duracion_ms, clave)
         VALUES ($1, $2, $3, 'reels', 'vertical', 'x', 30000, 'k')",
    )
    .bind(a.valor())
    .bind(ma.valor())
    .bind(comun_pg::PERSONA)
    .execute(&mut *tx)
    .await;
    assert!(insertar.is_err(), "no puede escribir filas de otra empresa");
    drop(tx);
    // Sin empresa fijada no se ve nada.
    let sin_fijar: i64 = sqlx::query_scalar("SELECT count(*) FROM studios.producciones")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_fijar, 0);
}

#[tokio::test]
async fn crm_app_no_puede_borrar_ni_cambiar_columnas_que_no_le_tocan() {
    // Seguridad: mínimo privilegio sobre studios.producciones
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let mat = material(&pool, e, m).await;
    let id = EscrituraProduccionesPg::nuevo(pool.clone())
        .crear(&produccion(e, m, "c", vec![mat]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let borrar = sqlx::query("DELETE FROM studios.producciones WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(borrar.is_err(), "crm_app no tiene DELETE");
    drop(tx);
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let orden = sqlx::query("UPDATE studios.producciones SET orden = 'otra' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(orden.is_err(), "la orden no se cambia después de pedirla");
    drop(tx);
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let audit = sqlx::query("UPDATE studios.auditoria SET accion = 'x' WHERE entidad_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(audit.is_err(), "la auditoría no se edita");
}

#[tokio::test]
async fn la_misma_clave_con_otro_pedido_o_de_otra_persona_no_devuelve_el_id_ajeno() {
    // Aceptación: 041-R1
    // Seguridad: quien repite una clave ajena o con otros datos no recibe el id de otra producción
    let Some(pool) = pool_migrado().await else { return };
    let (e, m) = empresa(&pool).await.pipe_marca(&pool).await;
    let otra_marca = marca(&pool, e).await;
    let (mat, mat_de_otra) = (material(&pool, e, m).await, material(&pool, e, otra_marca).await);
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let original = produccion(e, m, "clave-z", vec![mat]);
    assert!(matches!(
        repo.crear(&original, &auditoria()).await.unwrap(),
        Creada::Nueva(_)
    ));
    // La misma persona y la misma clave, pero de otra marca (con su propio material): otro pedido.
    let de_otra_marca = produccion(e, otra_marca, "clave-z", vec![mat_de_otra]);
    assert_eq!(
        repo.crear(&de_otra_marca, &auditoria()).await.unwrap(),
        Creada::Distinta
    );
    // Con otro texto de orden: otro pedido.
    let mut g = original.guardada().clone();
    g.datos.id = Uuid::now_v7();
    g.datos.orden = "Otra orden distinta".into();
    assert_eq!(
        repo.crear(&studios_domain::Produccion::restaurar(g), &auditoria())
            .await
            .unwrap(),
        Creada::Distinta
    );
    // Otra persona con la misma clave: es su propia producción, no la de la primera.
    let mut g = original.guardada().clone();
    g.datos.id = Uuid::now_v7();
    g.datos.solicitante = Uuid::from_u128(0xBEEF);
    assert!(matches!(
        repo.crear(&studios_domain::Produccion::restaurar(g), &auditoria())
            .await
            .unwrap(),
        Creada::Nueva(_)
    ));
}

#[tokio::test]
async fn el_sql_y_el_dominio_dicen_lo_mismo_de_cuando_un_pedido_es_el_mismo() {
    // Aceptación: 041-R1
    // La regla vive dos veces (Produccion::es_el_mismo_pedido y el SQL de crear): este recorrido las compara con los mismos casos.
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    let (a1, a2, b1) = (
        material(&pool, e, m1).await,
        material(&pool, e, m1).await,
        material(&pool, e, m2).await,
    );
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let original = produccion(e, m1, "clave-eq", vec![a1]);
    assert!(matches!(
        repo.crear(&original, &auditoria()).await.unwrap(),
        Creada::Nueva(_)
    ));
    type Modificar = fn(&mut studios_domain::ProduccionGuardada, [Uuid; 3], kernel::MarcaId);
    let casos: [(&str, Modificar); 9] = [
        ("igual", |_, _, _| {}),
        ("orden", |g, _, _| g.datos.orden = "Otra orden".into()),
        ("duración", |g, _, _| g.datos.duracion_ms = 45_000),
        ("presupuesto", |g, _, _| g.datos.presupuesto_tokens = Some(500)),
        ("modo", |g, _, _| g.datos.modo = studios_domain::Modo::Tiktok),
        ("formato", |g, _, _| {
            g.datos.formato = studios_domain::Formato::Horizontal
        }),
        ("marca", |g, ms, m2| {
            g.datos.marca = m2;
            g.datos.materiales = vec![ms[2]];
        }),
        ("más materiales", |g, ms, _| {
            let mut v = vec![ms[0], ms[1]];
            v.sort();
            g.datos.materiales = v;
        }),
        ("otros materiales", |g, ms, _| g.datos.materiales = vec![ms[1]]),
    ];
    for (nombre, cambio) in casos {
        let mut g = original.guardada().clone();
        g.datos.id = Uuid::now_v7();
        cambio(&mut g, [a1, a2, b1], m2);
        let otro = studios_domain::Produccion::restaurar(g);
        let esperado = original.es_el_mismo_pedido(&otro);
        let resultado = repo.crear(&otro, &auditoria()).await.unwrap();
        assert_eq!(
            matches!(resultado, Creada::Repetida { .. }),
            esperado,
            "{nombre}: {resultado:?}"
        );
        assert_eq!(
            matches!(resultado, Creada::Distinta),
            !esperado,
            "{nombre}: {resultado:?}"
        );
    }
}

#[tokio::test]
async fn la_base_impide_que_una_produccion_use_material_de_otra_marca() {
    // Aceptación: 041-R2
    // Seguridad: aislamiento entre marcas en la base, por las llaves compuestas de produccion_materiales
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    let (de_m1, de_m2) = (material(&pool, e, m1).await, material(&pool, e, m2).await);
    let repo = EscrituraProduccionesPg::nuevo(pool.clone());
    let id = repo
        .crear(&produccion(e, m1, "c-marcas", vec![de_m1]), &auditoria())
        .await
        .unwrap()
        .id()
        .unwrap();
    // Se intenta anotar el material de la marca 2 en una producción de la marca 1, con la marca de cualquiera de las dos.
    for marca_declarada in [m1, m2] {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let r = sqlx::query(
            "INSERT INTO studios.produccion_materiales (empresa_id, marca_id, produccion_id, material_id, orden)
             VALUES ($1, $2, $3, $4, 9)",
        )
        .bind(e.valor())
        .bind(marca_declarada.valor())
        .bind(id)
        .bind(de_m2)
        .execute(&mut *tx)
        .await;
        let codigo = r.err().and_then(|x| {
            x.as_database_error()
                .and_then(|d| d.code().map(|c| c.to_string()))
        });
        assert_eq!(
            codigo.as_deref(),
            Some("23503"),
            "llave foránea violada con la marca {marca_declarada}"
        );
    }
}
