//! Integración de las marcas contra PostgreSQL 18 de prueba (`scripts/bd-prueba.sh`): el adaptador de escritura y el de
//! lectura, las restricciones de la tabla y, sobre todo, el aislamiento por empresa (seguridad por fila, regla I-001).
//!
//! Necesitan `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas). Sin ellas se saltan,
//! salvo con `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que las hace fallar: así no pasan en silencio sin correr.
#![allow(clippy::unwrap_used, clippy::panic)]

use empresas_application::ports::outbound::{CargarMarca, ErrorGuardarMarca, GuardarMarca, LeerMarcas};
use empresas_domain::{CambiosMarca, EstadoMarca, NuevaMarca};
use empresas_outbound::{EscrituraMarcasPg, LecturaMarcasPg};
use kernel::{Autor, EmpresaId, Limite, MarcaId, Version};
use plataforma::bd;
use sqlx::PgPool;
use uuid::Uuid;

/// El pool de `crm_app` con las migraciones de empresas ya corridas por el dueño; `None` si no hay base y no se exige.
async fn pool() -> Option<PgPool> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin base de prueba: se salta la prueba de integración");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
    bd::migrar(
        &dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    dueno.close().await;
    Some(bd::conectar(&url, 5).await.unwrap())
}

/// Crea una empresa como lo hace la app (con `crm_app`) y devuelve su id. El slug no choca con otras pruebas en paralelo.
async fn empresa(pool: &PgPool) -> EmpresaId {
    let slug = format!("marcas-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(slug)
            .fetch_one(pool)
            .await
            .unwrap();
    EmpresaId::desde(id)
}

/// Quien hace los cambios en estas pruebas. Qué queda anotado lo prueba `apps/api/tests/auditoria_completa.rs`.
fn autor() -> Autor {
    Autor::sistema()
}

fn nueva(nombre: &str) -> NuevaMarca {
    NuevaMarca::validar(nombre, "Corto", "#C8102E", None, None).unwrap()
}

#[tokio::test]
async fn crear_ver_y_listar_devuelven_lo_guardado() {
    let Some(pool) = pool().await else { return };
    let (e, l) = (
        EscrituraMarcasPg::nuevo(pool.clone()),
        LecturaMarcasPg::nuevo(pool.clone()),
    );
    let a = empresa(&pool).await;
    let m = e.crear(&autor(), a, &nueva("Escuela Renaser")).await.unwrap();
    assert_eq!(
        (m.estado(), m.version(), m.color().como_texto(), m.empresa()),
        (EstadoMarca::Activa, Version(1), "#c8102e", a)
    );
    let vista = l.ver(a, m.id()).await.unwrap().unwrap();
    assert_eq!(
        (vista.nombre.as_str(), vista.estado),
        ("Escuela Renaser", "activa")
    );
    assert_eq!(e.por_id(a, m.id()).await.unwrap().unwrap(), m);
    e.crear(&autor(), a, &nueva("Kelin")).await.unwrap();
    let lista = l.listar(a, None, None, Limite::desde(Some(10))).await.unwrap();
    assert_eq!(lista.len(), 2);
    assert!(lista[0].id < lista[1].id, "ordenadas por id");
    // Con un tope de 1 vienen 2: la de más indica que hay otra página, y el cursor sigue desde la primera.
    let p1 = l.listar(a, None, None, Limite::desde(Some(1))).await.unwrap();
    assert_eq!(p1.len(), 2);
    let p2 = l
        .listar(a, None, Some(p1[0].id), Limite::desde(Some(1)))
        .await
        .unwrap();
    assert_eq!((p2.len(), p2[0].id), (1, lista[1].id));
}

#[tokio::test]
async fn el_nombre_no_se_repite_en_la_empresa_pero_si_en_otra() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    e.crear(&autor(), a, &nueva("Kelin")).await.unwrap();
    assert_eq!(
        e.crear(&autor(), a, &nueva("Kelin")).await.unwrap_err(),
        ErrorGuardarMarca::NombreRepetido
    );
    e.crear(&autor(), b, &nueva("Kelin")).await.unwrap();
}

#[tokio::test]
async fn crear_en_una_empresa_que_no_existe_se_rechaza() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool);
    let fantasma = EmpresaId::desde(Uuid::new_v4());
    assert_eq!(
        e.crear(&autor(), fantasma, &nueva("Kelin")).await.unwrap_err(),
        ErrorGuardarMarca::EmpresaNoExiste
    );
}

