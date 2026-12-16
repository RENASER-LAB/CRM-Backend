//! IA contra PostgreSQL 18 de prueba, con las piezas reales: lectura de rutas, el ejecutor con ejecuciones, llamadas y
//! auditoría, las restricciones de la migración, los privilegios mínimos de `crm_app` y el aislamiento por empresa de las
//! seis tablas (spec 012, T4). Los proveedores son de mentira: no hay llamadas de red ni gasto de cupo.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{conexion, empresa, filas_vistas_por, marca, pool_migrado, ruta};
use ia_api::{Consumo, ErrorIa, PedidoTexto, ServicioIa, Tarea};
use ia_application::{
    CambioConexion, Destino, EjecutorIa, ErrorProveedor, GuardarConexion, LeerRutas, ProveedorImagen,
    ProveedorTexto,
};
use ia_domain::{ConexionId, EstadoConexion, Orden, TareaIa};
use ia_outbound::{
    EscrituraConexionesPg, EscrituraEjecucionesPg, LecturaIaPg, RelojDelSistema, TurnosEnMemoria,
};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use sqlx::PgPool;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

/// Un proveedor de mentira: responde lo guionado (o una respuesta buena) y anota a qué referencia de secreto llamó.
#[derive(Clone, Default)]
struct Mentira {
    guion: Arc<Mutex<VecDeque<Result<Consumo, ErrorProveedor>>>>,
    llamadas: Arc<Mutex<Vec<String>>>,
}

impl Mentira {
    fn responder(&self, destino: &Destino) -> Result<Consumo, ErrorProveedor> {
        self.llamadas
            .lock()
            .unwrap()
            .push(destino.referencia_secreto.clone());
        self.guion.lock().unwrap().pop_front().unwrap_or(Ok(Consumo {
            tokens_entrada: 120,
            tokens_salida: 30,
            costo_usd: Some(0.5),
        }))
    }
}

impl ProveedorTexto for Mentira {
    async fn texto(
        &self,
        destino: &Destino,
        _pedido: &PedidoTexto,
    ) -> Result<ia_api::RespuestaTexto, ErrorProveedor> {
        let consumo = self.responder(destino)?;
        Ok(ia_api::RespuestaTexto {
            texto: "hola".into(),
            consumo,
        })
    }
}

impl ProveedorImagen for Mentira {
    async fn imagen(
        &self,
        destino: &Destino,
        _pedido: &ia_api::PedidoImagen,
    ) -> Result<ia_api::ImagenGenerada, ErrorProveedor> {
        let consumo = self.responder(destino)?;
        Ok(ia_api::ImagenGenerada {
            png: vec![1, 2, 3],
            consumo,
        })
    }
}

type EjecutorReal = EjecutorIa<
    LecturaIaPg,
    EscrituraConexionesPg,
    EscrituraEjecucionesPg,
    TurnosEnMemoria,
    Mentira,
    Mentira,
    RelojDelSistema,
>;

fn ejecutor(pool: &PgPool, mentira: &Mentira) -> EjecutorReal {
    EjecutorIa::nuevo(
        LecturaIaPg::nuevo(pool.clone()),
        EscrituraConexionesPg::nuevo(pool.clone()),
        EscrituraEjecucionesPg::nuevo(pool.clone()),
        TurnosEnMemoria::default(),
        mentira.clone(),
        mentira.clone(),
        RelojDelSistema,
    )
}

fn pedido() -> PedidoTexto {
    PedidoTexto {
        marca: None,
        tarea: Tarea::Texto,
        instrucciones: "redacta".into(),
        entrada: "{}".into(),
        esquema_json: None,
        imagenes: vec![],
    }
}

/// Lee una columna de una sola fila de `tabla` de la empresa, con su seguridad por fila.
async fn uno<T>(pool: &PgPool, empresa: EmpresaId, consulta: &str) -> T
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
{
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let v = sqlx::query_scalar(sqlx::AssertSqlSafe(consulta.to_owned()))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    v
}

