//! Quién hace el pedido y qué puede hacer. Lo arma el módulo de identidad con la sesión de Keycloak; los casos de uso
//! de empresas y usuarios lo reciben y deciden el permiso con estas reglas puras (ARCH-02, spec 003). Las reglas
//! de acceso por rol se preguntan con [`Actor::puede`] y un [`Permiso`], nunca por el nombre del rol (spec 013).

use crate::EmpresaId;
use crate::Permiso;
use crate::UsuarioId;

/// El rol base «Administrador». Ya no decide ningún permiso (eso lo dice [`Actor::puede`]): solo sirve para proteger sus
/// permisos, que nadie cambia, para que la empresa nunca quede sin quien la maneje.
pub const ROL_ADMINISTRADOR: &str = "Administrador";

/// La pertenencia del actor a una empresa: con qué rol, qué permisos le da ese rol hoy y si está activa. Los permisos
/// vienen de la base en el mismo viaje que la membresía (`usuarios.membresias_de`), así que un cambio en el rol vale desde
/// el siguiente pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membresia {
    pub empresa: EmpresaId,
    pub rol: String,
    pub permisos: Vec<Permiso>,
    pub activa: bool,
}

/// La cuenta de servicio del bot que hace el pedido: el `client_id` de su cliente de Keycloak. Cada número de WhatsApp tiene la
/// suya (spec 017, D9); de ella salen la empresa y la línea con las que el bot puede trabajar. Lo deja el middleware del bot
/// de identidad y lo toman los handlers de `/v1/bot` con `plataforma::http::BotActual`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaBot {
    pub cliente: String,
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

    /// Hacer lo que pide `permiso` en una empresa: admin-plataforma, o un miembro activo cuyo rol tenga ese permiso en una
    /// empresa activa. Otro miembro recibe «sin permiso»; alguien de fuera o con la empresa o la membresía suspendida,
    /// «oculto» (lo ajeno se ve como 404). Es la única pregunta de acceso por permiso: los casos de uso la usan en lugar
    /// de mirar el nombre del rol, y siempre con [`Acceso::registrar`].
    pub fn puede(&self, empresa: EmpresaId, permiso: Permiso, empresa_activa: bool) -> Acceso {
        if self.admin_plataforma {
            return Acceso::Permitido;
        }
        match self.membresia_activa(empresa) {
            Some(m) if empresa_activa && m.permisos.contains(&permiso) => Acceso::Permitido,
            Some(_) if empresa_activa => Acceso::SinPermiso,
            _ => Acceso::Oculto,
        }
    }

    /// Crear, editar, archivar y activar marcas: admin-plataforma, o el Administrador activo de una empresa activa
    /// (decisión del dueño, 2026-12-15, spec 012). Otro miembro, incluida la Gerencia, recibe «sin permiso»; alguien de
    /// fuera, «oculto». Leerlas no usa esta regla sino [`Actor::ver_empresa`]: todo miembro activo las ve.
    pub fn manejar_marcas(&self, empresa: EmpresaId, empresa_activa: bool) -> Acceso {
        if self.admin_plataforma {
            return Acceso::Permitido;
        }
        match self.membresia_activa(empresa) {
            Some(m) if empresa_activa && m.rol == ROL_ADMINISTRADOR => Acceso::Permitido,
            Some(_) if empresa_activa => Acceso::SinPermiso,
            _ => Acceso::Oculto,
        }
    }

    /// Pedir publicaciones al agente y ver las que quedan por aprobar: admin-plataforma, o un miembro activo de una
    /// empresa activa con rol Marketing, Coordinación de marketing, Gerencia o Administrador (decisión del dueño,
    /// 2026-12-15, spec 012). Atención al cliente recibe «sin permiso»; alguien de fuera, «oculto». Regla provisoria:
    /// cuando se fusione la fase 2 pasa a `puede(…, Permiso::PublicacionesPedir, …)` con el mismo reparto inicial.
    pub fn pedir_publicaciones(&self, empresa: EmpresaId, empresa_activa: bool) -> Acceso {
        const ROLES: [&str; 4] = [
            "Marketing",
            "Coordinación de marketing",
            "Gerencia",
            ROL_ADMINISTRADOR,
        ];
        if self.admin_plataforma {
            return Acceso::Permitido;
        }
        match self.membresia_activa(empresa) {
            Some(m) if empresa_activa && ROLES.contains(&m.rol.as_str()) => Acceso::Permitido,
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
        persona_con(rol, activa, &[])
    }

    /// Una persona con membresía en A, con el rol y los permisos que se digan.
    fn persona_con(rol: &str, activa: bool, permisos: &[Permiso]) -> Actor {
        Actor {
            usuario: Some(UsuarioId::desde(Uuid::from_u128(9))),
            admin_plataforma: false,
            membresias: vec![Membresia {
                empresa: A,
                rol: rol.into(),
                permisos: permisos.to_vec(),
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
        let todos = Permiso::TODOS;
        assert_eq!(
            persona_con(ROL_ADMINISTRADOR, true, todos).puede(A, Permiso::PersonasManejar, false),
            Acceso::Oculto
        );
        assert_eq!(persona("Marketing", false).ver_empresa(A, true), Acceso::Oculto);
        assert_eq!(admin_plataforma().ver_empresa(A, false), Acceso::Permitido);
    }

    // Seguridad: solo el Administrador maneja personas; los demás, sin permiso.
    #[test]
    fn quien_tiene_el_permiso_puede_y_quien_no_lo_tiene_recibe_sin_permiso() {
        let gerencia = persona_con(
            "Gerencia",
            true,
            &[Permiso::PersonasManejar, Permiso::PersonasVer],
        );
        assert_eq!(
            gerencia.puede(A, Permiso::PersonasManejar, true),
            Acceso::Permitido
        );
        // Tener otros permisos no alcanza: se pide exactamente el que la regla exige.
        assert_eq!(gerencia.puede(A, Permiso::RolesManejar, true), Acceso::SinPermiso);
        // El nombre del rol no da nada: un «Administrador» sin el permiso no puede.
        let sin = persona_con(ROL_ADMINISTRADOR, true, &[Permiso::PersonasVer]);
        assert_eq!(sin.puede(A, Permiso::PersonasManejar, true), Acceso::SinPermiso);
        assert_eq!(
            persona("Gerencia", true).puede(A, Permiso::PersonasVer, true),
            Acceso::SinPermiso
        );
    }

    #[test]
    fn puede_oculta_lo_ajeno_y_lo_suspendido_aunque_el_rol_tenga_el_permiso() {
        let todos = Permiso::TODOS;
        let p = persona_con("Gerencia", true, todos);
        // Empresa ajena, empresa suspendida y membresía suspendida: 404, nunca 403.
        assert_eq!(p.puede(B, Permiso::PersonasManejar, true), Acceso::Oculto);
        assert_eq!(p.puede(A, Permiso::PersonasManejar, false), Acceso::Oculto);
        assert_eq!(
            persona_con("Gerencia", false, todos).puede(A, Permiso::PersonasManejar, true),
            Acceso::Oculto
        );
        let sin_membresias = Actor {
            usuario: None,
            admin_plataforma: false,
            membresias: vec![],
        };
        assert_eq!(
            sin_membresias.puede(A, Permiso::PersonasVer, true),
            Acceso::Oculto
        );
    }

    #[test]
    fn puede_toma_los_permisos_de_la_membresia_de_esa_empresa() {
        let mut p = persona_con("Gerencia", true, &[]);
        p.membresias.push(Membresia {
            empresa: B,
            rol: "Administrador".into(),
            permisos: vec![Permiso::RolesManejar],
            activa: true,
        });
        assert_eq!(p.puede(B, Permiso::RolesManejar, true), Acceso::Permitido);
        assert_eq!(p.puede(A, Permiso::RolesManejar, true), Acceso::SinPermiso);
    }

    #[test]
    fn admin_plataforma_puede_todo_en_cualquier_empresa() {
        for permiso in Permiso::TODOS {
            assert_eq!(admin_plataforma().puede(B, *permiso, true), Acceso::Permitido);
        }
        assert_eq!(
            admin_plataforma().puede(B, Permiso::AuditoriaVer, false),
            Acceso::Permitido
        );
    }

    #[test]
    fn solo_el_administrador_maneja_marcas_y_los_demas_reciben_sin_permiso() {
        assert_eq!(
            persona(ROL_ADMINISTRADOR, true).manejar_marcas(A, true),
            Acceso::Permitido
        );
        for rol in [
            "Gerencia",
            "Marketing",
            "Coordinación de marketing",
            "Atención al cliente",
        ] {
            assert_eq!(
                persona(rol, true).manejar_marcas(A, true),
                Acceso::SinPermiso,
                "{rol}"
            );
        }
    }

    #[test]
    fn marcas_de_otra_empresa_o_con_empresa_o_membresia_suspendida_se_ocultan() {
        let admin = |activa| persona(ROL_ADMINISTRADOR, activa);
        assert_eq!(admin(true).manejar_marcas(B, true), Acceso::Oculto);
        assert_eq!(admin(true).manejar_marcas(A, false), Acceso::Oculto);
        assert_eq!(admin(false).manejar_marcas(A, true), Acceso::Oculto);
        assert_eq!(admin_plataforma().manejar_marcas(B, true), Acceso::Permitido);
    }

    #[test]
    fn todo_miembro_activo_ve_las_marcas_de_su_empresa() {
        for rol in ["Gerencia", "Marketing", "Atención al cliente"] {
            assert_eq!(
                persona(rol, true).ver_empresa(A, true),
                Acceso::Permitido,
                "{rol}"
            );
        }
    }

    #[test]
    fn pedir_publicaciones_lo_pueden_cuatro_roles_y_atencion_no() {
        for rol in [
            "Marketing",
            "Coordinación de marketing",
            "Gerencia",
            "Administrador",
        ] {
            assert_eq!(
                persona(rol, true).pedir_publicaciones(A, true),
                Acceso::Permitido,
                "{rol}"
            );
        }
        assert_eq!(
            persona("Atención al cliente", true).pedir_publicaciones(A, true),
            Acceso::SinPermiso
        );
        assert_eq!(
            persona("Marketing", false).pedir_publicaciones(A, true),
            Acceso::Oculto
        );
        assert_eq!(
            persona("Marketing", true).pedir_publicaciones(B, true),
            Acceso::Oculto
        );
        assert_eq!(
            persona("Marketing", true).pedir_publicaciones(A, false),
            Acceso::Oculto
        );
    }
}
