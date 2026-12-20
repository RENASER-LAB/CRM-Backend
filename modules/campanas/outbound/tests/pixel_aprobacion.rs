//! Una entrada del Pixel solo puede completar la verificación de la página que se midió.
#![allow(clippy::unwrap_used)]
use campanas_application::{GuardarComprobacionPixel, LeerCampanas};
use campanas_outbound::{LecturaCampanasPg, PaginasPixelPg};
use kernel::{CampanaId, EmpresaId};
use plataforma::bd;
use sqlx::PgPool;
use uuid::Uuid;

/// Monta las dependencias de la landing en PostgreSQL de prueba y conecta como crm_app.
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
        (contactos_outbound::migraciones(), contactos_outbound::ESQUEMA),
        (archivos_outbound::migraciones(), archivos_outbound::ESQUEMA),
        (
            conversaciones_outbound::migraciones(),
            conversaciones_outbound::ESQUEMA,
        ),
        (
            integraciones_outbound::migraciones(),
            integraciones_outbound::ESQUEMA,
        ),
        (anuncios_outbound::migraciones(), anuncios_outbound::ESQUEMA),
    ] {
        bd::migrar(&dueno, migrador, esquema).await.unwrap();
    }
    // La 0006 ya tiene leads, requeridos por eventos. Las siguientes necesitan publicaciones, ajenas a esta prueba.
    bd::migrar_hasta(
        &dueno,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
        6,
    )
    .await
    .unwrap();
    for (migrador, esquema) in [
        (ventas_outbound::migraciones(), ventas_outbound::ESQUEMA),
        (eventos_outbound::migraciones(), eventos_outbound::ESQUEMA),
        (campanas_outbound::migraciones(), campanas_outbound::ESQUEMA),
    ] {
        bd::migrar(&dueno, migrador, esquema).await.unwrap();
    }
    dueno.close().await;
    Some(bd::conectar(&url, 3).await.unwrap())
}

