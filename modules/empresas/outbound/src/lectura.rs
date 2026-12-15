//! Lado de las consultas del adaptador de empresas: SQL directo que arma las vistas, sin pasar por la entidad del
//! dominio. Implementa [`LeerEmpresas`]; no escribe nada (lo vigila `architecture-tests`). Lo que cambia datos está en
//! `escritura.rs`.

use empresas_application::EmpresaVista;
use empresas_application::ports::outbound::LeerEmpresas;
use empresas_domain::EstadoEmpresa;
use kernel::{EmpresaId, ErrorAlmacen, Limite, Version};
use plataforma::bd::error_almacen;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Lectura de empresas en PostgreSQL.
#[derive(Clone)]
pub struct LecturaEmpresasPg {
    pool: PgPool,
}

impl LecturaEmpresasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Una fila de `empresas.empresas`, tal como la devuelve la base.
#[derive(FromRow)]
struct FilaVista {
    id: Uuid,
    nombre: String,
    slug: String,
    ruc: Option<String>,
    zona_horaria: String,
    estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaVista {
    /// Arma la vista con los textos de la base. Solo el estado se comprueba (con [`EstadoEmpresa::desde_texto`]) para
    /// que sea uno de los dos conocidos; si no lo es, es un error interno, no un dato válido.
    fn a_vista(self) -> Result<EmpresaVista, ErrorAlmacen> {
        let estado = EstadoEmpresa::desde_texto(&self.estado)
            .map_err(|e| ErrorAlmacen::Interno(format!("fila de empresa inválida: {e}")))?;
        Ok(EmpresaVista {
            id: EmpresaId::desde(self.id),
            nombre: self.nombre,
            slug: self.slug,
            ruc: self.ruc,
            zona_horaria: self.zona_horaria,
            estado: estado.como_texto(),
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

impl LeerEmpresas for LecturaEmpresasPg {
    /// Una sola sentencia con las columnas de la vista.
    async fn ver(&self, id: EmpresaId) -> Result<Option<EmpresaVista>, ErrorAlmacen> {
        let sql = concat!("SELECT ", columnas!(), " FROM empresas.empresas WHERE id = $1");
        let fila: Option<FilaVista> = sqlx::query_as(sql)
            .bind(id.valor())
            .fetch_optional(&self.pool)
            .await
            .map_err(error_almacen)?;
        fila.map(FilaVista::a_vista).transpose()
    }

    /// Página por cursor (id mayor que `despues`), que no se desordena si se crean empresas mientras se recorre.
    async fn listar(
        &self,
        estado: Option<EstadoEmpresa>,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> Result<Vec<EmpresaVista>, ErrorAlmacen> {
        let sql = concat!(
            "SELECT ",
            columnas!(),
            " FROM empresas.empresas
             WHERE ($1::text IS NULL OR estado = $1) AND ($2::uuid IS NULL OR id > $2)
             ORDER BY id LIMIT $3"
        );
        let filas: Vec<FilaVista> = sqlx::query_as(sql)
            .bind(estado.map(EstadoEmpresa::como_texto))
            .bind(despues.map(EmpresaId::valor))
            .bind(i64::from(limite.valor()) + 1)
            .fetch_all(&self.pool)
            .await
            .map_err(error_almacen)?;
        filas.into_iter().map(FilaVista::a_vista).collect()
    }
}