#[tokio::test]
async fn editar_exige_la_version_y_distingue_conflicto_de_no_existe() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let a = empresa(&pool).await;
    let m = e.crear(&autor(), a, &nueva("Kelin")).await.unwrap();
    e.crear(&autor(), a, &nueva("Paraíso")).await.unwrap();
    let color = CambiosMarca::validar(None, None, Some("#00FF00"), None, None).unwrap();
    let editada = e.editar(&autor(), a, m.id(), &color, Version(1)).await.unwrap();
    assert_eq!(
        (
            editada.color().como_texto(),
            editada.version(),
            editada.nombre().como_texto()
        ),
        ("#00ff00", Version(2), "Kelin")
    );
    assert_eq!(
        e.editar(&autor(), a, m.id(), &color, Version(1))
            .await
            .unwrap_err(),
        ErrorGuardarMarca::ConflictoVersion
    );
    let inexistente = MarcaId::desde(Uuid::new_v4());
    assert_eq!(
        e.editar(&autor(), a, inexistente, &color, Version(1))
            .await
            .unwrap_err(),
        ErrorGuardarMarca::NoExiste
    );
    let nombre = CambiosMarca::validar(Some("Paraíso"), None, None, None, None).unwrap();
    assert_eq!(
        e.editar(&autor(), a, m.id(), &nombre, Version(2))
            .await
            .unwrap_err(),
        ErrorGuardarMarca::NombreRepetido
    );
}

#[tokio::test]
async fn cambiar_estado_es_idempotente_y_sube_la_version_una_sola_vez() {
    let Some(pool) = pool().await else { return };
    let (e, l) = (
        EscrituraMarcasPg::nuevo(pool.clone()),
        LecturaMarcasPg::nuevo(pool.clone()),
    );
    let a = empresa(&pool).await;
    let m = e.crear(&autor(), a, &nueva("Kelin")).await.unwrap();
    let a1 = e
        .cambiar_estado(&autor(), a, m.id(), EstadoMarca::Archivada)
        .await
        .unwrap();
    let a2 = e
        .cambiar_estado(&autor(), a, m.id(), EstadoMarca::Archivada)
        .await
        .unwrap();
    assert_eq!(
        (a1.estado(), a1.version(), a2.version()),
        (EstadoMarca::Archivada, Version(2), Version(2))
    );
    let v = e
        .cambiar_estado(&autor(), a, m.id(), EstadoMarca::Activa)
        .await
        .unwrap();
    assert_eq!((v.estado(), v.version()), (EstadoMarca::Activa, Version(3)));
    assert_eq!(
        e.cambiar_estado(
            &autor(),
            a,
            MarcaId::desde(Uuid::new_v4()),
            EstadoMarca::Archivada
        )
        .await
        .unwrap_err(),
        ErrorGuardarMarca::NoExiste
    );
    // El filtro por estado separa activas de archivadas.
    e.cambiar_estado(&autor(), a, m.id(), EstadoMarca::Archivada)
        .await
        .unwrap();
    let activas = l
        .listar(a, Some(EstadoMarca::Activa), None, Limite::desde(None))
        .await
        .unwrap();
    let archivadas = l
        .listar(a, Some(EstadoMarca::Archivada), None, Limite::desde(None))
        .await
        .unwrap();
    assert_eq!((activas.len(), archivadas.len()), (0, 1));
}

/// Aislamiento por empresa (regla I-001): lo que una empresa guarda, otra no lo ve ni lo toca, por ningún camino del
/// adaptador. Esta prueba tiene que fallar si se rompe la política `por_empresa` de la migración.
#[tokio::test]
async fn una_empresa_no_ve_ni_toca_las_marcas_de_otra() {
    let Some(pool) = pool().await else { return };
    let (e, l) = (
        EscrituraMarcasPg::nuevo(pool.clone()),
        LecturaMarcasPg::nuevo(pool.clone()),
    );
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let de_a = e.crear(&autor(), a, &nueva("Solo de A")).await.unwrap();
    e.crear(&autor(), b, &nueva("Solo de B")).await.unwrap();

    // Lectura: B no ve la marca de A, ni por id ni en su lista.
    assert_eq!(l.ver(b, de_a.id()).await.unwrap(), None);
    assert_eq!(e.por_id(b, de_a.id()).await.unwrap(), None);
    let lista_b = l.listar(b, None, None, Limite::desde(None)).await.unwrap();
    assert!(lista_b.iter().all(|v| v.nombre == "Solo de B"), "{lista_b:?}");
    assert_eq!(lista_b.len(), 1);
    // Escritura: B no edita ni cambia el estado de la marca de A (para B no existe).
    let c = CambiosMarca::validar(Some("Robada"), None, None, None, None).unwrap();
    assert_eq!(
        e.editar(&autor(), b, de_a.id(), &c, Version(1))
            .await
            .unwrap_err(),
        ErrorGuardarMarca::NoExiste
    );
    assert_eq!(
        e.cambiar_estado(&autor(), b, de_a.id(), EstadoMarca::Archivada)
            .await
            .unwrap_err(),
        ErrorGuardarMarca::NoExiste
    );
    // La de A quedó intacta.
    let intacta = l.ver(a, de_a.id()).await.unwrap().unwrap();
    assert_eq!(
        (intacta.nombre.as_str(), intacta.estado, intacta.version),
        ("Solo de A", "activa", Version(1))
    );
}

