//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03).

use kernel::{Limite, MarcaId, Pagina, Permiso, RolId, UsuarioId, Version};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use usuarios_application::{
    AgregarPersona, CambiarPermisos, CambiarRol, FiltroMiembros, MiembroVista, PermisoVista,
    PermisosRolVista, RolVista,
};
use uuid::Uuid;

/// Cuerpo de `POST …/usuarios`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgregarDto {
    correo: String,
    nombre: String,
    rol_id: Uuid,
}

impl From<AgregarDto> for AgregarPersona {
    fn from(d: AgregarDto) -> Self {
        Self {
            correo: d.correo,
            nombre: d.nombre,
            rol_id: RolId::desde(d.rol_id),
        }
    }
}

/// Cuerpo de `PATCH …/usuarios/{usuario_id}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CambiarRolDto {
    version: i32,
    rol_id: Uuid,
}

impl From<CambiarRolDto> for CambiarRol {
    fn from(d: CambiarRolDto) -> Self {
        Self {
            version: Version(d.version),
            rol_id: RolId::desde(d.rol_id),
        }
    }
}

/// Cuerpo de `PUT …/roles/{rol_id}/permisos`: los códigos que el rol tendrá desde ahora, y la versión que se leyó.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CambiarPermisosDto {
    version: i32,
    permisos: Vec<String>,
}

impl From<CambiarPermisosDto> for CambiarPermisos {
    fn from(d: CambiarPermisosDto) -> Self {
        Self {
            version: Version(d.version),
            permisos: d.permisos,
        }
    }
}

/// Parámetros de `GET …/usuarios`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    estado: Option<String>,
    rol_id: Option<Uuid>,
    despues: Option<Uuid>,
    limite: Option<u16>,
}

impl From<FiltroDto> for FiltroMiembros {
    fn from(f: FiltroDto) -> Self {
        Self {
            estado: f.estado,
            rol_id: f.rol_id.map(RolId::desde),
            despues: f.despues.map(UsuarioId::desde),
            limite: Limite::desde(f.limite),
        }
    }
}

/// Un rol en la respuesta.
#[derive(Serialize)]
pub struct RolDto {
    id: Uuid,
    nombre: String,
    es_sistema: bool,
}

impl From<RolVista> for RolDto {
    fn from(r: RolVista) -> Self {
        Self {
            id: r.id.valor(),
            nombre: r.nombre,
            es_sistema: r.es_sistema,
        }
    }
}

/// Un permiso del catálogo en la respuesta.
#[derive(Serialize)]
pub struct PermisoDto {
    codigo: &'static str,
    descripcion: &'static str,
}

impl From<PermisoVista> for PermisoDto {
    fn from(p: PermisoVista) -> Self {
        Self {
            codigo: p.codigo,
            descripcion: p.descripcion,
        }
    }
}

/// Un rol con sus permisos en la respuesta. `editable` es falso para el Administrador.
#[derive(Serialize)]
pub struct PermisosRolDto {
    rol: RolDto,
    version: i32,
    permisos: Vec<Permiso>,
    editable: bool,
}

impl From<PermisosRolVista> for PermisosRolDto {
    fn from(p: PermisosRolVista) -> Self {
        Self {
            rol: p.rol.into(),
            version: p.version.0,
            permisos: p.permisos,
            editable: p.editable,
        }
    }
}

/// Una persona de la empresa en la respuesta.
#[derive(Serialize)]
pub struct MiembroDto {
    usuario_id: Uuid,
    correo: String,
    nombre: String,
    rol: RolDto,
    estado: &'static str,
    version: i32,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<MiembroVista> for MiembroDto {
    fn from(m: MiembroVista) -> Self {
        Self {
            usuario_id: m.usuario_id.valor(),
            correo: m.correo,
            nombre: m.nombre,
            rol: m.rol.into(),
            estado: m.estado,
            version: m.version.0,
            creado_en: m.creado_en,
        }
    }
}

/// Una página de personas y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<MiembroDto>,
    siguiente: Option<Uuid>,
}

impl From<Pagina<MiembroVista, UsuarioId>> for PaginaDto {
    fn from(p: Pagina<MiembroVista, UsuarioId>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(UsuarioId::valor),
        }
    }
}

/// Cuerpo de `PUT …/usuarios/{usuario_id}/marcas` y respuesta de sus dos rutas: los ids de las marcas de la persona. Vacío
/// es «sin restricción».
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MarcasDto {
    marcas: Vec<Uuid>,
}

impl From<MarcasDto> for Vec<MarcaId> {
    fn from(d: MarcasDto) -> Self {
        d.marcas.into_iter().map(MarcaId::desde).collect()
    }
}

impl From<Vec<MarcaId>> for MarcasDto {
    fn from(marcas: Vec<MarcaId>) -> Self {
        Self {
            marcas: marcas.into_iter().map(MarcaId::valor).collect(),
        }
    }
}