#[tokio::test]
async fn la_lectura_une_cada_ruta_con_su_conexion_y_solo_ve_las_de_su_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let m = marca(&pool, a).await;
    let suscripcion = conexion(&pool, a, "siwc", "activa", None).await;
    let clave = conexion(&pool, a, "clave_api", "por_vincular", None).await;
    let de_marca = conexion(&pool, a, "codex", "activa", None).await;
    ruta(&pool, a, "texto", None, 1, suscripcion, "gpt-5.5").await;
    ruta(&pool, a, "texto", None, 2, clave, "gpt-5.5-api").await;
    ruta(&pool, a, "texto", Some(m), 1, de_marca, "modelo-marca").await;
    ruta(&pool, a, "imagen", None, 1, suscripcion, "gpt-image-2").await;
    let otra = conexion(&pool, b, "siwc", "activa", None).await;
    ruta(&pool, b, "texto", None, 1, otra, "de-b").await;

    let lectura = LecturaIaPg::nuevo(pool.clone());
    // Sin marca: solo las de toda la empresa, la principal antes que el respaldo.
    let rutas = lectura.rutas(a, TareaIa::Texto, None).await.unwrap();
    let modelos: Vec<_> = rutas.iter().map(|r| r.modelo.as_str()).collect();
    assert_eq!(modelos, ["gpt-5.5", "gpt-5.5-api"]);
    assert_eq!(rutas[0].orden, Orden::Principal);
    assert_eq!(rutas[0].conexion.id, ConexionId::desde(suscripcion));
    assert_eq!(rutas[0].conexion.estado, EstadoConexion::Activa);
    assert!(rutas[0].conexion.secreto_ref.is_some());
    assert_eq!(rutas[1].conexion.estado, EstadoConexion::PorVincular);
    assert_eq!(rutas[1].conexion.secreto_ref, None);
    // Con marca: las de la marca y las de la empresa.
    let con_marca = lectura.rutas(a, TareaIa::Texto, Some(m)).await.unwrap();
    assert_eq!(con_marca.len(), 3);
    assert!(
        con_marca
            .iter()
            .any(|r| r.marca == Some(m) && r.modelo == "modelo-marca")
    );
    // Otra tarea y otra empresa: solo lo suyo.
    assert_eq!(lectura.rutas(a, TareaIa::Imagen, None).await.unwrap().len(), 1);
    let de_b = lectura.rutas(b, TareaIa::Texto, Some(m)).await.unwrap();
    assert_eq!(
        de_b.iter().map(|r| r.modelo.as_str()).collect::<Vec<_>>(),
        ["de-b"]
    );
    // Ni siquiera pidiendo la marca de A desde B se ven rutas de A.
    assert!(
        lectura
            .rutas(b, TareaIa::Imagen, Some(m))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn el_ejecutor_real_anota_la_ejecucion_y_su_llamada_y_sin_costo_con_la_suscripcion() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let suscripcion = conexion(&pool, e, "siwc", "activa", None).await;
    ruta(&pool, e, "texto", None, 1, suscripcion, "gpt-5.5").await;
    let mentira = Mentira::default();
    let r = ejecutor(&pool, &mentira).texto(e, pedido()).await.unwrap();
    assert_eq!(r.texto, "hola");
    assert_eq!(r.consumo.costo_usd, None);

    let ej: (String, i32, i32, Option<String>, Option<String>, bool) = {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let f = sqlx::query_as(
            "SELECT estado, tokens_entrada, tokens_salida, costo_usd::text, motivo_fallo, terminada_en IS NOT NULL
             FROM ia.ia_ejecuciones",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        f
    };
    assert_eq!(ej, ("terminada".into(), 120, 30, None, None, true));
    let llamada: (String, bool, String) = {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let f = sqlx::query_as("SELECT herramienta, autorizada, resultado FROM ia.ia_llamadas")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        f
    };
    assert_eq!(llamada, ("modelo_texto".into(), true, "ok".into()));
    // La conexión no cambió de estado: no hay auditoría.
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 0);
}

