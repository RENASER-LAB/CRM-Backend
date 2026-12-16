//! Quién hace el pedido y qué puede hacer. Lo arma el módulo de identidad con la sesión de Keycloak; los casos de uso
//! de empresas y usuarios lo reciben y deciden el permiso con estas reglas puras (ARCH-02, spec 003).

use crate::EmpresaId;
use crate::UsuarioId;

/// El rol de una empresa que maneja a sus personas (uno de los roles base).
pub const ROL_ADMINISTRADOR: &str = "Administrador";

/// La pertenencia del actor a una empresa: con qué rol y si está activa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membresia {
    pub empresa: EmpresaId,
    pub rol: String,
    pub activa: bool,
}

/// La persona que hace el pedido. `usuario` es `None` si su cuenta de Keycloak no está enlazada a ninguna persona del
/// CRM (por ejemplo, un admin-plataforma que no trabaja en ninguna empresa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub usuario: Option<UsuarioId>,
    pub admin_plataforma: bool,
    pub membresias: Vec<Membresia>,
}

/// La respuesta a «¿puede?». `Oculto` es para lo que no debe saber ni que existe: se responde como «no existe» (404).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acceso {
    Permitido,
    SinPermiso,
    Oculto,
}

impl Acceso {
    /// Deja en las trazas cada negación, con quién y sobre qué empresa, nunca el token (FR-009); el id del pedido lo
    /// pone el span de plataforma. Devuelve el mismo acceso, para encadenarlo en los casos de uso.
    pub fn registrar(self, actor: &Actor, empresa: Option<EmpresaId>) -> Self {
        let motivo = match self {
            Self::Permitido => return self,
            Self::SinPermiso => "sin_permiso",
            Self::Oculto => "oculta",
        };
        tracing::info!(
            motivo,
            usuario = ?actor.usuario.map(UsuarioId::valor),
            admin_plataforma = actor.admin_plataforma,
            empresa = ?empresa.map(EmpresaId::valor),
            "acceso negado"
        );
        self
    }
}

impl Actor {
    /// Su membresía activa en la empresa, si la tiene.
    fn membresia_activa(&self, empresa: EmpresaId) -> Option<&Membresia> {
        self.membresias.iter().find(|m| m.empresa == empresa && m.activa)
    }

    /// Crear empresas y ver la lista de todas: solo admin-plataforma (FR-004). Editar, suspender y reactivar una empresa
    /// también (FR-013).
    pub fn administrar_plataforma(&self) -> Acceso {
        if self.admin_plataforma {
            Acceso::Permitido
        } else {
            Acceso::SinPermiso
        }
    }

    /// Ver una empresa, sus roles y sus personas: admin-plataforma, o un miembro activo si la empresa está activa
    /// (FR-006, FR-012). A los demás la empresa se les oculta.
    pub fn ver_empresa(&self, empresa: EmpresaId, empresa_activa: bool) -> Acceso {
        if self.admin_plataforma || (empresa_activa && self.membresia_activa(empresa).is_some()) {
            Acceso::Permitido
        } else {
            Acceso::Oculto
        }
    }

    /// Agregar personas, cambiarles el rol y suspenderlas: admin-plataforma o el Administrador activo de una empresa
    /// activa (FR-005, FR-011). Otro miembro recibe «sin permiso»; alguien de fuera, «oculto».
    pub fn manejar_personas(&self, empresa: EmpresaId, empresa_activa: bool) -> Acceso {
        if self.admin_plataforma {
            return Acceso::Permitido;
        }
        match self.membresia_activa(empresa) {
            Some(m) if empresa_activa && m.rol == ROL_ADMINISTRADOR => Acceso::Permitido,
            Some(_) if empresa_activa => Acceso::SinPermiso,
            _ => Acceso::Oculto,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
    const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(2));

    fn persona(rol: &str, activa: bool) -> Actor {
        Actor {
            usuario: Some(UsuarioId::desde(Uuid::from_u128(9))),
            admin_plataforma: false,
            membresias: vec![Membresia {
                empresa: A,
                rol: rol.into(),
                activa,
            }],
        }
    }

    fn admin_plataforma() -> Actor {
        Actor {
            usuario: None,
            admin_plataforma: true,
            membresias: vec![],
        }
    }

    // Seguridad: solo admin-plataforma administra la plataforma.
    #[test]
    fn solo_admin_plataforma_administra_la_plataforma() {
        assert_eq!(admin_plataforma().administrar_plataforma(), Acceso::Permitido);
        assert_eq!(
            persona(ROL_ADMINISTRADOR, true).administrar_plataforma(),
            Acceso::SinPermiso
        );
    }

    // Seguridad: un miembro no ve las empresas ajenas.
    #[test]
    fn un_miembro_activo_ve_su_empresa_y_no_ve_las_ajenas() {
        let p = persona("Marketing", true);
        assert_eq!(p.ver_empresa(A, true), Acceso::Permitido);
        assert_eq!(p.ver_empresa(B, true), Acceso::Oculto);
    }

    // Aceptación: 003-H3-E4
    // Seguridad: empresa o membresía suspendida niegan todo, menos a admin-plataforma.
    #[test]
    fn empresa_suspendida_o_membresia_suspendida_niegan_todo_menos_a_admin_plataforma() {
        assert_eq!(persona("Marketing", true).ver_empresa(A, false), Acceso::Oculto);
        assert_eq!(
            persona(ROL_ADMINISTRADOR, true).manejar_personas(A, false),
            Acceso::Oculto
        );
        assert_eq!(persona("Marketing", false).ver_empresa(A, true), Acceso::Oculto);
        assert_eq!(admin_plataforma().ver_empresa(A, false), Acceso::Permitido);
    }

    // Seguridad: solo el Administrador maneja personas; los demás, sin permiso.
    #[test]
    fn solo_el_administrador_maneja_personas_y_los_demas_reciben_sin_permiso() {
        assert_eq!(
            persona(ROL_ADMINISTRADOR, true).manejar_personas(A, true),
            Acceso::Permitido
        );
        assert_eq!(
            persona("Gerencia", true).manejar_personas(A, true),
            Acceso::SinPermiso
        );
        assert_eq!(
            persona(ROL_ADMINISTRADOR, true).manejar_personas(B, true),
            Acceso::Oculto
        );
    }

    #[test]
    fn admin_plataforma_maneja_las_personas_de_cualquier_empresa() {
        assert_eq!(admin_plataforma().manejar_personas(B, true), Acceso::Permitido);
    }
}
