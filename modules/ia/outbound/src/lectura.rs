//! Lectura de rutas (CQRS, `arquitectura.md` §8): una consulta SQL directa que une cada ruta con su conexión y devuelve
//! vistas, sin entidades del dominio. Implementa el puerto `LeerRutas`; lo usa `EjecutorIa`.

use ia_application::{ConexionVista, LeerRutas, RutaVista};
use ia_domain::{ConexionId, EstadoConexion, Metodo, Orden, Proveedor, TareaIa};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Las rutas de una tarea que valen para una marca o para toda la empresa, con su conexión.
const SQL_RUTAS: &str = "SELECT r.tarea, r.marca_id, r.orden, r.modelo,
        c.id AS conexion_id, c.proveedor, c.metodo, c.estado, c.cupo_vuelve_en, c.secreto_ref
    FROM ia.ia_rutas r
    JOIN ia.conexiones_ia c ON c.empresa_id = r.empresa_id AND c.id = r.conexion_id
    WHERE r.empresa_id = $1 AND r.tarea = $2 AND (r.marca_id IS NULL OR r.marca_id = $3)
    ORDER BY r.orden, r.marca_id NULLS LAST";

/// Una fila de [`SQL_RUTAS`].
#[derive(FromRow)]
struct FilaRuta {
    tarea: String,
    marca_id: Option<Uuid>,
    orden: i16,
    modelo: String,
    conexion_id: Uuid,
    proveedor: String,
    metodo: String,
    estado: String,
    cupo_vuelve_en: Option<OffsetDateTime>,
    secreto_ref: Option<String>,
}

impl FilaRuta {
    /// Pasa los textos de la base a los valores del dominio. Un valor que el CHECK de la base no permitiría es un dato roto:
    /// error interno que dice la columna, no el contenido.
    fn a_vista(self) -> Result<RutaVista, ErrorAlmacen> {
        let roto =
            |columna: &str| ErrorAlmacen::Interno(format!("ruta de IA con un valor roto en {columna}"));
        Ok(RutaVista {
            tarea: TareaIa::desde_texto(&self.tarea).ok_or_else(|| roto("tarea"))?,
            marca: self.marca_id.map(MarcaId::desde),
            orden: Orden::desde_numero(self.orden).ok_or_else(|| roto("orden"))?,
            modelo: self.modelo,
            conexion: ConexionVista {
                id: ConexionId::desde(self.conexion_id),
                proveedor: Proveedor::desde_texto(&self.proveedor).ok_or_else(|| roto("proveedor"))?,
                metodo: Metodo::desde_texto(&self.metodo).ok_or_else(|| roto("metodo"))?,
                estado: EstadoConexion::desde_texto(&self.estado).ok_or_else(|| roto("estado"))?,
                cupo_vuelve_en: self.cupo_vuelve_en,
                secreto_ref: self.secreto_ref,
            },
        })
    }
}

/// Las consultas de IA en PostgreSQL.
#[derive(Clone)]
pub struct LecturaIaPg {
    pool: PgPool,
}

impl LecturaIaPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerRutas for LecturaIaPg {
    /// Una transacción corta de la empresa (la seguridad por fila ya la limita) con [`SQL_RUTAS`].
    async fn rutas(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> Result<Vec<RutaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaRuta> = sqlx::query_as(SQL_RUTAS)
            .bind(empresa.valor())
            .bind(tarea.como_texto())
            .bind(marca.map(MarcaId::valor))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaRuta::a_vista).collect()
    }
}
