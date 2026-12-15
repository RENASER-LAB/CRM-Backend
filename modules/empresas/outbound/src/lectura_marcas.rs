//! Lado de las consultas del adaptador de marcas: SQL directo que arma las vistas, sin pasar por la entidad del dominio.
//! Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila que la
//! escritura. Implementa [`LeerMarcas`]; no escribe nada (lo vigila `architecture-tests`). Lo que cambia datos está en
//! `escritura_marcas.rs`.

use crate::filas_marca::{FilaMarca, columnas_marca, leer_marca};
use empresas_application::MarcaVista;
use empresas_application::ports::outbound::LeerMarcas;
use empresas_domain::EstadoMarca;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;

/// Lectura de marcas en PostgreSQL.
#[derive(Clone)]
pub struct LecturaMarcasPg {
    pool: PgPool,
}

impl LecturaMarcasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerMarcas for LecturaMarcasPg {
    /// Una sola sentencia, la misma que carga la entidad ([`leer_marca`]), copiada a la vista.
    async fn ver(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaVista>, ErrorAlmacen> {
        leer_marca(&self.pool, empresa, id)
            .await?
            .map(FilaMarca::a_vista)
            .transpose()
    }

    /// Página por cursor (id mayor que `despues`) de las marcas de la empresa, con filtro opcional de estado. No se
    /// desordena si se crean marcas mientras se recorre.
    async fn listar(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMarca>,
        despues: Option<MarcaId>,
        limite: Limite,
    ) -> Result<Vec<MarcaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaMarca> = sqlx::query_as(concat!(
            "SELECT ",
            columnas_marca!(),
            " FROM empresas.marcas
             WHERE empresa_id = $1 AND ($2::text IS NULL OR estado = $2) AND ($3::uuid IS NULL OR id > $3)
             ORDER BY id LIMIT $4"
        ))
        .bind(empresa.valor())
        .bind(estado.map(EstadoMarca::como_texto))
        .bind(despues.map(MarcaId::valor))
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaMarca::a_vista).collect()
    }
}
