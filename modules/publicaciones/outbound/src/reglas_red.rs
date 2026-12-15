//! Las reglas por red de cada marca y formato (`publicaciones.reglas_red`): cargar la que usa `producir` y guardar la que
//! configura el cliente. Cada operación es una transacción corta fijada a su empresa ([`transaccion_de`]). Implementa
//! [`CargarReglaRed`] y [`GuardarReglaRed`].

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use publicaciones_application::ports::outbound::{CargarReglaRed, ErrorGuardarReglaRed, GuardarReglaRed};
use publicaciones_domain::{Formato, Plataforma, ReglaRed};
use sqlx::PgPool;

/// Nombre de la llave a `empresas.marcas`: si se viola, la marca no existe en la empresa.
const FK_MARCA: &str = "reglas_red_marca";

/// Los dos topes de una regla.
const SQL_CARGAR: &str = "SELECT max_hashtags, max_caracteres FROM publicaciones.reglas_red
    WHERE empresa_id = $1 AND marca_id = $2 AND plataforma = $3 AND formato = $4";

/// Crea la regla o cambia sus topes: repetir el pedido deja lo mismo.
const SQL_GUARDAR: &str = "INSERT INTO publicaciones.reglas_red (empresa_id, marca_id, plataforma, formato, max_hashtags, max_caracteres)
    VALUES ($1, $2, $3, $4, $5, $6)
    ON CONFLICT ON CONSTRAINT reglas_red_pk DO UPDATE
    SET max_hashtags = EXCLUDED.max_hashtags, max_caracteres = EXCLUDED.max_caracteres";

/// Reglas por red en PostgreSQL.
#[derive(Clone)]
pub struct ReglasRedPg {
    pool: PgPool,
}

impl ReglasRedPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl CargarReglaRed for ReglasRedPg {
    /// Lee los topes con [`SQL_CARGAR`] y vuelve a validarlos con [`ReglaRed::nueva`]: un valor que el dominio no acepta es un
    /// error del almacén. `None` si el cliente no configuró esa red; el tope nunca se inventa.
    async fn regla(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        plataforma: Plataforma,
        formato: Formato,
    ) -> Result<Option<ReglaRed>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(i16, i32)> = sqlx::query_as(SQL_CARGAR)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(plataforma.como_texto())
            .bind(formato.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let roto = |campo: &str| ErrorAlmacen::Interno(format!("regla de red con un dato roto en {campo}"));
        fila.map(|(hashtags, caracteres)| {
            let hashtags = usize::try_from(hashtags).map_err(|_| roto("max_hashtags"))?;
            let caracteres = usize::try_from(caracteres).map_err(|_| roto("max_caracteres"))?;
            ReglaRed::nueva(plataforma, hashtags, caracteres).map_err(|_| roto("max_caracteres"))
        })
        .transpose()
    }
}

impl GuardarReglaRed for ReglasRedPg {
    /// Guarda con [`SQL_GUARDAR`]. Un tope que no cabe en `smallint` o `integer` se rechaza antes de tocar la base; una
    /// marca que no existe en la empresa rompe la llave `reglas_red_marca`.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        formato: Formato,
        regla: &ReglaRed,
    ) -> Result<(), ErrorGuardarReglaRed> {
        let hashtags =
            i16::try_from(regla.max_hashtags()).map_err(|_| ErrorGuardarReglaRed::TopeFueraDeRango)?;
        let caracteres =
            i32::try_from(regla.max_caracteres()).map_err(|_| ErrorGuardarReglaRed::TopeFueraDeRango)?;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_GUARDAR)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(regla.plataforma().como_texto())
            .bind(formato.como_texto())
            .bind(hashtags)
            .bind(caracteres)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                if viola_foranea(&e, FK_MARCA) {
                    ErrorGuardarReglaRed::MarcaNoExiste
                } else {
                    ErrorGuardarReglaRed::Almacen(error_almacen(e))
                }
            })?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