#[tokio::test]
async fn con_clave_de_api_el_costo_se_guarda() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let clave = conexion(&pool, e, "clave_api", "activa", None).await;
    ruta(&pool, e, "imagen", None, 1, clave, "gpt-image-2").await;
    let mentira = Mentira::default();
    let pedido = ia_api::PedidoImagen {
        marca: None,
        prompt: "x".into(),
        referencias: vec![],
        ancho: 1088,
        alto: 1360,
    };
    ejecutor(&pool, &mentira).imagen(e, pedido).await.unwrap();
    let costo: String = uno(&pool, e, "SELECT costo_usd::text FROM ia.ia_ejecuciones").await;
    assert_eq!(costo, "0.500000");
}

#[tokio::test]
async fn sin_cupo_deja_la_conexion_sin_cupo_con_su_auditoria_y_nunca_llama_a_la_clave_apagada() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let suscripcion = conexion(&pool, e, "siwc", "activa", None).await;
    let clave = conexion(&pool, e, "clave_api", "por_vincular", None).await;
    ruta(&pool, e, "texto", None, 1, suscripcion, "gpt-5.5").await;
    ruta(&pool, e, "texto", None, 2, clave, "gpt-5.5-api").await;
    let mentira = Mentira::default();
    let hasta = OffsetDateTime::now_utc() + time::Duration::hours(2);
    mentira
        .guion
        .lock()
        .unwrap()
        .push_back(Err(ErrorProveedor::SinCupo {
            vuelve_en: Some(hasta),
        }));
    let ej = ejecutor(&pool, &mentira);

    let error = ej.texto(e, pedido()).await.unwrap_err();
    assert!(matches!(error, ErrorIa::SinCupo { vuelve_en: Some(_) }));
    let (estado, vuelve): (String, Option<OffsetDateTime>) = {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let f = sqlx::query_as("SELECT estado, cupo_vuelve_en FROM ia.conexiones_ia WHERE id = $1")
            .bind(suscripcion)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        f
    };
    assert_eq!(estado, "sin_cupo");
    assert!((vuelve.unwrap() - hasta).abs() < time::Duration::milliseconds(5));

    // La auditoría quedó con el cambio, hecha por el sistema, y sin la referencia del secreto.
    let (actor, accion, entidad, entidad_id, resultado, cambios): (
        String,
        String,
        String,
        Uuid,
        String,
        String,
    ) = {
        let mut tx = transaccion_de(&pool, e).await.unwrap();
        let f = sqlx::query_as(
            "SELECT actor_tipo, accion, entidad, entidad_id, resultado, cambios::text FROM ia.auditoria",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        f
    };
    assert_eq!(
        (
            actor.as_str(),
            accion.as_str(),
            entidad.as_str(),
            entidad_id,
            resultado.as_str()
        ),
        (
            "sistema",
            "conexion_ia_sin_cupo",
            "conexion_ia",
            suscripcion,
            "hecho"
        )
    );
    assert!(cambios.contains("\"antes\"") && cambios.contains("activa") && cambios.contains("sin_cupo"));
    assert!(
        !cambios.contains("sesion-"),
        "la auditoría no lleva la referencia del secreto"
    );

    // La ejecución quedó fallida por límite del plan; el respaldo apagado no recibió ninguna llamada y un segundo pedido
    // no llama a nadie.
    let motivo: String = uno(&pool, e, "SELECT motivo_fallo FROM ia.ia_ejecuciones").await;
    assert_eq!(motivo, "limite_plan");
    assert!(matches!(
        ej.texto(e, pedido()).await.unwrap_err(),
        ErrorIa::SinCupo { .. }
    ));
    assert_eq!(mentira.llamadas.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn una_sesion_vencida_deja_la_conexion_vencida_y_audita() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let suscripcion = conexion(&pool, e, "siwc", "activa", None).await;
    ruta(&pool, e, "texto", None, 1, suscripcion, "gpt-5.5").await;
    let mentira = Mentira::default();
    mentira
        .guion
        .lock()
        .unwrap()
        .push_back(Err(ErrorProveedor::SesionVencida));
    assert_eq!(
        ejecutor(&pool, &mentira).texto(e, pedido()).await.unwrap_err(),
        ErrorIa::SesionVencida
    );
    let estado: String = uno(&pool, e, "SELECT estado FROM ia.conexiones_ia").await;
    assert_eq!(estado, "vencida");
    let accion: String = uno(&pool, e, "SELECT accion FROM ia.auditoria").await;
    assert_eq!(accion, "conexion_ia_vencida");
    let motivo: String = uno(&pool, e, "SELECT motivo_fallo FROM ia.ia_ejecuciones").await;
    assert_eq!(motivo, "sesion_vencida");
}

#[tokio::test]
async fn el_cambio_de_estado_solo_aplica_si_nadie_lo_cambio_antes_y_sin_cambio_no_hay_auditoria() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let c = conexion(&pool, e, "siwc", "activa", None).await;
    let conexiones = EscrituraConexionesPg::nuevo(pool.clone());
    let cambio = |antes, despues| CambioConexion {
        conexion: ConexionId::desde(c),
        antes,
        despues,
        cupo_vuelve_en: None,
    };
    // Dice que estaba sin cupo, pero está activa: no pisa nada.
    let hecho = conexiones
        .cambiar_estado(e, cambio(EstadoConexion::SinCupo, EstadoConexion::Vencida))
        .await
        .unwrap();
    assert!(!hecho);
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 0);
    let estado: String = uno(&pool, e, "SELECT estado FROM ia.conexiones_ia").await;
    assert_eq!(estado, "activa");
    // Con el estado correcto sí aplica y audita.
    assert!(
        conexiones
            .cambiar_estado(e, cambio(EstadoConexion::Activa, EstadoConexion::Vencida))
            .await
            .unwrap()
    );
    assert_eq!(filas_vistas_por(&pool, e, "auditoria").await, 1);
    // Otra empresa no puede cambiar la conexión de A aunque sepa su id.
    let b = empresa(&pool).await;
    assert!(
        !conexiones
            .cambiar_estado(b, cambio(EstadoConexion::Vencida, EstadoConexion::Activa))
            .await
            .unwrap()
    );
    let estado: String = uno(&pool, e, "SELECT estado FROM ia.conexiones_ia").await;
    assert_eq!(estado, "vencida");
}