/// Siembra en una empresa nueva las dos comprobaciones que deben acompañar a la del Pixel.
async fn pagina(pool: &PgPool) -> (EmpresaId, CampanaId) {
    let id = Uuid::now_v7();
    let empresa = EmpresaId::desde(
        sqlx::query_scalar("INSERT INTO empresas.empresas(nombre,slug) VALUES('Ensayo',$1) RETURNING id")
            .bind(format!("landing-{}", &id.simple().to_string()[16..]))
            .fetch_one(pool)
            .await
            .unwrap(),
    );
    let mut tx = bd::transaccion_de(pool, empresa).await.unwrap();
    let campana=CampanaId::desde(sqlx::query_scalar(
        "WITH usuario AS (INSERT INTO usuarios.usuarios(email,nombre) VALUES ($2,'Equipo') RETURNING id),
         marca AS (INSERT INTO empresas.marcas (empresa_id,nombre,nombre_corto,color)
             VALUES ($1,'Escuela','Esc','#aabbcc') RETURNING id),
         producto AS (INSERT INTO ventas.productos(empresa_id,marca_id,nombre,tipo,precio,moneda,estado)
             SELECT $1,id,'Taller','evento',0,'PEN','borrador' FROM marca RETURNING id),
         cuenta AS (INSERT INTO anuncios.cuentas_anuncios(empresa_id,plataforma,nombre,id_externo,estado)
             VALUES ($1,'meta','Cuenta',$3,'conectada') RETURNING id)
         INSERT INTO campanas.campanas(empresa_id,producto_id,cuenta_anuncios_id,nombre,codigo,estado,creado_por)
             SELECT $1,producto.id,cuenta.id,'Prueba',$4,'borrador',usuario.id FROM producto,cuenta,usuario RETURNING id")
        .bind(empresa.valor()).bind(format!("{id}@example.test")).bind(format!("act_{}",id.as_u128()))
        .bind(&id.simple().to_string()[24..]).fetch_one(&mut *tx).await.unwrap());
    sqlx::query(
        "WITH archivo AS (INSERT INTO archivos.archivos(empresa_id,ruta,tipo_mime,bytes,huella)
             VALUES ($1,'pagina','text/html',1,repeat('a',64)) RETURNING id)
         INSERT INTO campanas.landings(empresa_id,campana_id,titular,descripcion,registro,archivo_id,
             archivo_aprobado_id,prefijo_eventos,etapas,abrio_en,prueba_en)
         SELECT $1,$2,'Taller','Prueba','formulario',id,id,'Taller',$3::text::jsonb,now(),now() FROM archivo",
    )
    .bind(empresa.valor())
    .bind(campana.valor())
    .bind(r#"[{"nombre":"Llegada","disparador":"entro"},{"nombre":"Pago","disparador":"clic:pago"}]"#)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO campanas.landing_pasos(empresa_id,campana_id,paso,completado_por,completado_en)
                 SELECT empresa_id,id,'aprobar',creado_por,now()-interval '2 hours' FROM campanas.campanas WHERE id=$1")
        .bind(campana.valor()).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    (empresa, campana)
}

/// Contrasta una lectura tardía con la vigente y exige una sola publicación auditada.
#[tokio::test]
async fn solo_la_aprobacion_vigente_puede_completar_el_paso() {
    // Aceptación: 024-A32
    // Seguridad: la lectura de una versión anterior no puede validar una página nueva.
    let Some(pool) = base().await else { return };
    let (empresa, campana) = pagina(&pool).await;
    let repo = PaginasPixelPg(pool.clone());
    let mut actual = repo.aprobadas(empresa, None, None).await.unwrap().pop().unwrap();
    assert_eq!(actual.entradas, ["Etapa_Taller_Llegada"]);
    assert!(
        repo.aprobadas(empresa, None, Some(campana))
            .await
            .unwrap()
            .is_empty()
    );
    actual.aprobada -= time::Duration::hours(1);
    repo.comprobar(&actual).await.unwrap();
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    let pendiente: bool = sqlx::query_scalar(
        "SELECT meta_visto_en IS NULL AND publicada_en IS NULL FROM campanas.landings WHERE campana_id=$1",
    )
    .bind(campana.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(pendiente);
    tx.commit().await.unwrap();
    let vigente = repo
        .aprobadas(empresa, Some(campana), None)
        .await
        .unwrap()
        .pop()
        .unwrap();
    repo.comprobar(&vigente).await.unwrap();
    repo.comprobar(&vigente).await.unwrap();
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    let (publicada,veces):(bool,i64)=sqlx::query_as(
        "SELECT meta_visto_en IS NOT NULL AND meta_visto_por IS NULL AND publicada_en IS NOT NULL,
         (SELECT count(*) FROM campanas.auditoria WHERE actor_tipo='sistema' AND entidad_id=$1 AND accion='comprobar')
         FROM campanas.landings WHERE campana_id=$1").bind(campana.valor()).fetch_one(&mut *tx).await.unwrap();
    assert!(publicada);
    assert_eq!(veces, 1);
    sqlx::query("UPDATE campanas.campanas SET estado='terminada' WHERE id=$1")
        .bind(campana.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(repo.aprobadas(empresa, None, None).await.unwrap().is_empty());
}

/// La misma declaración solo cubre Meta cuando la campaña tiene formulario sin página.
#[tokio::test]
async fn la_declaracion_de_una_pagina_no_autoriza_avisos_de_meta() {
    // Aceptación: 024-A79
    // Seguridad: se conserva el vínculo sin extender la autorización entre formularios.
    let Some(pool) = base().await else { return };
    let (empresa, campana) = pagina(&pool).await;
    let repo = LecturaCampanasPg::nuevo(pool.clone());
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE campanas.campanas SET id_externo='155' WHERE id=$1")
        .bind(campana.valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE campanas.landings SET consentimiento=$2::text::jsonb WHERE campana_id=$1")
        .bind(campana.valor())
        .bind(r#"{"version":"v1","texto":"Acepto recibir mensajes.","cubre":[{"finalidad":"promociones","canal":"whatsapp"}]}"#)
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    for (estado, registro, con_pagina, acepta) in [
        ("publicada", "formulario", true, false),
        ("publicada", "cuestionario", false, false),
        ("borrador", "formulario", false, false),
        ("publicada", "formulario", false, true),
        ("terminada", "formulario", false, false),
    ] {
        let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
        sqlx::query("UPDATE campanas.campanas SET estado=$2 WHERE id=$1")
            .bind(campana.valor())
            .bind(estado)
            .execute(&mut *tx)
            .await
            .unwrap();
        if !con_pagina {
            sqlx::query("UPDATE campanas.landings SET registro=$2, archivo_id=NULL, archivo_aprobado_id=NULL WHERE campana_id=$1")
                .bind(campana.valor()).bind(registro).execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
        let vista = repo.por_id_meta(empresa, "155").await.unwrap();
        if estado == "terminada" {
            assert!(vista.is_none());
        } else {
            let vista = vista.unwrap();
            assert_eq!(vista.campana, campana);
            assert_eq!(vista.consentimiento.is_some(), acepta);
        }
    }
}

/// La fila creada sin montaje conserva la protección de empresa y rechaza una lista como configuración.
#[tokio::test]
async fn el_montaje_pertenece_a_la_landing_aprobada() {
    // Seguridad: la empresa vecina no puede alterar el montaje de un archivo conocido.
    let Some(pool) = base().await else { return };
    let (empresa, campana) = pagina(&pool).await;
    let (otra, _) = pagina(&pool).await;
    let mut ajena = bd::transaccion_de(&pool, otra).await.unwrap();
    let cambio = sqlx::query("UPDATE campanas.landings SET montaje_aprobado='{}' WHERE campana_id=$1")
        .bind(campana.valor())
        .execute(&mut *ajena)
        .await
        .unwrap();
    assert_eq!(cambio.rows_affected(), 0);
    ajena.rollback().await.unwrap();
    let mut propia = bd::transaccion_de(&pool, empresa).await.unwrap();
    let error = sqlx::query(
        "UPDATE campanas.landings SET montaje_aprobado='[]' WHERE campana_id=$1 AND montaje_aprobado IS NULL",
    )
    .bind(campana.valor())
    .execute(&mut *propia)
    .await
    .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().constraint(),
        Some("montaje_de_subida")
    );
}
