//! Estadísticas de Pixel con dos lectores de la misma base PostgreSQL de prueba.
#![allow(clippy::unwrap_used)]
use anuncios_api::{CuentaAnunciosId, EstadoPixel, LeerDestinoMeta, MedirPixel, PedidoPixel, RecursoId};
use anuncios_application::LeerAnuncios;
use anuncios_application::ServicioPixeles;
use anuncios_application::pixel::{
    Conteo, FalloPixel, GuardarPixel, HistorialPixel, LeerCuentaMeta, ReservaPixel,
};
use anuncios_outbound::{DestinosMetaPg, EscrituraAnunciosPg, GraphPixel, LecturaAnunciosPg};
use integraciones_api::LeerCredencialMeta;
use integraciones_outbound::CredencialesPg;
use kernel::{EmpresaId, MarcaId};
use plataforma::bd;
use plataforma::cliente_http::{ClienteHttp, TopesHttp};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

const MANUAL: Duration = Duration::from_secs(60);
const PERIODICA: Duration = Duration::from_secs(900);

/// Migra solo la base efímera y cambia al rol crm_app para probar la seguridad por fila.
async fn base() -> Option<PgPool> {
    let (Ok(url), Ok(migraciones)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(std::env::var("EXIGIR_BD").is_err(), "faltan las URL de prueba");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&migraciones).await.unwrap();
    for (migrador, esquema) in [
        (empresas_outbound::migraciones(), empresas_outbound::ESQUEMA),
        (usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA),
        (archivos_outbound::migraciones(), archivos_outbound::ESQUEMA),
        (
            integraciones_outbound::migraciones(),
            integraciones_outbound::ESQUEMA,
        ),
        (anuncios_outbound::migraciones(), anuncios_outbound::ESQUEMA),
    ] {
        bd::migrar(&dueno, migrador, esquema).await.unwrap();
    }
    dueno.close().await;
    Some(bd::conectar(&url, 3).await.unwrap())
}

/// Los destinos de Meta con las credenciales de la misma base.
fn destinos(pool: &PgPool) -> DestinosMetaPg<CredencialesPg> {
    DestinosMetaPg::nuevo(pool.clone(), CredencialesPg::nuevo(pool.clone()))
}

