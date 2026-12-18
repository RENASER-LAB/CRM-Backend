//! Lo que comparten las pruebas de integración de publicaciones: la base migrada, empresas, marcas, archivos y una
//! publicación de ejemplo. Necesita `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas); sin
//! ellas se salta, salvo con `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que la hace fallar. Base: `scripts/bd-prueba.sh`.
#![allow(clippy::unwrap_used, dead_code)]

use kernel::{EmpresaId, MarcaId};
use plataforma::bd::{self, transaccion_de};
use publicaciones_application::ports::outbound::{PublicacionId, PublicacionNueva};
use publicaciones_domain::{
    Formato, Lamina, Laminas, Plataforma, Proporcion, Publicacion, ReglaLaminas, ReglaRed,
    normalizar_hashtags,
};
use sqlx::PgPool;
use uuid::Uuid;

/// El pool de `crm_app` con empresas, archivos y publicaciones ya migrados por el dueño; `None` si no hay base y no se exige.
pub async fn pool_migrado() -> Option<PgPool> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin TEST_DATABASE_URL y TEST_DATABASE_URL_MIGRACIONES: se salta la prueba de integración");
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
    bd::migrar(
        &dueno,
        usuarios_outbound::migraciones(),
        usuarios_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        archivos_outbound::migraciones(),
        archivos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    // Los destinos apuntan a los canales de chats (spec 023), que apuntan a contactos.
    bd::migrar(
        &dueno,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        &dueno,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    // La persona que firma como autor las publicaciones de las pruebas: `autor_id` es una clave foránea a `usuarios.usuarios`.
    sqlx::query(
        "INSERT INTO usuarios.usuarios (id, email, nombre) VALUES ($1, 'autor-publicaciones@prueba.test', 'Autor de prueba')
         ON CONFLICT DO NOTHING",
    )
    .bind(AUTOR_DE_PRUEBA)
    .execute(&dueno)
    .await
    .unwrap();
    dueno.close().await;
    Some(bd::conectar(&url, 8).await.unwrap())
}

/// Crea una empresa (crm_app puede insertar) y devuelve su id.
pub async fn empresa(pool: &PgPool) -> EmpresaId {
    let slug = format!("pub-{}", &Uuid::new_v4().simple().to_string()[..12]);
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(slug)
            .fetch_one(pool)
            .await
            .unwrap();
    EmpresaId::desde(id)
}

/// Crea una marca en la empresa, dentro de su transacción (la política la deja pasar).
pub async fn marca(pool: &PgPool, empresa: EmpresaId) -> MarcaId {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color)
         VALUES ($1, $2, 'ER', '#0035a6') RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("Escuela {}", Uuid::new_v4().simple()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    MarcaId::desde(id)
}

/// Registra un archivo en la empresa (solo el registro; los bytes no importan aquí) y devuelve su id.
pub async fn archivo(pool: &PgPool, empresa: EmpresaId) -> Uuid {
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella)
         VALUES ($1, 'x', 'image/png', 1, $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple()))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// La persona de prueba que `pool_migrado` crea y que firma como autor lo que arma [`carrusel`].
pub const AUTOR_DE_PRUEBA: Uuid = Uuid::from_u128(0xA0_70_12);

/// Un carrusel de `n` láminas con tres hashtags (el de la marca primero), listo para guardar en borrador.
pub fn carrusel(empresa: EmpresaId, marca: MarcaId, n: u16) -> PublicacionNueva {
    let laminas: Vec<Lamina> = (1..=n)
        .map(|o| Lamina::nueva(o, Some(&format!("Lámina {o}"))).unwrap())
        .collect();
    let regla = ReglaRed::nueva(Plataforma::Instagram, 5, 2200).unwrap();
    let hashtags = normalizar_hashtags(Some("#EscuelaRenaser"), &["Precios", "#Gestión"], &regla);
    let publicacion = Publicacion::nueva_borrador(
        Formato::Carrusel,
        Proporcion::Retrato,
        "Cómo fijar tu precio",
        "Tu precio dice quién eres.",
        hashtags,
        Laminas::nuevas(laminas).unwrap(),
        &ReglaLaminas::nueva(1, 10).unwrap(),
    )
    .unwrap();
    PublicacionNueva {
        id: PublicacionId::desde(Uuid::new_v4()),
        empresa,
        marca,
        autor: AUTOR_DE_PRUEBA,
        campana: None,
        publicacion,
        auditoria: None,
        avisos: vec![],
    }
}