#[tokio::test]
async fn cada_tabla_aisla_por_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let (a, b) = (empresa(&pool).await, empresa(&pool).await);
    let c = conexion(&pool, a, "siwc", "activa", None).await;
    ruta(&pool, a, "texto", None, 1, c, "m").await;
    let mentira = Mentira::default();
    ejecutor(&pool, &mentira).texto(a, pedido()).await.unwrap();
    // Una auditoría y un trabajo de A.
    EscrituraConexionesPg::nuevo(pool.clone())
        .cambiar_estado(
            a,
            CambioConexion {
                conexion: ConexionId::desde(c),
                antes: EstadoConexion::Activa,
                despues: EstadoConexion::Vencida,
                cupo_vuelve_en: None,
            },
        )
        .await
        .unwrap();
    let mut tx = transaccion_de(&pool, a).await.unwrap();
    sqlx::query(
        "INSERT INTO ia.ia_trabajos (empresa_id, tarea, publicacion_id, clave, entrada)
         VALUES ($1, 'texto', $2, 'aislada', '{}'::jsonb)",
    )
    .bind(a.valor())
    .bind(Uuid::new_v4())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for tabla in [
        "conexiones_ia",
        "ia_rutas",
        "ia_trabajos",
        "ia_ejecuciones",
        "ia_llamadas",
        "auditoria",
    ] {
        assert!(
            filas_vistas_por(&pool, a, tabla).await >= 1,
            "A debe ver sus filas de {tabla}"
        );
        assert_eq!(
            filas_vistas_por(&pool, b, tabla).await,
            0,
            "B no debe ver nada de {tabla}"
        );
    }
}
