//! Adaptador de salida de empresas: guarda y lee en PostgreSQL con SQLx (esquema `empresas`). Implementa los puertos
//! de `empresas-application` y traduce los errores de la base a los del puerto.

use empresas_application::ports::outbound::{BuscarEmpresas, ErrorGuardar, GuardarEmpresa};
use empresas_domain::{CambiosEmpresa, Empresa, EstadoEmpresa, Nombre, NuevaEmpresa, Ruc, Slug, ZonaHoraria};
use kernel::{EmpresaId, ErrorAlmacen, Limite, Version};
use plataforma::bd::{error_almacen, viola_unica};
use sqlx::migrate::Migrator;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Las migraciones del módulo. `apps/api` las corre al arrancar con [`plataforma::bd::migrar`].
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "empresas";

/// Columnas que se leen siempre. Es un macro para armar el SQL con `concat!` y que quede fijo al compilar: sqlx 0.9
/// solo acepta SQL `&'static str`, así no se cuela texto del usuario en una consulta.
macro_rules! columnas {
    () => {
        "id, nombre, slug, ruc, zona_horaria, estado, version, creado_en"
    };
}

/// Repositorio de empresas en PostgreSQL.
#[derive(Clone)]
pub struct RepoEmpresasPg {
    pool: PgPool,
}

impl RepoEmpresasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// ¿PostgreSQL conoce esa zona horaria? Solo se pregunta cuando una edición no tocó nada y hay que decir por qué.
    async fn zona_existe(&self, zona: &ZonaHoraria) -> Result<bool, ErrorAlmacen> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
            .bind(zona.como_texto())
            .fetch_one(&self.pool)
            .await
            .map_err(error_almacen)
    }

    /// Distingue por qué un `UPDATE … WHERE version = $n` no tocó nada, en este orden: la empresa no existe, la zona
    /// horaria que se pidió no existe, o la versión cambió.
    async fn por_que_no_se_edito(
        &self,
        id: EmpresaId,
        zona: Option<&ZonaHoraria>,
    ) -> Result<ErrorGuardar, ErrorAlmacen> {
        if self.por_id(id).await?.is_none() {
            return Ok(ErrorGuardar::NoExiste);
        }
        match zona {
            Some(z) if !self.zona_existe(z).await? => Ok(ErrorGuardar::ZonaHorariaDesconocida),
            _ => Ok(ErrorGuardar::ConflictoVersion),
        }
    }
}

/// Una fila de `empresas.empresas`, tal como la devuelve la base.
#[derive(FromRow)]
struct Fila {
    id: Uuid,
    nombre: String,
    slug: String,
    ruc: Option<String>,
    zona_horaria: String,
    estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

impl Fila {
    /// Vuelve a validar lo que viene de la base: si algo no cumple las reglas, es un error interno, no un dato válido.
    fn a_empresa(self) -> Result<Empresa, ErrorAlmacen> {
        let corrupto =
            |e: empresas_domain::ErrorDato| ErrorAlmacen::Interno(format!("fila de empresa inválida: {e}"));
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
            EstadoEmpresa::desde_texto(&self.estado).map_err(corrupto)?,
            Version(self.version),
            self.creado_en,
        ))
    }
}

