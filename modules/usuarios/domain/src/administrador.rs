//! Quién maneja a un Administrador (issue #45 y decisión del dueño del 2026-12-17): solo un Administrador activo de la empresa o
//! admin-plataforma puede DAR o QUITAR el rol de Administrador (al invitar, al reenviar la invitación, al agregar una persona y al
//! cambiarle el rol) y SUSPENDER o REACTIVAR a un Administrador. Quien solo tiene `personas:manejar` o `invitaciones:manejar`
//! maneja los demás roles y a las demás personas. Es UNA regla ([`Facultad::puede_cambiar_rol`]) que usan las seis acciones; los
//! casos de uso piden la [`Facultad`] del actor ([`Facultad::de`]) y los adaptadores de salida aplican la regla dentro de la
//! transacción que escribe, con el rol que la base tiene en ese momento. Aquí también vive la ÚNICA manera de reconocer al
//! Administrador ([`es_rol_administrador`]) y la regla de que nadie actúa sobre sí mismo ([`actua_sobre_si_mismo`]).

use kernel::{Actor, EmpresaId, ROL_ADMINISTRADOR, UsuarioId};

/// ¿Es ese rol el de Administrador? Lo es el rol del sistema (`es_sistema`) que se llama como el rol base. Los dos datos los
/// escribe el sistema al crear la empresa (nadie crea ni renombra roles) y el nombre es único por empresa, así que ninguna
/// persona puede fabricar otro rol que pase por Administrador. Es la única manera de reconocerlo: también decide qué rol tiene
/// los permisos protegidos y si la vista de un rol es editable.
pub fn es_rol_administrador(nombre: &str, es_sistema: bool) -> bool {
    es_sistema && nombre == ROL_ADMINISTRADOR
}

/// ¿Actúa la persona sobre sí misma? Cambiarse el rol y suspenderse a uno mismo no se permite a nadie (la pantalla de Usuarios
/// ya lo hace así: perdería el acceso); admin-plataforma sí puede sobre otros. La comprueban los casos de uso antes de escribir.
pub fn actua_sobre_si_mismo(actor: &Actor, objetivo: UsuarioId) -> bool {
    actor.usuario == Some(objetivo)
}

/// Lo que puede hacer quien actúa con el rol de Administrador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facultad {
    /// Es Administrador activo de la empresa o admin-plataforma: puede dar y quitar el rol de Administrador.
    ConAdministrador,
    /// Maneja personas o invitaciones, pero no el rol de Administrador.
    SinAdministrador,
}

impl Facultad {
    /// La facultad del actor en esa empresa: admin-plataforma, o una membresía ACTIVA suya cuyo rol es el Administrador
    /// ([`es_rol_administrador`]). La membresía del actor trae el nombre del rol que leyó la base, no lo que mande la persona, y
    /// los únicos roles que existen son del sistema (por eso se pregunta con `es_sistema` en verdadero). Se pregunta después del
    /// permiso (`Actor::puede`), que sigue siendo lo primero. La leyó al inicio del pedido: es un límite conocido (plan.md).
    pub fn de(actor: &Actor, empresa: EmpresaId) -> Self {
        let administra = actor.admin_plataforma
            || actor
                .membresias
                .iter()
                .any(|m| m.empresa == empresa && m.activa && es_rol_administrador(&m.rol, true));
        if administra {
            Self::ConAdministrador
        } else {
            Self::SinAdministrador
        }
    }

    /// LA regla de las seis acciones (invitar, reenviar, agregar, cambiar de rol, suspender y reactivar). `antes` es si el rol
    /// que la persona tiene hoy es el de Administrador (`None` si no tiene: invitar, reenviar y agregar) y `despues`, si lo es
    /// el rol que va a quedar (al suspender o reactivar, el mismo que ya tiene). Si ninguno de los dos es el Administrador,
    /// cualquiera con el permiso puede; si alguno lo es (se da o se quita), solo con [`Self::ConAdministrador`]. Los
    /// adaptadores de salida la llaman dentro de la transacción de escribir, con el rol vigente.
    pub fn puede_cambiar_rol(self, antes: Option<bool>, despues: bool) -> bool {
        self == Self::ConAdministrador || !(despues || antes == Some(true))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::Membresia;
    use uuid::Uuid;

    const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
    const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(2));

