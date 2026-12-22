//! La fila de `empresas.marcas`, que comparten los dos lados: los comandos la vuelven entidad y las consultas, vista.
//! Una sola estructura y una sola forma de leerla ([`leer_en`] y [`leer_marca`]).

use empresas_application::MarcaVista;
use empresas_domain::{
    ColorMarca, ErrorDato, EstadoMarca, HashtagMarca, Marca, Nombre, NombreCorto, PlantillaRender,
};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, Version};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Columnas que se leen siempre de una marca. Macro para armar el SQL con `concat!` y que quede fijo al compilar.
macro_rules! columnas_marca {
    () => {
        "id, empresa_id, nombre, nombre_corto, color, hashtag, plantilla_render, estado, version, creado_en"
    };
}
pub(crate) use columnas_marca;

/// Lo que devuelve un `UPDATE … RETURNING` de marcas con los valores de ANTES (`old.`, PostgreSQL 18) además de los de ahora, para
/// anotar qué cambió. Va con [`columnas_marca`] y se lee como `auditoria::CambioMarca`.
macro_rules! con_antes_marca {
    () => {
        concat!(
            "old.nombre AS antes_nombre, old.nombre_corto AS antes_nombre_corto, old.color AS antes_color, \
             old.hashtag AS antes_hashtag, old.plantilla_render AS antes_plantilla_render, old.estado AS antes_estado, ",
            $crate::marcas::filas::columnas_marca!()
        )
    };
}
pub(crate) use con_antes_marca;

/// Una fila de `empresas.marcas`, tal como la devuelve la base.
#[derive(FromRow)]
pub(crate) struct FilaMarca {
    pub(super) id: Uuid,
    pub(super) empresa_id: Uuid,
    pub(super) nombre: String,
    pub(super) nombre_corto: String,
    pub(super) color: String,
    pub(super) hashtag: Option<String>,
    pub(super) plantilla_render: Option<String>,
    pub(super) estado: String,
    pub(super) version: i32,
    pub(super) creado_en: OffsetDateTime,
}

/// Error de una fila que no cumple las reglas del dominio: interno, no un dato válido.
fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de marca inválida: {e}"))
}

impl FilaMarca {
    /// El estado, comprobado: si no es uno de los dos conocidos, es un error interno.
    fn estado(&self) -> Result<EstadoMarca, ErrorAlmacen> {
        EstadoMarca::desde_texto(&self.estado).map_err(corrupto)
    }

    /// Para los comandos: vuelve a validar todo lo que viene de la base y arma la entidad.
    pub(crate) fn a_marca(self) -> Result<Marca, ErrorAlmacen> {
        let estado = self.estado()?;
        Ok(Marca::reconstruir(
            MarcaId::desde(self.id),
            EmpresaId::desde(self.empresa_id),
            Nombre::nuevo(&self.nombre).map_err(corrupto)?,
            NombreCorto::nuevo(&self.nombre_corto).map_err(corrupto)?,
            ColorMarca::nuevo(&self.color).map_err(corrupto)?,
            self.hashtag
                .as_deref()
                .map(HashtagMarca::nuevo)
                .transpose()
                .map_err(corrupto)?,
            self.plantilla_render
                .as_deref()
                .map(PlantillaRender::nuevo)
                .transpose()
                .map_err(corrupto)?,
            estado,
            Version(self.version),
            self.creado_en,
        ))
    }

    /// Para las consultas: copia los textos de la base. Solo el estado se comprueba.
    pub(crate) fn a_vista(self) -> Result<MarcaVista, ErrorAlmacen> {
        let estado = self.estado()?.como_texto();
        Ok(MarcaVista {
            id: MarcaId::desde(self.id),
            empresa: EmpresaId::desde(self.empresa_id),
            nombre: self.nombre,
            nombre_corto: self.nombre_corto,
            color: self.color,
            hashtag: self.hashtag,
            plantilla_render: self.plantilla_render,
            estado,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Lee una marca de la empresa dentro de una transacción ya fijada a ella: la sentencia de [`leer_marca`] y la que usa
/// `editar` para decir por qué no tocó nada.
pub(crate) async fn leer_en(
    con: &mut PgConnection,
    empresa: EmpresaId,
    id: MarcaId,
) -> Result<Option<FilaMarca>, ErrorAlmacen> {
    sqlx::query_as(concat!(
        "SELECT ",
        columnas_marca!(),
        " FROM empresas.marcas WHERE empresa_id = $1 AND id = $2"
    ))
    .bind(empresa.valor())
    .bind(id.valor())
    .fetch_optional(con)
    .await
    .map_err(error_almacen)
}

/// Lee una marca en su propia transacción fijada a la empresa: la usan `CargarMarca::por_id` (comando) y
/// `LeerMarcas::ver` (consulta).
pub(crate) async fn leer_marca(
    pool: &PgPool,
    empresa: EmpresaId,
    id: MarcaId,
) -> Result<Option<FilaMarca>, ErrorAlmacen> {
    let mut tx = transaccion_de(pool, empresa).await?;
    let fila = leer_en(&mut tx, empresa, id).await?;
    tx.commit().await.map_err(error_almacen)?;
    Ok(fila)
}
