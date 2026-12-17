//! Las claves foráneas a personas de publicaciones (issue #46): `autor_id` y `revisor_id` apuntan a `usuarios.usuarios`, así
//! que la base rechaza un id que no es una persona. Contra PostgreSQL 18 de prueba; sin `TEST_DATABASE_URL*` se salta, salvo con
//! `EXIGIR_BD=1`. Cada caso va por SQL directo (la restricción la hace la base, no el código) y el del autor también por el
//! puerto de escritura.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{AUTOR_DE_PRUEBA, carrusel, empresa, marca, pool_migrado};
use publicaciones_application::ports::outbound::GuardarPublicacion;
use publicaciones_outbound::EscrituraPublicacionesPg;
use sqlx::PgPool;
use uuid::Uuid;

/// ¿El error es una clave foránea rota (23503) de la restricción `nombre`?
fn rompe(e: &sqlx::Error, nombre: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") && d.constraint() == Some(nombre))
}

/// Una persona nueva, como la que crea el módulo de usuarios al registrar a alguien.
async fn persona(pool: &PgPool) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona de prueba') RETURNING id",
    )
    .bind(format!("p-{}@prueba.test", Uuid::new_v4().simple()))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// `autor_id` rechaza una persona inventada por el puerto de escritura y por SQL (`publicaciones_autor`) y acepta la real.
#[tokio::test]
async fn el_autor_de_una_publicacion_tiene_que_ser_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let (e, escritura) = (
        empresa(&pool).await,
        EscrituraPublicacionesPg::nuevo(pool.clone()),
    );
    let m = marca(&pool, e).await;

    // Por el puerto: un autor inventado no guarda nada.
    let mut mala = carrusel(e, m, 1);
    mala.autor = Uuid::new_v4();
    assert!(escritura.guardar(&mala).await.is_err());
    // Por SQL directo, la base dice cuál restricción rompió.
    let mut tx = plataforma::bd::transaccion_de(&pool, e).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO publicaciones.publicaciones (empresa_id, marca_id, autor_id, formato, origen, proporcion, titulo, texto, destino, estado)
         VALUES ($1, $2, $3, 'imagen', 'ia', 'cuadrada', 't', 't', 'ninguno', 'borrador')",
    )
    .bind(e.valor())
    .bind(m.valor())
    .bind(Uuid::new_v4())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert!(rompe(&r, "publicaciones_autor"), "{r:?}");
    drop(tx);

    // Con una persona real (la de las pruebas) sí se guarda.
    let buena = carrusel(e, m, 1);
    assert_eq!(buena.autor, AUTOR_DE_PRUEBA);
    assert!(escritura.guardar(&buena).await.unwrap());
}

/// `revisor_id` rechaza una persona inventada (`publicacion_revisiones_revisor`) y acepta una real.
#[tokio::test]
async fn el_revisor_de_una_revision_tiene_que_ser_una_persona_que_existe() {
    let Some(pool) = pool_migrado().await else { return };
    let (e, escritura) = (
        empresa(&pool).await,
        EscrituraPublicacionesPg::nuevo(pool.clone()),
    );
    let m = marca(&pool, e).await;
    let nueva = carrusel(e, m, 1);
    assert!(escritura.guardar(&nueva).await.unwrap());
    let real = persona(&pool).await;

    for (revisor, esperado) in [(Uuid::new_v4(), false), (real, true)] {
        let mut tx = plataforma::bd::transaccion_de(&pool, e).await.unwrap();
        let r = sqlx::query(
            "INSERT INTO publicaciones.publicacion_revisiones (empresa_id, publicacion_id, revisor_id, decision, enviada_en, decidida_en)
             VALUES ($1, $2, $3, 'aprobada', now(), now())",
        )
        .bind(e.valor())
        .bind(nueva.id.valor())
        .bind(revisor)
        .execute(&mut *tx)
        .await;
        match (r, esperado) {
            (Ok(_), true) => tx.commit().await.unwrap(),
            (Err(err), false) => assert!(rompe(&err, "publicacion_revisiones_revisor"), "{err:?}"),
            (r, _) => panic!("revisor {revisor}: {r:?}"),
        }
    }
}