    fn actor(rol: &str, empresa: EmpresaId, activa: bool) -> Actor {
        Actor {
            usuario: None,
            admin_plataforma: false,
            membresias: vec![Membresia {
                empresa,
                rol: rol.into(),
                permisos: Vec::new(),
                marcas: None,
                activa,
            }],
        }
    }

    // Aceptación: 013-R13
    #[test]
    fn el_administrador_es_el_rol_del_sistema_con_ese_nombre() {
        assert!(es_rol_administrador("Administrador", true));
        // Los caminos que fallan: un rol que no es del sistema no pasa por Administrador aunque se llame igual, ni otro del
        // sistema.
        assert!(!es_rol_administrador("Administrador", false));
        assert!(!es_rol_administrador("Gerencia", true));
        assert!(!es_rol_administrador("administrador", true));
    }

    // Aceptación: 013-R13
    #[test]
    fn la_facultad_es_de_admin_plataforma_o_del_administrador_activo_de_esa_empresa() {
        let plataforma = Actor {
            usuario: None,
            admin_plataforma: true,
            membresias: Vec::new(),
        };
        assert_eq!(Facultad::de(&plataforma, A), Facultad::ConAdministrador);
        assert_eq!(
            Facultad::de(&actor(ROL_ADMINISTRADOR, A, true), A),
            Facultad::ConAdministrador
        );
        // Los caminos que fallan: otro rol, suspendido o administrador de otra empresa.
        for a in [
            actor("Gerencia", A, true),
            actor(ROL_ADMINISTRADOR, A, false),
            actor(ROL_ADMINISTRADOR, B, true),
        ] {
            assert_eq!(Facultad::de(&a, A), Facultad::SinAdministrador);
        }
    }

    // Aceptación: 013-R15
    // Seguridad: nadie se cambia el rol ni se suspende a sí mismo.
    #[test]
    fn nadie_actua_sobre_si_mismo() {
        let yo = UsuarioId::desde(Uuid::from_u128(9));
        let mut a = actor(ROL_ADMINISTRADOR, A, true);
        a.usuario = Some(yo);
        assert!(actua_sobre_si_mismo(&a, yo));
        // Los caminos que fallan (que dejan pasar): otra persona, o un actor sin persona (admin-plataforma sin membresía).
        assert!(!actua_sobre_si_mismo(&a, UsuarioId::desde(Uuid::from_u128(10))));
        a.usuario = None;
        assert!(!actua_sobre_si_mismo(&a, yo));
    }

    // Aceptación: 013-R13
    #[test]
    fn solo_con_facultad_se_da_o_se_quita_el_administrador() {
        let (con, sin) = (Facultad::ConAdministrador, Facultad::SinAdministrador);
        // Quien administra puede todo.
        for (antes, despues) in [
            (None, true),
            (None, false),
            (Some(true), false),
            (Some(false), true),
        ] {
            assert!(con.puede_cambiar_rol(antes, despues));
        }
        // Quien no, maneja los demás roles…
        assert!(sin.puede_cambiar_rol(None, false));
        assert!(sin.puede_cambiar_rol(Some(false), false));
        // …pero no da (invitar, agregar, ascender) ni quita (degradar) el Administrador.
        assert!(!sin.puede_cambiar_rol(None, true));
        assert!(!sin.puede_cambiar_rol(Some(false), true));
        assert!(!sin.puede_cambiar_rol(Some(true), false));
        assert!(!sin.puede_cambiar_rol(Some(true), true));
    }
}
