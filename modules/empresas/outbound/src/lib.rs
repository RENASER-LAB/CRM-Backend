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

    /// ¿PostgreSQL conoce esa zona horaria? Así no se guarda una zona que después no sirve para mostrar horas.
    async fn zona_existe(&self, zona: &ZonaHoraria) -> Result<(), ErrorGuardar> {
        let existe: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(zona.como_texto())
                .fetch_one(&self.pool)
                .await
                .map_err(error_almacen)?;
        if existe {
            Ok(())
        } else {
            Err(ErrorGuardar::ZonaHorariaDesconocida)
        }
    }

    /// Distingue por qué un `UPDATE … WHERE version = $n` no tocó nada: la empresa no existe o cambió.
    async fn por_que_no_se_edito(&self, id: EmpresaId) -> ErrorGuardar {
        match self.por_id(id).await {
            Ok(Some(_)) => ErrorGuardar::ConflictoVersion,
            Ok(None) => ErrorGuardar::NoExiste,
            Err(e) => ErrorGuardar::Almacen(e),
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
    /// Confirma la zona con [`Self::zona_existe`] e inserta; la base pone id, estado, versión y fecha.
    async fn crear(&self, n: &NuevaEmpresa) -> Result<Empresa, ErrorGuardar> {
        self.zona_existe(&n.zona_horaria).await?;
        let sql = concat!(
            "INSERT INTO empresas.empresas (nombre, slug, ruc, zona_horaria) VALUES ($1, $2, $3, $4) RETURNING ",
            columnas!(),
            ""
        );
        let fila: Fila = sqlx::query_as(sql)
            .bind(n.nombre.como_texto())
            .bind(n.slug.como_texto())
            .bind(n.ruc.as_ref().map(Ruc::como_texto))
            .bind(n.zona_horaria.como_texto())
            .fetch_one(&self.pool)
            .await
            .map_err(error_al_guardar)?;
        Ok(fila.a_empresa()?)
    }

    /// Un solo `UPDATE` que exige la versión y la sube; si no toca filas, [`Self::por_que_no_se_edito`].
    async fn editar(
        &self,
        id: EmpresaId,
        c: &CambiosEmpresa,
        version: Version,
    ) -> Result<Empresa, ErrorGuardar> {
        if let Some(zona) = &c.zona_horaria {
            self.zona_existe(zona).await?;
        }
        let sql = concat!(
            "UPDATE empresas.empresas SET
                nombre = COALESCE($2, nombre),
                ruc = CASE WHEN $3 THEN $4 ELSE ruc END,
                zona_horaria = COALESCE($5, zona_horaria),
                version = version + 1,
                actualizado_en = now()
             WHERE id = $1 AND version = $6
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
            None => Err(self.por_que_no_se_edito(id).await),
        }
    }

    /// Cambia el estado y sube la versión.
    /// Solo escribe si el estado de verdad cambia (`estado <> $2`): dos suspensiones a la vez suben la versión una
    /// sola vez. Si no tocó nada, devuelve la empresa como está, o [`ErrorGuardar::NoExiste`].
    async fn cambiar_estado(&self, id: EmpresaId, estado: EstadoEmpresa) -> Result<Empresa, ErrorGuardar> {
        let sql = concat!(
            "UPDATE empresas.empresas SET estado = $2, version = version + 1, actualizado_en = now()
             WHERE id = $1 AND estado <> $2 RETURNING ",
            columnas!(),
            ""
        );
        let fila: Option<Fila> = sqlx::query_as(sql)
            .bind(id.valor())
            .bind(estado.como_texto())
            .fetch_optional(&self.pool)
            .await
            .map_err(error_al_guardar)?;
        match fila {
            Some(f) => Ok(f.a_empresa()?),
            None => self.por_id(id).await?.ok_or(ErrorGuardar::NoExiste),
        }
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
