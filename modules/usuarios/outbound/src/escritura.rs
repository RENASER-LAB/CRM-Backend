//! Lado de los comandos del adaptador de usuarios: escribe membresías en PostgreSQL con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y
//! escribir esa empresa. Implementa [`GuardarMiembro`]; lo que solo lee está en `lectura.rs`.

use kernel::{EmpresaId, ErrorAlmacen, RolId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::{FromRow, PgConnection, PgPool};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{ErrorGuardar, GuardarMiembro};
use usuarios_domain::{Correo, EstadoMembresia, Miembro, NombrePersona, NuevoMiembro, Rol};
use uuid::Uuid;

/// Escribe una membresía (`INSERT` o `UPDATE` sin `RETURNING`) y devuelve cómo quedó, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con la persona y el rol.
macro_rules! miembro_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING empresa_id, usuario_id, rol_id, nombre, estado, version, creado_en) ",
            miembro_sql!("escrita")
        )
    };
}

/// Escritura de membresías en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraUsuariosPg {
    pool: PgPool,
}

impl EscrituraUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaMiembro {
    usuario_id: Uuid,
    email: String,
    nombre: String,
    rol_id: Uuid,
    rol_nombre: String,
    es_sistema: bool,
    estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaMiembro {
    /// Vuelve a validar lo que viene de la base: si no cumple las reglas, es un error interno.
    fn a_miembro(self) -> Result<Miembro, ErrorAlmacen> {
        let corrupto =
            |e: usuarios_domain::ErrorDato| ErrorAlmacen::Interno(format!("fila de miembro inválida: {e}"));
        Ok(Miembro {
            usuario_id: UsuarioId::desde(self.usuario_id),
            correo: Correo::nuevo(&self.email).map_err(corrupto)?,
            nombre: NombrePersona::nuevo(&self.nombre).map_err(corrupto)?,
            rol: Rol {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            estado: EstadoMembresia::desde_texto(&self.estado).map_err(corrupto)?,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Lee una membresía dentro de la transacción ya abierta.
async fn leer_miembro(
    con: &mut PgConnection,
    empresa: EmpresaId,
    usuario: UsuarioId,
) -> Result<Option<Miembro>, ErrorAlmacen> {
    let fila: Option<FilaMiembro> = sqlx::query_as(concat!(
        miembro_sql!("usuarios.membresias"),
        "AND m.usuario_id = $2"
    ))
    .bind(empresa.valor())
    .bind(usuario.valor())
    .fetch_optional(con)
    .await
    .map_err(error_almacen)?;
    fila.map(FilaMiembro::a_miembro).transpose()
}

/// Traduce el error de escribir una membresía por el nombre de su restricción.
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "membresias_unica") {
        ErrorGuardar::YaEsMiembro
    } else if viola_foranea(&e, "membresias_rol") {
        ErrorGuardar::RolNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarMiembro for EscrituraUsuariosPg {
    /// En una transacción: crea la persona si su correo es nuevo (si ya existe, la reutiliza sin tocar su fila, que es
    /// compartida entre empresas) y la suma a la empresa con el nombre que esta le da (issue #3), con un solo `INSERT`
    /// que ya devuelve la membresía armada. La base rechaza una segunda membresía y un rol de otra empresa.
    async fn agregar(
        &self,
        empresa: EmpresaId,
        n: &NuevoMiembro,
        rol: RolId,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let nuevo: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, $2)
             ON CONFLICT ON CONSTRAINT usuarios_email_unico DO NOTHING
             RETURNING id",
        )
        .bind(n.correo.como_texto())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let usuario: Uuid = match nuevo {
            Some(id) => id,
            None => sqlx::query_scalar("SELECT id FROM usuarios.usuarios WHERE email = $1")
                .bind(n.correo.como_texto())
                .fetch_one(&mut *tx)
                .await
                .map_err(error_almacen)?,
        };
        let fila: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
            "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)"
        ))
        .bind(empresa.valor())
        .bind(usuario)
        .bind(rol.valor())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaMiembro::a_miembro).transpose()?.ok_or_else(|| {
            ErrorGuardar::Almacen(ErrorAlmacen::Interno("membresía recién creada no aparece".into()))
        })
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y ya devuelve la membresía armada. Si no toca filas, lee con
    /// [`leer_miembro`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia).
    async fn cambiar_rol(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET rol_id = $3, version = version + 1, actualizado_en = now()
             WHERE empresa_id = $1 AND usuario_id = $2 AND version = $4"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(rol.valor())
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let resultado = match cambiada {
            Some(f) => Ok(f.a_miembro()?),
            None => match leer_miembro(&mut tx, empresa, usuario).await? {
                Some(_) => Err(ErrorGuardar::ConflictoVersion),
                None => Err(ErrorGuardar::NoExiste),
            },
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }

    /// Lleva la membresía al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no). La versión y la fecha
    /// solo se tocan si el estado de verdad cambia (`CASE WHEN estado <> $3`; en un `UPDATE`, el lado derecho ve la fila
    /// de antes): dos suspensiones a la vez suben la versión una sola vez y repetirla devuelve lo mismo. Si no hay
    /// fila, la persona no está en la empresa.
    async fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let actual: Option<FilaMiembro> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET
                version = CASE WHEN estado <> $3 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $3 THEN now() ELSE actualizado_en END,
                estado = $3
             WHERE empresa_id = $1 AND usuario_id = $2"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(estado.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        tx.commit().await.map_err(error_almacen)?;
        actual
            .map(FilaMiembro::a_miembro)
            .transpose()?
            .ok_or(ErrorGuardar::NoExiste)
    }
}