/// Cada caso usa una empresa propia y dos Pixels para distinguir el elegido del predeterminado.
async fn sembrar(pool: &PgPool) -> (EmpresaId, CuentaAnunciosId, RecursoId, RecursoId) {
    let id = Uuid::now_v7();
    let empresa = EmpresaId::desde(
        sqlx::query_scalar("INSERT INTO empresas.empresas(nombre,slug) VALUES('Ensayo',$1) RETURNING id")
            .bind(format!("px-{}", &id.simple().to_string()[16..]))
            .fetch_one(pool)
            .await
            .unwrap(),
    );
    let mut tx = bd::transaccion_de(pool, empresa).await.unwrap();
    let usuario: Uuid =
        sqlx::query_scalar("INSERT INTO usuarios.usuarios(email,nombre) VALUES ($1,'Equipo') RETURNING id")
            .bind(format!("{id}@example.test"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let membresia: Uuid = sqlx::query_scalar(
        "WITH rol AS (INSERT INTO usuarios.roles(empresa_id,nombre) VALUES($1,'Propio') RETURNING id)
         INSERT INTO usuarios.membresias(empresa_id,usuario_id,rol_id,nombre) SELECT $1,$2,id,'Equipo' FROM rol RETURNING id",
    )
    .bind(empresa.valor())
    .bind(usuario)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let integracion:Uuid=sqlx::query_scalar("INSERT INTO integraciones.integraciones(empresa_id,proveedor,tipo_token,id_externo,secreto_ref,conectada_por,estado,conectada_en)
        VALUES ($1,'meta','bisu','123','meta_b3_local',$2,'activa',now()) RETURNING id")
        .bind(empresa.valor()).bind(membresia).fetch_one(&mut *tx).await.unwrap();
    let pixeles: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO anuncios.recursos(empresa_id,tipo,nombre,texto,tiene_permiso)
        VALUES ($1,'pixel_meta','Uno','111',true),($1,'pixel_meta','Dos','222',true) RETURNING id",
    )
    .bind(empresa.valor())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let cuenta=CuentaAnunciosId::desde(sqlx::query_scalar(
        "INSERT INTO anuncios.cuentas_anuncios(empresa_id,integracion_id,plataforma,nombre,id_externo,estado,pixel_recurso_id)
         VALUES ($1,$2,'meta','Cuenta',$3,'conectada',$4) RETURNING id")
        .bind(empresa.valor()).bind(integracion).bind(format!("act_{}",id.as_u128())).bind(pixeles[0])
        .fetch_one(&mut *tx).await.unwrap());
    tx.commit().await.unwrap();
    (
        empresa,
        cuenta,
        RecursoId::desde(pixeles[0]),
        RecursoId::desde(pixeles[1]),
    )
}

/// La misma hora se puede volver a cargar con una corrección del proveedor.
fn evento(hora: i64, conteo: i64) -> Vec<Conteo> {
    vec![Conteo {
        evento: "Etapa_Taller_Entrada".into(),
        hora,
        conteo,
    }]
}

/// Dos reservas paralelas, caída del ganador, recuperación y respuesta atrasada.
#[tokio::test]
async fn no_hay_dos_lecturas_a_la_vez() {
    // Aceptación: 024-A72
    // Seguridad: una respuesta de la reserva anterior no puede modificar el nuevo lote.
    let Some(pool) = base().await else { return };
    let (empresa, _, pixel, _) = sembrar(&pool).await;
    let a = EscrituraAnunciosPg::nuevo(pool.clone());
    let b = EscrituraAnunciosPg::nuevo(pool.clone());
    let (r1, r2) = tokio::join!(
        a.reservar(empresa, pixel, MANUAL),
        b.reservar(empresa, pixel, PERIODICA)
    );
    let (r1, r2) = (r1.unwrap(), r2.unwrap());
    assert_ne!(r1.is_some(), r2.is_some());
    let vieja = r1.or(r2).unwrap();
    assert_eq!(vieja.vence_us / 1_000_000 - vieja.hasta, 300);
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE anuncios.recursos SET leyendo_hasta=now()-interval '1 second' WHERE id=$1")
        .bind(pixel.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let nueva = b.reservar(empresa, pixel, PERIODICA).await.unwrap().unwrap();
    assert!(!a.cerrar(&vieja, Err(FalloPixel::NoDisponible)).await.unwrap());
    assert!(a.reservar(empresa, pixel, MANUAL).await.unwrap().is_none());
    assert!(b.cerrar(&nueva, Err(FalloPixel::SinAcceso)).await.unwrap());
}

/// La primera lectura trae siete días, la siguiente corrige sin duplicar y respeta las dos esperas.
#[tokio::test]
async fn relectura_y_comprobacion_posterior() {
    // Aceptación: 024-A32 024-A71 024-A73
    let Some(pool) = base().await else { return };
    let (empresa, cuenta, pixel, _) = sembrar(&pool).await;
    let a = EscrituraAnunciosPg::nuevo(pool.clone());
    let leer = LecturaAnunciosPg::nuevo(pool.clone());
    let reserva = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert_eq!(reserva.hasta - reserva.desde, 7 * 86400);
    let hora = reserva.hasta / 3600 * 3600;
    assert!(a.cerrar(&reserva, Ok(evento(hora, 2))).await.unwrap());
    assert!(a.reservar(empresa, pixel, MANUAL).await.unwrap().is_none());
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query(
        "UPDATE anuncios.pixel_conteos SET leido_en=now()-interval '2 minutes' WHERE pixel_recurso_id=$1",
    )
    .bind(pixel.valor())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(a.reservar(empresa, pixel, PERIODICA).await.unwrap().is_none());
    let otra = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert_eq!(otra.desde, hora - 3 * 3600);
    assert!(a.cerrar(&otra, Ok(evento(hora, 8))).await.unwrap());
    let historial = leer.historial(empresa, pixel).await.unwrap();
    assert_eq!(historial.len(), 1);
    assert_eq!(historial[0].dato.conteo, 8);
    let mut pedido = PedidoPixel {
        marca_producto: MarcaId::desde(Uuid::now_v7()),
        empresa,
        cuenta,
        pixel: None,
        entradas: vec!["Etapa_Taller_Entrada".into()],
        aprobado_us: hora * 1_000_000 + 1,
        espera: MANUAL,
    };
    assert!(!leer.entro(&pedido, pixel).await.unwrap());
    pedido.aprobado_us -= 2;
    assert!(leer.entro(&pedido, pixel).await.unwrap());
    pedido.entradas = vec!["Etapa_Otra_Entrada".into()];
    assert!(!leer.entro(&pedido, pixel).await.unwrap());
}

/// Repite un error y simula la recuperación para comprobar que solo se guardan las transiciones.
#[tokio::test]
async fn los_fallos_liberan_la_reserva_sin_repetir_detalles() {
    // Aceptación: 024-A75
    // Seguridad: la auditoría no recibe la referencia ni el cuerpo de Graph.
    let Some(pool) = base().await else { return };
    let (empresa, _, pixel, _) = sembrar(&pool).await;
    let a = EscrituraAnunciosPg::nuevo(pool.clone());
    for fallo in [
        FalloPixel::NoDisponible,
        FalloPixel::NoDisponible,
        FalloPixel::SinAcceso,
    ] {
        let reserva = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
        assert!(a.cerrar(&reserva, Err(fallo)).await.unwrap());
    }
    let leer = LecturaAnunciosPg::nuevo(pool.clone());
    assert!(leer.historial(empresa, pixel).await.unwrap().is_empty());
    let reserva: ReservaPixel = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert!(
        a.cerrar(&reserva, Ok(evento(reserva.hasta / 3600 * 3600, 3)))
            .await
            .unwrap()
    );
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    let motivos:Vec<String>=sqlx::query_scalar(
        "SELECT cambios->'despues'->>'resultado' FROM anuncios.auditoria WHERE actor_tipo='sistema'
         AND accion='lectura_pixel' AND entidad_id=$1 AND cambios::text NOT LIKE '%meta_b3_local%' ORDER BY creado_en,id")
        .bind(pixel.valor()).fetch_all(&mut *tx).await.unwrap();
    assert_eq!(motivos, ["no_disponible", "sin_acceso", "ok"]);
}

/// La credencial es exclusiva de la empresa y deja de estar disponible al revocarla.
#[tokio::test]
async fn cuenta_pagina_y_pixel_de_la_empresa() {
    // Seguridad: empresa ajena, destino cruzado, referencia revocada y bloqueo de escritura directo.
    let Some(pool) = base().await else { return };
    let (empresa, cuenta, pixel, otro) = sembrar(&pool).await;
    let ajena = EmpresaId::desde(Uuid::now_v7());
    let leer = destinos(&pool);
    let credenciales = CredencialesPg::nuevo(pool.clone());
    assert_eq!(
        leer.destino_meta(empresa, cuenta, None)
            .await
            .unwrap()
            .unwrap()
            .pixel,
        pixel
    );
    assert_eq!(
        leer.destino_meta(empresa, cuenta, Some(otro))
            .await
            .unwrap()
            .unwrap()
            .pixel,
        otro
    );
    assert_eq!(
        credenciales
            .de_id_externo(empresa, "123")
            .await
            .unwrap()
            .as_deref(),
        Some("meta_b3_local")
    );
    assert!(credenciales.de_id_externo(ajena, "123").await.unwrap().is_none());
    assert!(leer.destino_meta(ajena, cuenta, None).await.unwrap().is_none());
    assert!(leer.integrada(empresa, cuenta).await.unwrap().is_some());
    let mut tx = bd::transaccion_de(&pool, ajena).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM integraciones.integraciones WHERE empresa_id=$1")
        .bind(empresa.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
    tx.commit().await.unwrap();
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE integraciones.integraciones SET estado='revocada' WHERE empresa_id=$1")
        .bind(empresa.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        credenciales
            .de_id_externo(empresa, "123")
            .await
            .unwrap()
            .is_none()
    );
    assert!(leer.destino_meta(empresa, cuenta, None).await.unwrap().is_none());
    assert!(leer.integrada(empresa, cuenta).await.unwrap().is_none());
}

/// Dos servicios tampoco repiten una lectura correcta sin datos guardables.
#[tokio::test]
async fn una_lectura_vacia_respeta_ambas_esperas_sin_inventar_eventos() {
    // Aceptación: 024-A73
    let Some(pool) = base().await else { return };
    let (empresa, _, pixel, _) = sembrar(&pool).await;
    let a = EscrituraAnunciosPg::nuevo(pool.clone());
    let b = EscrituraAnunciosPg::nuevo(pool.clone());
    let reserva = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert!(a.cerrar(&reserva, Ok(vec![])).await.unwrap());
    assert!(b.reservar(empresa, pixel, MANUAL).await.unwrap().is_none());
    assert!(b.reservar(empresa, pixel, PERIODICA).await.unwrap().is_none());
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query(
        "UPDATE anuncios.recursos SET ultima_lectura_vacia_en=now()-interval '2 minutes' WHERE id=$1",
    )
    .bind(pixel.valor())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(b.reservar(empresa, pixel, PERIODICA).await.unwrap().is_none());
    let siguiente = b.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert!(b.cerrar(&siguiente, Ok(vec![])).await.unwrap());
    let leer = LecturaAnunciosPg::nuevo(pool);
    assert!(leer.historial(empresa, pixel).await.unwrap().is_empty());
}

/// Selecciona un Pixel de marca y deja una entrada reciente que podría acreditar otra campaña.
async fn predeterminado_de_marca(
    pool: &PgPool,
    empresa: EmpresaId,
    cuenta: CuentaAnunciosId,
) -> (MarcaId, RecursoId) {
    let mut tx = bd::transaccion_de(pool, empresa).await.unwrap();
    let (marca, id): (Uuid, Uuid) = sqlx::query_as(
        "WITH marca AS (INSERT INTO empresas.marcas(empresa_id,nombre,nombre_corto,color)
         VALUES($1,'Taller','Ta','#aabbcc') RETURNING id)
         INSERT INTO anuncios.recursos(empresa_id,marca_id,tipo,nombre,texto,tiene_permiso)
         SELECT $1,id,'pixel_meta','Tres','333',true FROM marca RETURNING marca_id,id",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE anuncios.cuentas_anuncios SET pixel_recurso_id=$1 WHERE id=$2")
        .bind(id)
        .bind(cuenta.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let pixel = RecursoId::desde(id);
    let a = EscrituraAnunciosPg::nuevo(pool.clone());
    let reserva = a.reservar(empresa, pixel, MANUAL).await.unwrap().unwrap();
    assert!(
        a.cerrar(&reserva, Ok(evento(reserva.hasta / 3600 * 3600, 3)))
            .await
            .unwrap()
    );
    (MarcaId::desde(marca), pixel)
}

/// Sin una integración activa, B1 todavía puede fijar el destino de sus dos conversiones.
#[tokio::test]
async fn pixel_de_registro_conserva_marca_y_seleccion_sin_credencial() {
    // Aceptación: 024-A38 024-A70
    // Seguridad: ni la cuenta ni la selección pueden provenir de otra empresa.
    let Some(pool) = base().await else { return };
    let (empresa, cuenta, propio, _) = sembrar(&pool).await;
    let (otra, cuenta_ajena, ajeno, _) = sembrar(&pool).await;
    let (marca, predeterminado) = predeterminado_de_marca(&pool, empresa, cuenta).await;
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE anuncios.cuentas_anuncios SET integracion_id=NULL WHERE id=$1")
        .bind(cuenta.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    let texto: Uuid = sqlx::query_scalar(
        "INSERT INTO anuncios.recursos(empresa_id,tipo,nombre,texto,tiene_permiso)
        VALUES ($1,'texto','Título','123',true) RETURNING id",
    )
    .bind(empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let leer = LecturaAnunciosPg::nuevo(pool);
    assert_eq!(
        leer.pixel_de_registro(empresa, cuenta, None).await.unwrap(),
        Some((predeterminado, Some(marca)))
    );
    assert_eq!(
        leer.pixel_de_registro(empresa, cuenta, Some(propio))
            .await
            .unwrap(),
        Some((propio, None))
    );
    for (e, a, p) in [
        (empresa, cuenta, Some(ajeno)),
        (empresa, cuenta, Some(RecursoId::desde(texto))),
        (empresa, cuenta_ajena, Some(propio)),
        (otra, cuenta, None),
    ] {
        assert!(leer.pixel_de_registro(e, a, p).await.unwrap().is_none());
    }
}

/// Contrasta la marca de la campaña con el Pixel de cuenta y con la selección explícita de la página.
#[tokio::test]
async fn la_marca_del_producto_limita_la_lectura_y_la_comprobacion() {
    // Seguridad: los conteos existentes de otra marca no acreditan la aprobación de esta página.
    let Some(pool) = base().await else { return };
    let (empresa, cuenta, compartido, _) = sembrar(&pool).await;
    let (marca, pixel) = predeterminado_de_marca(&pool, empresa, cuenta).await;
    let cliente = ClienteHttp::local(TopesHttp {
        tiempo: Duration::from_secs(1),
        a_la_vez: 1,
        max_bytes: 128,
    })
    .unwrap();
    let s = ServicioPixeles {
        repo: LecturaAnunciosPg::nuevo(pool.clone()),
        destinos: destinos(&pool),
        guardar: EscrituraAnunciosPg::nuevo(pool),
        graph: GraphPixel::nuevo(cliente, String::new(), String::new()),
        empresas: (),
        marcas: (),
    };
    for espera in [MANUAL, PERIODICA] {
        for seleccion in [None, Some(pixel)] {
            let pedido = |marca_producto| PedidoPixel {
                marca_producto,
                empresa,
                cuenta,
                pixel: seleccion,
                entradas: vec!["Etapa_Taller_Entrada".into()],
                aprobado_us: 0,
                espera,
            };
            assert_eq!(
                s.medir(pedido(MarcaId::desde(Uuid::now_v7()))).await.unwrap(),
                (EstadoPixel::SinIntegracion, false)
            );
            assert_eq!(
                s.medir(pedido(marca)).await.unwrap(),
                (EstadoPixel::Omitido, true)
            );
        }
    }
    assert!(
        s.destinos
            .destino_meta(empresa, cuenta, Some(compartido))
            .await
            .unwrap()
            .unwrap()
            .marca
            .is_none()
    );
}
