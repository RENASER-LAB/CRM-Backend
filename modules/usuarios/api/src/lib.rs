//! Lo único del módulo de usuarios que otros módulos pueden usar. El módulo de identidad lo usa para reconocer a quien
//! inicia sesión (spec 003).

use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, Membresia, Permiso, RolId, UsuarioId};
use std::future::Future;

/// Una persona del equipo de una empresa, con el nombre que esa empresa le puso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaConPermiso {
    pub id: UsuarioId,
    pub nombre: String,
}

/// Cuántas personas devuelve [`ConsultaPersonas::con_permiso`] como máximo.
pub const TOPE_CON_PERMISO: usize = 500;

/// Consultas sobre las personas del CRM. La implementa el caso de uso de usuarios y la conecta `apps/api`.
pub trait ConsultaPersonas: Send + Sync {
    /// La persona con ese correo (ya normalizado en minúsculas), si existe.
    fn por_correo(
        &self,
        correo: &str,
    ) -> impl Future<Output = Result<Option<UsuarioId>, ErrorAlmacen>> + Send;
    /// Todas sus membresías, en todas sus empresas, con su rol y si están activas.
    fn membresias(
        &self,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Vec<Membresia>, ErrorAlmacen>> + Send;
    /// Las personas con membresía activa en la empresa (y no bloqueadas) cuyo rol tiene ese permiso, por nombre y hasta
    /// [`TOPE_CON_PERMISO`]. Sirve para saber a quién se le puede pasar un chat. No decide permisos: quien llama ya los
    /// comprobó.
    fn con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> impl Future<Output = Result<Vec<PersonaConPermiso>, ErrorAlmacen>> + Send;

    /// Las personas activas de la empresa con ese rol (por nombre), hasta [`TOPE_DESTINATARIOS`], ordenadas por id. Sirve
    /// para avisar por correo a un rol (spec 014: Coordinación de marketing). No decide permisos: quien la llama ya lo hizo.
    fn miembros_con_rol(
        &self,
        empresa: EmpresaId,
        rol: &str,
    ) -> impl Future<Output = Result<Vec<Destinatario>, ErrorAlmacen>> + Send;
    /// Las marcas de la empresa que ve esa persona (spec 019): todas, o solo las que le asignaron. El Administrador y
    /// Gerencia ven todas siempre; quien no tiene marcas asignadas también (asignar sirve para restringir). Si la persona no
    /// es de la empresa devuelve [`MarcasVisibles::Solo`] vacío: se niega por defecto. No decide permisos: la usan los
    /// módulos con algo que lleva marca (publicaciones, chats, seguimiento) para filtrar lo que ya tienen permiso de ver.
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
    /// Lo mismo de varias personas a la vez (issue #49): una pareja por cada persona pedida, en el orden en que se pidieron. El
    /// servicio de usuarios lo resuelve en una sola lectura de la base, más la de las marcas activas de la empresa si alguna
    /// tiene marcas asignadas, sin importar cuántas sean; por defecto pregunta una por una con [`Self::marcas_visibles`].
    fn marcas_visibles_de(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> impl Future<Output = Result<Vec<(UsuarioId, MarcasVisibles)>, ErrorAlmacen>> + Send {
        async move {
            let mut vistas = Vec::with_capacity(usuarios.len());
            for usuario in usuarios {
                vistas.push((*usuario, self.marcas_visibles(empresa, *usuario).await?));
            }
            Ok(vistas)
        }
    }
}

/// Cuántas personas devuelve como máximo [`ConsultaPersonas::miembros_con_rol`]: un aviso nunca sale a una lista sin tope.
pub const TOPE_DESTINATARIOS: u16 = 200;

/// A quién se le manda un aviso: la persona, su correo y el nombre con que la conoce esa empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destinatario {
    pub usuario: UsuarioId,
    pub correo: String,
    pub nombre: String,
}

/// Comandos que otros módulos pueden pedirle a usuarios. La implementa el servicio de comandos de usuarios y la conecta
/// `apps/api`, sin eventos: al crear una empresa se piden sus roles base.
pub trait AsegurarRolesBase: Send + Sync {
    /// Deja la empresa con los 5 roles base (del sistema). Es idempotente: los que ya tiene no se tocan ni se repiten,
    /// así que se puede reintentar sin duplicar nada. La empresa tiene que existir. No decide permisos: quien la llama
    /// ya los comprobó.
    fn asegurar_roles_base(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Los roles de una empresa por su id (spec 025): el módulo `ia` guarda a qué roles se entrega cada documento y, al buscar,
/// filtra por el rol de la persona en cuyo nombre trabaja el agente. La implementa el caso de uso de consultas de usuarios y
/// la conecta `apps/api`. No decide permisos: quien la llama ya lo hizo.
pub trait RolesDeEmpresa: Send + Sync {
    /// Los ids de todos los roles de la empresa (base y propios). Vacío si la empresa no tiene roles.
    fn ids_de_roles(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<RolId>, ErrorAlmacen>> + Send;

    /// El rol de la persona en la empresa, solo si su membresía está activa. `None` si no es de la empresa o está
    /// suspendida: sin rol no se le entrega ningún documento («sin filas, nadie»).
    fn rol_activo(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<Option<RolId>, ErrorAlmacen>> + Send;
}
