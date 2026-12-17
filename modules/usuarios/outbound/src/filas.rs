//! La fila de una membresía con su persona y su rol, que comparten los dos lados: los comandos la vuelven entidad y las
//! consultas, vista. Una sola forma de leerla ([`leer_fila`]) y una sola estructura.

use kernel::{EmpresaId, ErrorAlmacen, RolId, UsuarioId, Version};
use plataforma::bd::error_almacen;
use sqlx::{FromRow, PgConnection};
use time::OffsetDateTime;
use usuarios_application::MiembroVista;
use usuarios_application::RolVista;
use usuarios_domain::{
    Correo, ErrorDato, EstadoMembresia, Miembro, NombrePersona, Rol, es_rol_administrador,
};
use uuid::Uuid;

/// Una membresía con su persona y su rol, tal como la devuelve `miembro_sql!`.
#[derive(FromRow)]
pub(crate) struct FilaMiembro {
    pub(crate) usuario_id: Uuid,
    email: String,
    nombre: String,
    pub(crate) rol_id: Uuid,
    rol_nombre: String,
    es_sistema: bool,
    pub(crate) estado: String,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaMiembro {
    /// ¿El rol que tiene esta fila es el de Administrador? ([`es_rol_administrador`], con los datos de la base).
    pub(crate) fn es_administrador(&self) -> bool {
        es_rol_administrador(&self.rol_nombre, self.es_sistema)
    }

    /// El estado, comprobado: si no es uno de los conocidos, es un error interno y no un dato válido.
    fn estado(&self) -> Result<EstadoMembresia, ErrorAlmacen> {
        EstadoMembresia::desde_texto(&self.estado).map_err(corrupto)
    }

    /// Para los comandos: vuelve a validar lo que viene de la base y arma la entidad.
    pub(crate) fn a_miembro(self) -> Result<Miembro, ErrorAlmacen> {
        let estado = self.estado()?;
        Ok(Miembro {
            usuario_id: UsuarioId::desde(self.usuario_id),
            correo: Correo::nuevo(&self.email).map_err(corrupto)?,
            nombre: NombrePersona::nuevo(&self.nombre).map_err(corrupto)?,
            rol: Rol {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            estado,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }

    /// Para las consultas: copia los textos de la base. Solo el estado se comprueba.
    pub(crate) fn a_vista(self) -> Result<MiembroVista, ErrorAlmacen> {
        let estado = self.estado()?.como_texto();
        Ok(MiembroVista {
            usuario_id: UsuarioId::desde(self.usuario_id),
            correo: self.email,
            nombre: self.nombre,
            rol: RolVista {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            estado,
            version: Version(self.version),
            creado_en: self.creado_en,
        })
    }
}

/// Error de una fila que no cumple las reglas del dominio: interno, no un dato válido.
fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de miembro inválida: {e}"))
}

/// Lee la fila de una membresía dentro de la transacción ya abierta. La usan `miembro` (consulta) y `cambiar_rol`
/// (comando, para decir si no existe o si cambió la versión).
pub(crate) async fn leer_fila(
    con: &mut PgConnection,
    empresa: EmpresaId,
    usuario: UsuarioId,
) -> Result<Option<FilaMiembro>, ErrorAlmacen> {
    sqlx::query_as(concat!(
        miembro_sql!("usuarios.membresias"),
        "AND m.usuario_id = $2"
    ))
    .bind(empresa.valor())
    .bind(usuario.valor())
    .fetch_optional(con)
    .await
    .map_err(error_almacen)
}