/// Traduce el error de escribir: slug o RUC repetidos por su restricción única; lo demás, con [`error_almacen`].
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "empresas_slug_unico") {
        ErrorGuardar::SlugRepetido
    } else if viola_unica(&e, "empresas_ruc_unico") {
        ErrorGuardar::RucRepetido
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarEmpresa for RepoEmpresasPg {
    /// Un solo `INSERT … SELECT … WHERE EXISTS` que solo inserta si PostgreSQL conoce la zona horaria (así no se guarda
    /// una zona que después no sirve para mostrar horas); la base pone id, estado, versión y fecha. Si no inserta
    /// ninguna fila, es porque la zona no existe.
    async fn crear(&self, n: &NuevaEmpresa) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "INSERT INTO empresas.empresas (nombre, slug, ruc, zona_horaria)
             SELECT $1::text, $2::text, $3::text, $4::text
             WHERE EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $4::text)
             RETURNING ",
            columnas!(),
            ""
        );
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(n.nombre.como_texto())
            .bind(n.slug.como_texto())
            .bind(n.ruc.as_ref().map(Ruc::como_texto))
            .bind(n.zona_horaria.como_texto())
            .fetch_optional(&self.pool)
            .await
            .map_err(error_al_guardar)?;
        Ok(fila.ok_or(ErrorGuardar::ZonaHorariaDesconocida)?.a_empresa()?)
    }

    /// Un solo `UPDATE` que exige la versión y, si cambia la zona, que PostgreSQL la conozca; sube la versión. Si no
    /// toca filas, [`Self::por_que_no_se_edito`] dice por qué (solo en ese camino hay más sentencias).
    async fn editar(
        &self,
        id: EmpresaId,
        c: &CambiosEmpresa,
        version: Version,
    ) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "UPDATE empresas.empresas SET
                nombre = COALESCE($2, nombre),
                ruc = CASE WHEN $3 THEN $4 ELSE ruc END,
                zona_horaria = COALESCE($5, zona_horaria),
                version = version + 1,
                actualizado_en = now()
             WHERE id = $1 AND version = $6
               AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $5::text))
             RETURNING ",
            columnas!(),
            ""
        );
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(id.valor())
            .bind(c.nombre.as_ref().map(Nombre::como_texto))
            .bind(c.ruc.is_some())
            .bind(c.ruc.as_ref().and_then(|r| r.as_ref().map(Ruc::como_texto)))
            .bind(c.zona_horaria.as_ref().map(ZonaHoraria::como_texto))
            .bind(version.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(error_al_guardar)?;
        match fila {
            Some(f) => Ok(f.a_empresa()?),
            None => Err(self.por_que_no_se_edito(id, c.zona_horaria.as_ref()).await?),
        }
    }

    /// Lleva la empresa al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no). La versión y la fecha
    /// solo se tocan si el estado de verdad cambia (`CASE WHEN estado <> $2`; en un `UPDATE`, el lado derecho ve la fila
    /// de antes): dos suspensiones a la vez suben la versión una sola vez y repetirla devuelve lo mismo. Sin fila,
    /// [`ErrorGuardar::NoExiste`].
    async fn cambiar_estado(&self, id: EmpresaId, estado: EstadoEmpresa) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "UPDATE empresas.empresas SET
                version = CASE WHEN estado <> $2 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $2 THEN now() ELSE actualizado_en END,
                estado = $2
             WHERE id = $1 RETURNING ",
            columnas!(),
            ""
        );
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(id.valor())
            .bind(estado.como_texto())
            .fetch_optional(&self.pool)
            .await
            .map_err(error_al_guardar)?;
        Ok(fila.ok_or(ErrorGuardar::NoExiste)?.a_empresa()?)
    }
}

impl BuscarEmpresas for RepoEmpresasPg {
    async fn por_id(&self, id: EmpresaId) -> Result<Option<Empresa>, ErrorAlmacen> {
        let sql = concat!("SELECT ", columnas!(), " FROM empresas.empresas WHERE id = $1");
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(id.valor())
            .fetch_optional(&self.pool)
            .await
            .map_err(error_almacen)?;
        fila.map(Fila::a_empresa).transpose()
    }

    /// Página por cursor (id mayor que `despues`), que no se desordena si se crean empresas mientras se recorre.
    async fn listar(
        &self,
        estado: Option<EstadoEmpresa>,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> Result<Vec<Empresa>, ErrorAlmacen> {
        let sql = concat!(
            "SELECT ",
            columnas!(),
            " FROM empresas.empresas
             WHERE ($1::text IS NULL OR estado = $1) AND ($2::uuid IS NULL OR id > $2)
             ORDER BY id LIMIT $3"
        );
        let filas: Vec<Fila> = sqlx::query_as(sql)
            .bind(estado.map(EstadoEmpresa::como_texto))
            .bind(despues.map(EmpresaId::valor))
            .bind(i64::from(limite.valor()) + 1)
            .fetch_all(&self.pool)
            .await
            .map_err(error_almacen)?;
        filas.into_iter().map(Fila::a_empresa).collect()
    }
}
