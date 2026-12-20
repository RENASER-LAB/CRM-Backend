//! Los documentos y la búsqueda por similitud contra PostgreSQL 18 con pgvector (spec 025): la migración 0006 (que exige la
//! extensión y falla clara sin ella), subir con idempotencia y tope, roles, la cola del trabajador con su arriendo, la
//! búsqueda con su filtro de empresa, marca, rol, modelo y estado dentro de la consulta, y la seguridad por fila y los
//! privilegios de `crm_app`.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

#[path = "../../../../platform/tests/apoyo/base_aparte.rs"]
mod base_aparte;
mod comun;

#[path = "../../tests/apoyo/vectores.rs"]
mod vectores;
use vectores::vector_de;

use comun::{empresa, es_codigo, marca, pool_migrado};
use ia_api::FragmentoSimilar;
use ia_application::{
    ArriendoVectores, BuscarSimilares, ColaDeEmbeddings, FiltroSimilitud, GuardarDocumento,
    GuardarRolesDocumento, LeerDocumentos, ResultadoSubida,
};
use ia_domain::{
    DatosDocumento, DocumentoId, Embedding, EstadoDocumento, MAX_DOCUMENTOS_EMPRESA, MotivoFalloDocumento,
    NuevoDocumento, RolesDocumento, como_fuente,
};
use ia_outbound::DocumentosPg;
use kernel::{Autor, EmpresaId, MarcaId, RolId};
use plataforma::bd::{self, transaccion_de};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use time::OffsetDateTime;
use uuid::Uuid;

const MODELO: &str = "text-embedding-3-small";

/// Dos roles de verdad en la empresa (`usuarios.roles`, que crm_app puede crear): la clave foránea de `documento_roles` exige
/// que el rol sea de la misma empresa.
async fn roles_de(pool: &PgPool, empresa: EmpresaId) -> (RolId, RolId) {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let mut ids = Vec::new();
    for nombre in ["Marketing de prueba", "Atención de prueba"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO usuarios.roles (empresa_id, nombre) VALUES ($1, $2) RETURNING id",
        )
        .bind(empresa.valor())
        .bind(nombre)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(RolId::desde(id));
    }
    tx.commit().await.unwrap();
    (ids[0], ids[1])
}

/// Valida los datos de prueba con las mismas reglas que usa el comando de subida.
fn nuevo(origen: &str, texto: &str, marca: Option<MarcaId>) -> NuevoDocumento {
    NuevoDocumento::validar(DatosDocumento {
        titulo: format!("Guía {origen}"),
        origen: origen.into(),
        tema: None,
        marca,
        texto: texto.into(),
    })
    .unwrap()
}

/// Ordena los destinatarios de la prueba con el tipo del dominio antes de guardarlos.
fn roles(r: &[RolId]) -> RolesDocumento {
    RolesDocumento::nuevos(r.to_vec()).unwrap()
}

