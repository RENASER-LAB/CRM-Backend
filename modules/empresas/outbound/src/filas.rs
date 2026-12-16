//! La fila de `empresas.empresas`, que comparten los dos lados: los comandos la vuelven entidad y las consultas, vista.
//! Una sola estructura y una sola forma de leerla ([`leer_fila`]).

use empresas_application::EmpresaVista;
use empresas_domain::{Empresa, ErrorDato, EstadoEmpresa, Nombre, Ruc, Slug, ZonaHoraria};
use kernel::{EmpresaId, ErrorAlmacen, Version};
use plataforma::bd::error_almacen;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Una fila de `empresas.empresas`, tal como la devuelve la base.
#[derive(FromRow)]
pub(crate) struct Fila {
    pub(crate) id: Uuid,
    pub(crate) nombre: String,
    pub(crate) slug: String,
    pub(crate) ruc: Option<String>,
    pub(crate) zona_horaria: String,
    pub(crate) estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

/// Error de una fila que no cumple las reglas del dominio: interno, no un dato válido.
fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de empresa inválida: {e}"))
}

impl Fila {
    /// El estado, comprobado: si no es uno de los dos conocidos, es un error interno.
    fn estado(&self) -> Result<EstadoEmpresa, ErrorAlmacen> {
        EstadoEmpresa::desde_texto(&self.estado).map_err(corrupto)
    }

    /// Para los comandos: vuelve a validar todo lo que viene de la base y arma la entidad.
    pub(crate) fn a_empresa(self) -> Result<Empresa, ErrorAlmacen> {
        let estado = self.estado()?;
        Ok(Empresa::reconstruir(
            EmpresaId::desde(self.id),
            Nombre::nuevo(&self.nombre).map_err(corrupto)?,
            Slug::nuevo(&self.slug).map_err(corrupto)?,
            self.ruc
                .as_deref()
                .map(Ruc::nuevo)
                .transpose()
                .map_err(corrupto)?,
            ZonaHoraria::nueva(&self.zona_horaria).map_err(corrupto)?,
            estado,
            Version(self.version),
            self.creado_en,
        ))
    }

    /// Para las consultas: copia los textos de la base. Solo el estado se comprueba.
    pub(crate) fn a_vista(self) -> Result<EmpresaVista, ErrorAlmacen> {
        let estado = self.estado()?.como_texto();
        Ok(EmpresaVista {
            id: EmpresaId::desde(self.id),
            nombre: self.nombre,
            slug: self.slug,
            ruc: self.ruc,
            zona_horaria: self.zona_horaria,
            estado,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Lee una empresa por su id: la sentencia que usan `CargarEmpresa::por_id` (comando) y `LeerEmpresas::ver` (consulta).
pub(crate) async fn leer_fila(pool: &PgPool, id: EmpresaId) -> Result<Option<Fila>, ErrorAlmacen> {
    sqlx::query_as(concat!(
        "SELECT ",
        columnas!(),
        " FROM empresas.empresas WHERE id = $1"
    ))
    .bind(id.valor())
    .fetch_optional(pool)
    .await
    .map_err(error_almacen)
}