/// La política es la última barrera: aunque una sentencia se olvide del `WHERE empresa_id`, con la empresa B fijada solo
/// se ven y se tocan las marcas de B. Es la prueba que se rompe si se rompe la política `por_empresa` (regla I-001): las
/// de arriba también filtran por `empresa_id` en el SQL y por eso no la detectarían.
#[tokio::test]
async fn la_politica_filtra_aunque_el_sql_no_filtre() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    e.crear(&autor(), a, &nueva("Solo de A")).await.unwrap();
    let de_b = e.crear(&autor(), b, &nueva("Solo de B")).await.unwrap();
    let mut tx = bd::transaccion_de(&pool, b).await.unwrap();
    let vistas: Vec<Uuid> = sqlx::query_scalar("SELECT empresa_id FROM empresas.marcas")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(vistas, vec![b.valor()], "con B fijada, solo se ve lo de B");
    let tocadas = sqlx::query("UPDATE empresas.marcas SET nombre_corto = 'Tocada'")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(tocadas, 1, "un UPDATE sin WHERE solo toca lo de B");
    tx.rollback().await.unwrap();
    // Y la marca de B quedó como estaba.
    assert_eq!(
        e.por_id(b, de_b.id())
            .await
            .unwrap()
            .unwrap()
            .nombre_corto()
            .como_texto(),
        "Corto"
    );
}

/// Lo que la política `por_empresa` decide por sí sola, sin pasar por el adaptador: sin empresa fijada no hay filas, y
/// con una fijada no se puede escribir una fila de otra.
#[tokio::test]
async fn la_base_niega_sin_empresa_fijada_y_al_escribir_en_otra() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    e.crear(&autor(), a, &nueva("Solo de A")).await.unwrap();
    // Sin app.empresa_id, ni siquiera la propia se ve.
    let sin_empresa: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.marcas")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_empresa, 0, "sin empresa fijada no se ve ninguna marca");
    // Con la empresa B fijada, escribir una fila de A lo rechaza la política (WITH CHECK).
    let mut tx = bd::transaccion_de(&pool, b).await.unwrap();
    let r = sqlx::query("INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, 'Intrusa', 'I', '#000000')")
        .bind(a.valor())
        .execute(&mut *tx)
        .await;
    let msg = r.unwrap_err().to_string();
    assert!(msg.contains("row-level security"), "{msg}");
}

/// Las reglas de la tabla valen aunque el código se las salte: color, estado y largos, y que `crm_app` no puede borrar.
#[tokio::test]
async fn la_tabla_rechaza_datos_malos_y_el_borrado() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let a = empresa(&pool).await;
    let m = e.crear(&autor(), a, &nueva("Kelin")).await.unwrap();
    let malos: [(&str, &str); 5] = [
        ("UPDATE empresas.marcas SET color = $1 WHERE id = $2", "rojo"),
        ("UPDATE empresas.marcas SET color = $1 WHERE id = $2", "#C8102E"),
        ("UPDATE empresas.marcas SET estado = $1 WHERE id = $2", "borrada"),
        ("UPDATE empresas.marcas SET nombre = $1 WHERE id = $2", "x"),
        ("UPDATE empresas.marcas SET nombre_corto = $1 WHERE id = $2", ""),
    ];
    for (sql, valor) in malos {
        let mut tx = bd::transaccion_de(&pool, a).await.unwrap();
        let r = sqlx::query(sql)
            .bind(valor)
            .bind(m.id().valor())
            .execute(&mut *tx)
            .await;
        assert!(r.is_err(), "{sql} con {valor:?} debería rechazarse");
    }
    let mut tx = bd::transaccion_de(&pool, a).await.unwrap();
    let r = sqlx::query("DELETE FROM empresas.marcas WHERE id = $1")
        .bind(m.id().valor())
        .execute(&mut *tx)
        .await;
    let msg = r.unwrap_err().to_string();
    assert!(msg.contains("permission denied"), "{msg}");
}