/// Prepara la reserva del documento de esta prueba sin tomar pendientes de otras empresas de la cola global.
async fn reservar(pool: &PgPool, empresa: EmpresaId, id: DocumentoId) -> ArriendoVectores {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let (version, vence) = sqlx::query_as(
        "UPDATE ia.documentos SET siguiente_intento_en = now() + interval '2 minutes'
         WHERE id = $1 AND estado = 'procesando' RETURNING xmin::text::bigint, siguiente_intento_en",
    )
    .bind(id.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ArriendoVectores { version, vence }
}

/// Sube el documento y lo deja `listo` con los vectores del modelo `modelo`, como lo haría el trabajador.
async fn listo(
    pool: &PgPool,
    empresa: EmpresaId,
    origen: &str,
    texto: &str,
    marca: Option<MarcaId>,
    para: &[RolId],
    modelo: &str,
) -> DocumentoId {
    let d = DocumentosPg::nuevo(pool.clone());
    let id = creado(
        d.subir(
            empresa,
            &nuevo(origen, texto, marca),
            &roles(para),
            &Autor::sistema(),
        )
        .await
        .unwrap(),
    );
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let fragmentos: Vec<(i32, String)> = sqlx::query_as(
        "SELECT orden, texto FROM ia.documento_fragmentos WHERE empresa_id = $1 AND documento_id = $2 ORDER BY orden",
    )
    .bind(empresa.valor())
    .bind(id.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let vectores: Vec<(i32, Embedding)> = fragmentos.iter().map(|(o, t)| (*o, vector_de(t))).collect();
    let arriendo = reservar(pool, empresa, id).await;
    assert_eq!(
        d.guardar_vectores(empresa, id, arriendo, modelo, &vectores)
            .await
            .unwrap(),
        Some(true)
    );
    id
}

/// El id del documento recién creado; falla la prueba si no se creó.
fn creado(r: ResultadoSubida) -> DocumentoId {
    assert!(matches!(r, ResultadoSubida::Creado(_)), "no se creó: {r:?}");
    match r {
        ResultadoSubida::Creado(id) | ResultadoSubida::YaExistia(id) => id,
        ResultadoSubida::TopeAlcanzado => DocumentoId::desde(Uuid::nil()),
    }
}

/// Construye el filtro para buscar con el modelo de las pruebas.
fn filtro(rol: RolId, marca: Option<MarcaId>, k: u16) -> FiltroSimilitud {
    FiltroSimilitud {
        rol,
        marca,
        modelo: MODELO.into(),
        k,
    }
}

/// Convierte la pregunta con el doble de vectores y consulta PostgreSQL con el filtro recibido.
async fn buscar(
    pool: &PgPool,
    empresa: EmpresaId,
    f: &FiltroSimilitud,
    pregunta: &str,
) -> Vec<FragmentoSimilar> {
    DocumentosPg::nuevo(pool.clone())
        .buscar(empresa, f, &vector_de(pregunta))
        .await
        .unwrap()
}

/// Un modelo de lenguaje de mentira que **registra todo lo que recibe** (025-R7): lo que se le entrega es lo que devolvió la
/// búsqueda, cada fragmento envuelto como fuente.
#[derive(Default)]
struct ModeloQueRegistra {
    recibido: Vec<String>,
}

impl ModeloQueRegistra {
    /// Guarda cada fragmento como fuente para verificar exactamente lo que recibió el modelo.
    fn responder(&mut self, fragmentos: &[FragmentoSimilar]) {
        for f in fragmentos {
            self.recibido.push(como_fuente(&f.titulo, &f.texto));
        }
    }

    /// Comprueba si algún texto registrado contenía la frase buscada por la prueba.
    fn vio(&self, texto: &str) -> bool {
        self.recibido.iter().any(|r| r.contains(texto))
    }
}

#[tokio::test]
async fn subir_guarda_documento_fragmentos_roles_y_auditoria_y_el_mismo_origen_no_duplica() {
    // Aceptación: 025-R1
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (rol_marketing, _rol_atencion) = roles_de(&pool, e).await;
    let d = DocumentosPg::nuevo(pool.clone());
    let texto = "Primer párrafo sobre delegar.\n\n".repeat(80);
    let id = creado(
        d.subir(
            e,
            &nuevo("guia", &texto, None),
            &roles(&[rol_marketing]),
            &Autor::sistema(),
        )
        .await
        .unwrap(),
    );
    let v = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!(v.estado, EstadoDocumento::Procesando);
    assert!(v.fragmentos >= 2, "{} fragmentos", v.fragmentos);
    assert_eq!((v.con_vector, v.roles.clone()), (0, vec![rol_marketing]));
    let otra = d
        .subir(
            e,
            &nuevo("guia", "Otro texto.", None),
            &roles(&[]),
            &Autor::sistema(),
        )
        .await
        .unwrap();
    assert_eq!(otra, ResultadoSubida::YaExistia(id));
    assert_eq!(d.ver(e, id).await.unwrap().unwrap(), v, "no cambió nada");
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let auditadas: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT accion, cambios::text FROM ia.auditoria WHERE empresa_id = $1 AND entidad = 'documento'",
    )
    .bind(e.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(auditadas.len(), 1);
    assert_eq!(auditadas[0].0, "subir");
    assert!(
        !auditadas[0].1.clone().unwrap().contains("delegar"),
        "la auditoría no guarda el texto"
    );
}

#[tokio::test]
async fn al_llegar_al_tope_de_documentos_no_se_guarda_otro() {
    // Aceptación: 025-R12
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    sqlx::query(
        "INSERT INTO ia.documentos (empresa_id, titulo, origen, estado)
         SELECT $1, 't', 'o' || n, 'archivado' FROM generate_series(1, $2) n",
    )
    .bind(e.valor())
    .bind(MAX_DOCUMENTOS_EMPRESA)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let d = DocumentosPg::nuevo(pool.clone());
    let r = d
        .subir(
            e,
            &nuevo("uno-mas", "texto", None),
            &roles(&[]),
            &Autor::sistema(),
        )
        .await
        .unwrap();
    assert_eq!(r, ResultadoSubida::TopeAlcanzado);
    let repetido = d
        .subir(e, &nuevo("o7", "texto", None), &roles(&[]), &Autor::sistema())
        .await
        .unwrap();
    assert!(
        matches!(repetido, ResultadoSubida::YaExistia(_)),
        "un origen que ya existe se devuelve aunque se haya llegado al tope"
    );
}

#[tokio::test]
async fn la_cola_arrienda_un_documento_guarda_sus_vectores_y_lo_deja_listo() {
    // Aceptación: 025-R3
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let d = DocumentosPg::nuevo(pool.clone());
    let texto = "Una oración sobre delegar tareas al equipo. ".repeat(80);
    let id = creado(
        d.subir(e, &nuevo("cola", &texto, None), &roles(&[]), &Autor::sistema())
            .await
            .unwrap(),
    );
    // El trabajador ve todas las empresas: puede haber otros documentos de otras pruebas; se busca el nuestro.
    let ahora = OffsetDateTime::now_utc();
    let mut lote = None;
    for _ in 0..200 {
        match d
            .tomar(ahora, ahora + time::Duration::minutes(2), 2)
            .await
            .unwrap()
        {
            Some(l) if l.documento == id => {
                lote = Some(l);
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(lote.is_some(), "el trabajador tomó el documento");
    let lote = lote.unwrap();
    assert_eq!((lote.empresa, lote.fragmentos.len()), (e, 2));
    // Arrendado: otro trabajador no lo toma antes de que venza.
    let otro = d
        .tomar(ahora, ahora + time::Duration::minutes(2), 2)
        .await
        .unwrap();
    assert!(otro.is_none_or(|l| l.documento != id), "ya estaba arrendado");

    let vectores: Vec<(i32, Embedding)> = lote.fragmentos.iter().map(|(o, t)| (*o, vector_de(t))).collect();
    assert_eq!(
        d.guardar_vectores(e, id, lote.arriendo, MODELO, &vectores)
            .await
            .unwrap(),
        Some(false),
        "le faltan"
    );
    assert_eq!(
        d.guardar_vectores(e, id, lote.arriendo, MODELO, &vectores)
            .await
            .unwrap(),
        None,
        "repetir no cambia nada"
    );
    let v = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!(v.con_vector, 2);
    // El resto, de una vez, y queda listo.
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let resto: Vec<(i32, String)> = sqlx::query_as(
        "SELECT orden, texto FROM ia.documento_fragmentos WHERE documento_id = $1 AND embedding IS NULL",
    )
    .bind(id.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let vectores: Vec<(i32, Embedding)> = resto.iter().map(|(o, t)| (*o, vector_de(t))).collect();
    let arriendo = reservar(&pool, e, id).await;
    assert_eq!(
        d.guardar_vectores(e, id, arriendo, MODELO, &vectores)
            .await
            .unwrap(),
        Some(true)
    );
    let v = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!((v.estado, v.con_vector), (EstadoDocumento::Listo, v.fragmentos));
}

/// Un documento con un arriendo de un segundo y otra transacción que retiene su fila.
async fn por_vencer(
    pool: &PgPool,
    e: EmpresaId,
    origen: &str,
) -> (
    DocumentoId,
    ArriendoVectores,
    sqlx::Transaction<'static, sqlx::Postgres>,
) {
    let d = DocumentosPg::nuevo(pool.clone());
    let id = creado(
        d.subir(e, &nuevo(origen, "texto", None), &roles(&[]), &Autor::sistema())
            .await
            .unwrap(),
    );
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let (version, vence) = sqlx::query_as(
        "UPDATE ia.documentos SET siguiente_intento_en = clock_timestamp() + interval '1 second'
         WHERE id = $1 RETURNING xmin::text::bigint, siguiente_intento_en",
    )
    .bind(id.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut otra = transaccion_de(pool, e).await.unwrap();
    sqlx::query("SELECT 1 FROM ia.documentos WHERE id = $1 FOR UPDATE")
        .bind(id.valor())
        .execute(&mut *otra)
        .await
        .unwrap();
    (id, ArriendoVectores { version, vence }, otra)
}

#[tokio::test]
async fn un_arriendo_que_vence_esperando_el_bloqueo_ya_no_escribe() {
    // Aceptación: 025-R3 (issue #90)
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let d = DocumentosPg::nuevo(pool.clone());
    let pausa = || tokio::time::sleep(std::time::Duration::from_millis(1500));
    // Cada escritura empieza con el arriendo vigente y obtiene la fila cuando ya venció.
    let (uno, arriendo, otra) = por_vencer(&pool, e, "guardar").await;
    let vectores = [(1, vector_de("texto"))];
    let (guardado, ()) = tokio::join!(d.guardar_vectores(e, uno, arriendo, MODELO, &vectores), async {
        pausa().await;
        otra.rollback().await.unwrap();
    });
    let (dos, arriendo, otra) = por_vencer(&pool, e, "fallar").await;
    let luego = OffsetDateTime::now_utc() + time::Duration::minutes(5);
    let (fallo, ()) = tokio::join!(
        d.registrar_fallo(e, dos, arriendo, MotivoFalloDocumento::SinCupo, luego, 3),
        async {
            pausa().await;
            otra.rollback().await.unwrap();
        }
    );
    assert_eq!((guardado.unwrap(), fallo.unwrap()), (None, false));
    for id in [uno, dos] {
        let v = d.ver(e, id).await.unwrap().unwrap();
        assert_eq!((v.estado, v.intentos), (EstadoDocumento::Procesando, 0));
    }
}

#[tokio::test]
async fn los_fallos_suman_intentos_y_al_agotarlos_el_documento_queda_fallido() {
    // Aceptación: 025-R4
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let d = DocumentosPg::nuevo(pool.clone());
    let id = creado(
        d.subir(e, &nuevo("falla", "texto", None), &roles(&[]), &Autor::sistema())
            .await
            .unwrap(),
    );
    let luego = OffsetDateTime::now_utc() + time::Duration::minutes(5);
    for _ in 0..3 {
        let arriendo = reservar(&pool, e, id).await;
        assert!(
            d.registrar_fallo(e, id, arriendo, MotivoFalloDocumento::SinCupo, luego, 3)
                .await
                .unwrap()
        );
    }
    let v = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!(
        (v.estado, v.intentos, v.motivo_fallo),
        (EstadoDocumento::Fallido, 3, Some(MotivoFalloDocumento::SinCupo))
    );
    // Reintentar lo devuelve a procesando desde cero, con su auditoría.
    assert!(
        d.cambiar_estado(
            e,
            id,
            EstadoDocumento::Fallido,
            EstadoDocumento::Procesando,
            "reintentar",
            &Autor::sistema()
        )
        .await
        .unwrap()
    );
    let v = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!(
        (v.estado, v.intentos, v.motivo_fallo),
        (EstadoDocumento::Procesando, 0, None)
    );
    assert!(
        !d.cambiar_estado(
            e,
            id,
            EstadoDocumento::Fallido,
            EstadoDocumento::Procesando,
            "reintentar",
            &Autor::sistema()
        )
        .await
        .unwrap(),
        "solo desde el estado esperado"
    );
}

#[tokio::test]
async fn la_busqueda_por_similitud_trae_lo_mas_parecido_del_rol_marca_modelo_y_estado() {
    // Aceptación: 025-R6
    // Aceptación: 025-R14
    // Seguridad: una marca no puede recibir fragmentos de otra aunque compartan empresa, rol y modelo.
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (rol_marketing, _rol_atencion) = roles_de(&pool, e).await;
    let (m1, m2) = (marca(&pool, e).await, marca(&pool, e).await);
    listo(
        &pool,
        e,
        "comun",
        "delegar tareas al equipo",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "de-m1",
        "delegar tareas en la marca uno",
        Some(m1),
        &[rol_marketing],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "de-m2",
        "delegar tareas en la marca dos",
        Some(m2),
        &[rol_marketing],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "lejano",
        "receta de cocina con papas",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "viejo",
        "delegar tareas modelo viejo",
        None,
        &[rol_marketing],
        "ada-002",
    )
    .await;

    let r = buscar(&pool, e, &filtro(rol_marketing, Some(m1), 10), "delegar tareas").await;
    let textos: Vec<&str> = r.iter().map(|f| f.texto.as_str()).collect();
    assert!(textos.contains(&"delegar tareas al equipo"));
    assert!(textos.contains(&"delegar tareas en la marca uno"));
    assert!(!textos.contains(&"delegar tareas en la marca dos"), "otra marca");
    assert!(
        !textos.contains(&"delegar tareas modelo viejo"),
        "otro modelo (025-R14)"
    );
    assert_eq!(
        textos.last(),
        Some(&"receta de cocina con papas"),
        "lo lejano va al final"
    );
    assert!(
        r.windows(2).all(|p| p[0].distancia <= p[1].distancia),
        "ordenado por distancia"
    );
    let sin_marca = buscar(&pool, e, &filtro(rol_marketing, None, 10), "delegar tareas").await;
    assert!(
        sin_marca.iter().all(|f| !f.texto.contains("marca")),
        "sin marca, solo los comunes"
    );
    assert_eq!(
        buscar(&pool, e, &filtro(rol_marketing, Some(m1), 1), "delegar tareas")
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn un_documento_sin_roles_de_otro_rol_o_que_no_esta_listo_nunca_llega_al_modelo() {
    // Aceptación: 025-R7
    // Seguridad: el filtro vive en la consulta: lo que no se puede recibir no sale de la base ni llega al modelo. Quitando el
    // EXISTS de documento_roles de SQL_SIMILARES esta prueba falla (comprobado en la spec 025).
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (rol_marketing, rol_atencion) = roles_de(&pool, e).await;
    listo(
        &pool,
        e,
        "permitido",
        "delegar tareas permitido",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "sin-roles",
        "delegar tareas secreto sin roles",
        None,
        &[],
        MODELO,
    )
    .await;
    listo(
        &pool,
        e,
        "de-atencion",
        "delegar tareas secreto de atencion",
        None,
        &[rol_atencion],
        MODELO,
    )
    .await;
    let archivado = listo(
        &pool,
        e,
        "archivado",
        "delegar tareas secreto archivado",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    DocumentosPg::nuevo(pool.clone())
        .cambiar_estado(
            e,
            archivado,
            EstadoDocumento::Listo,
            EstadoDocumento::Archivado,
            "archivar",
            &Autor::sistema(),
        )
        .await
        .unwrap();
    let d = DocumentosPg::nuevo(pool.clone());
    d.subir(
        e,
        &nuevo("procesando", "delegar tareas secreto procesando", None),
        &roles(&[rol_marketing]),
        &Autor::sistema(),
    )
    .await
    .unwrap();

    let mut modelo = ModeloQueRegistra::default();
    modelo.responder(
        &buscar(
            &pool,
            e,
            &filtro(rol_marketing, None, 20),
            "delegar tareas secreto",
        )
        .await,
    );
    assert!(modelo.vio("delegar tareas permitido"));
    assert!(
        !modelo.vio("secreto"),
        "llegó algo prohibido: {:?}",
        modelo.recibido
    );
}

#[tokio::test]
async fn una_empresa_no_ve_ni_busca_los_vectores_de_otra() {
    // Aceptación: 025-R8
    // Seguridad: la búsqueda de B no devuelve documentos de A. La consulta directa comprueba además que la seguridad
    // por fila impide acceder a sus roles y vectores sin ayuda del filtro de empresa de SQL_SIMILARES.
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let (rol_marketing, rol_atencion) = roles_de(&pool, a).await;
    let de_a = listo(
        &pool,
        a,
        "solo-a",
        "delegar tareas de la empresa a",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    let r = buscar(
        &pool,
        b,
        &filtro(rol_marketing, None, 20),
        "delegar tareas de la empresa a",
    )
    .await;
    assert!(
        r.iter().all(|f| f.documento != de_a.valor()),
        "B vio un documento de A"
    );
    let d = DocumentosPg::nuevo(pool.clone());
    assert!(d.ver(b, de_a).await.unwrap().is_none());
    assert!(
        !d.reemplazar_roles(b, de_a, &roles(&[rol_marketing]), &Autor::sistema())
            .await
            .unwrap()
    );
    assert!(d.estado_actual(b, de_a).await.unwrap().is_none());
    // Tampoco directo en la base: con la empresa B fijada no se ve ninguna fila de A.
    let mut tx = transaccion_de(&pool, b).await.unwrap();
    let vistas: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM ia.documento_roles WHERE documento_id = $1)
              + (SELECT count(*) FROM ia.documento_fragmentos WHERE documento_id = $1)",
    )
    .bind(de_a.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(vistas, 0);
    let err =
        sqlx::query("INSERT INTO ia.documento_roles (empresa_id, documento_id, rol_id) VALUES ($1, $2, $3)")
            .bind(a.valor())
            .bind(de_a.valor())
            .bind(rol_atencion.valor())
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(
        es_codigo(&err, "42501"),
        "la seguridad por fila rechaza otra empresa: {err}"
    );
}

#[tokio::test]
async fn con_muchos_fragmentos_filtrados_la_busqueda_igual_junta_k() {
    // Aceptación: 025-R6. Con el índice HNSW el filtro se aplica después del índice; `hnsw.iterative_scan` sigue hasta juntar
    // k. Hay 2000 fragmentos de otro rol más parecidos a la pregunta que los 5 del rol que busca.
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (rol_marketing, rol_atencion) = roles_de(&pool, e).await;
    let parecido = "delegar tareas al equipo ".repeat(35);
    for parte in 0..5 {
        let trozo: String = (0..400).map(|i| format!("{parecido}{parte}x{i}\n\n")).collect();
        listo(
            &pool,
            e,
            &format!("muchos-{parte}"),
            &trozo,
            None,
            &[rol_atencion],
            MODELO,
        )
        .await;
    }
    for i in 0..5 {
        let texto = format!("delegar tareas al equipo mio {i}");
        listo(
            &pool,
            e,
            &format!("mio-{i}"),
            &texto,
            None,
            &[rol_marketing],
            MODELO,
        )
        .await;
    }
    let r = buscar(
        &pool,
        e,
        &filtro(rol_marketing, None, 5),
        "delegar tareas al equipo",
    )
    .await;
    assert_eq!(r.len(), 5);
    assert!(r.iter().all(|f| f.texto.contains("mio")));
}

#[tokio::test]
async fn la_app_solo_tiene_los_privilegios_minimos_en_las_tablas_del_rag() {
    // Seguridad: crm_app no borra documentos ni fragmentos, no cambia su texto ni su título, y en documento_roles solo
    // inserta y borra (reemplazar la lista).
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let (rol_marketing, _rol_atencion) = roles_de(&pool, e).await;
    listo(
        &pool,
        e,
        "intocable",
        "texto intocable",
        None,
        &[rol_marketing],
        MODELO,
    )
    .await;
    for sql in [
        "DELETE FROM ia.documentos",
        "DELETE FROM ia.documento_fragmentos",
        "UPDATE ia.documentos SET creado_por = NULL",
        "UPDATE ia.documento_fragmentos SET texto = 'otro'",
        "UPDATE ia.documento_roles SET rol_id = rol_id",
        "TRUNCATE ia.documento_roles",
    ] {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let err = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert!(es_codigo(&err, "42501"), "{sql}: {err}");
    }
}

#[tokio::test]
async fn la_tabla_de_roles_tiene_la_seguridad_por_fila_forzada_y_la_base_exige_vector_con_modelo() {
    // Seguridad: RLS con FORCE en documento_roles (025-R8) y un vector siempre con su modelo (025-R14).
    let Some(pool) = pool_migrado().await else { return };
    let (forzada,): (bool,) = sqlx::query_as(
        "SELECT relrowsecurity AND relforcerowsecurity FROM pg_class WHERE oid = 'ia.documento_roles'::regclass",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(forzada);
    let e = empresa(&pool).await;
    let id = DocumentosPg::nuevo(pool.clone())
        .subir(e, &nuevo("check", "texto", None), &roles(&[]), &Autor::sistema())
        .await
        .unwrap();
    let id = creado(id);
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let err = sqlx::query("UPDATE ia.documento_fragmentos SET modelo = 'x' WHERE documento_id = $1")
        .bind(id.valor())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(es_codigo(&err, "23514"), "modelo sin vector: {err}");
    tx.rollback().await.unwrap();
    // Aceptación: 025-R5 — la base tampoco deja entregar el documento a un rol de otra empresa (clave foránea con empresa_id).
    let otra = empresa(&pool).await;
    let (rol_ajeno, _) = roles_de(&pool, otra).await;
    let mut tx = transaccion_de(&pool, e).await.unwrap();
    let err =
        sqlx::query("INSERT INTO ia.documento_roles (empresa_id, documento_id, rol_id) VALUES ($1, $2, $3)")
            .bind(e.valor())
            .bind(id.valor())
            .bind(rol_ajeno.valor())
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(es_codigo(&err, "23503"), "rol de otra empresa: {err}");
}

#[tokio::test]
async fn sin_la_extension_vector_la_migracion_falla_con_un_mensaje_claro() {
    // Aceptación: 025-R15
    let Ok(url) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    // Una base desde template0, que no trae la extensión (template1 sí la trae en la base de prueba).
    let nombre = format!("sin_vector_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = bd::conectar_para_migrar(&url).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {nombre} TEMPLATE template0"
    )))
    .execute(&general)
    .await
    .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(&url).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        bd::migrar(
            &pool,
            empresas_outbound::migraciones(),
            empresas_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar(
            &pool,
            usuarios_outbound::migraciones(),
            usuarios_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar(
            &pool,
            contactos_outbound::migraciones(),
            contactos_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar(
            &pool,
            archivos_outbound::migraciones(),
            archivos_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar(
            &pool,
            conversaciones_outbound::migraciones(),
            conversaciones_outbound::ESQUEMA,
        )
        .await
        .unwrap();
        bd::migrar_hasta(
            &pool,
            publicaciones_outbound::migraciones(),
            publicaciones_outbound::ESQUEMA,
            publicaciones_outbound::ANTES_DE_CAMPANAS,
        )
        .await
        .unwrap();
        bd::migrar_hasta(
            &pool,
            ia_outbound::migraciones(),
            ia_outbound::ESQUEMA,
            ia_outbound::ANTES_DE_CAMPANAS,
        )
        .await
    }
    .await;
    let sin_rag: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'ia' AND table_name = 'documento_roles'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    let error = resultado.unwrap_err().to_string();
    assert!(error.contains("falta la extensión vector"), "{error}");
    assert_eq!(sin_rag, 0, "la migración se deshizo entera");
}