#[tokio::test]
async fn el_hashtag_se_guarda_se_cambia_se_quita_y_la_base_rechaza_uno_malo() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let a = empresa(&pool).await;
    let con = NuevaMarca::validar("Escuela", "Escuela", "#C8102E", Some("EscuelaRenaser"), None).unwrap();
    let m = e.crear(&autor(), a, &con).await.unwrap();
    assert_eq!(m.hashtag().map(|h| h.como_texto()), Some("#EscuelaRenaser"));
    // Editar otro campo no toca el hashtag.
    let color = CambiosMarca::validar(None, None, Some("#00FF00"), None, None).unwrap();
    let m = e.editar(&autor(), a, m.id(), &color, Version(1)).await.unwrap();
    assert_eq!(m.hashtag().map(|h| h.como_texto()), Some("#EscuelaRenaser"));
    let cambiar = CambiosMarca::validar(None, None, None, Some(Some("#Renaser")), None).unwrap();
    let m = e.editar(&autor(), a, m.id(), &cambiar, Version(2)).await.unwrap();
    assert_eq!(m.hashtag().map(|h| h.como_texto()), Some("#Renaser"));
    let quitar = CambiosMarca::validar(None, None, None, Some(None), None).unwrap();
    let m = e.editar(&autor(), a, m.id(), &quitar, Version(3)).await.unwrap();
    assert!(m.hashtag().is_none());
    // La restricción de la base frena una forma inválida aunque el dominio no pase (defensa en profundidad).
    let mut tx = plataforma::bd::transaccion_de(&pool, a).await.unwrap();
    let malo = sqlx::query("UPDATE empresas.marcas SET hashtag = 'sin numeral' WHERE id = $1")
        .bind(m.id().valor())
        .execute(&mut *tx)
        .await;
    assert!(malo.is_err(), "la base aceptó un hashtag sin #");
}

#[tokio::test]
async fn la_plantilla_de_render_se_guarda_se_cambia_se_quita_y_la_base_rechaza_una_mala() {
    let Some(pool) = pool().await else { return };
    let e = EscrituraMarcasPg::nuevo(pool.clone());
    let a = empresa(&pool).await;
    let con = NuevaMarca::validar("Escuela", "Escuela", "#C8102E", None, Some("escuela_renaser")).unwrap();
    let m = e.crear(&autor(), a, &con).await.unwrap();
    assert_eq!(
        m.plantilla_render().map(|p| p.como_texto()),
        Some("escuela_renaser")
    );
    // Sin plantilla desde el inicio: queda en NULL.
    let sin = e.crear(&autor(), a, &nueva("Sin plantilla")).await.unwrap();
    assert!(sin.plantilla_render().is_none());
    // Editar otro campo no la toca (ni el hashtag, que va en su propio parámetro).
    let color = CambiosMarca::validar(None, None, Some("#00FF00"), None, None).unwrap();
    let m = e.editar(&autor(), a, m.id(), &color, Version(1)).await.unwrap();
    assert_eq!(
        m.plantilla_render().map(|p| p.como_texto()),
        Some("escuela_renaser")
    );
    let cambiar = CambiosMarca::validar(None, None, None, None, Some(Some("renaser_consulting"))).unwrap();
    let m = e.editar(&autor(), a, m.id(), &cambiar, Version(2)).await.unwrap();
    assert_eq!(
        m.plantilla_render().map(|p| p.como_texto()),
        Some("renaser_consulting")
    );
    // La leen también las consultas (la vista que usa la API pública).
    let vista = LecturaMarcasPg::nuevo(pool.clone())
        .ver(a, m.id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vista.plantilla_render.as_deref(), Some("renaser_consulting"));
    let quitar = CambiosMarca::validar(None, None, None, None, Some(None)).unwrap();
    let m = e.editar(&autor(), a, m.id(), &quitar, Version(3)).await.unwrap();
    assert!(m.plantilla_render().is_none());
    // La restricción de la base frena una forma inválida aunque el dominio no pase (defensa en profundidad).
    for mala in ["Con Espacio", "A", "MAYUSCULAS", "con-guion"] {
        let mut tx = plataforma::bd::transaccion_de(&pool, a).await.unwrap();
        let r = sqlx::query("UPDATE empresas.marcas SET plantilla_render = $2 WHERE id = $1")
            .bind(m.id().valor())
            .bind(mala)
            .execute(&mut *tx)
            .await;
        assert!(r.is_err(), "la base aceptó la plantilla {mala:?}");
    }
}
