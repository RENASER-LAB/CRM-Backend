//! Los permisos de los roles (spec 013): con cuáles nace cada rol base (013-R2), qué rol no se puede cambiar (013-R3) y
//! cómo queda un rol con sus permisos. La tabla de permisos iniciales es la única fuente en el código: el almacén la usa
//! al crear los roles de una empresa, y la migración 0005 de usuarios repite la misma tabla para las empresas que ya
//! existían.

use crate::miembro::{ROLES_BASE, Rol};
use kernel::{Permiso, ROL_ADMINISTRADOR, Version};

/// Un rol con los permisos que tiene hoy y la versión para editarlos sin pisar a otro. Es lo que devuelve el comando de
/// cambiar permisos. Los permisos van sin repetir y en el orden del catálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolConPermisos {
    pub rol: Rol,
    pub version: Version,
    pub permisos: Vec<Permiso>,
}

/// El rol base que no pide ni ve publicaciones (decisión del dueño, 2026-12-15).
const ROL_SIN_PUBLICACIONES: &str = "Atención al cliente";

/// Lo que ven todos los roles base: personas, roles, marcas, contactos y chats (Gerencia y Marketing leen la bandeja).
const DE_TODO_ROL_BASE: [Permiso; 5] = [
    Permiso::PersonasVer,
    Permiso::RolesVer,
    Permiso::MarcasVer,
    Permiso::ContactosVer,
    Permiso::ChatsVer,
];

/// Los roles base que además manejan contactos (decisión del dueño, 2026-12-15): quienes atienden y coordinan el trabajo
/// con las personas interesadas.
const ROLES_QUE_MANEJAN_CONTACTOS: [&str; 2] = ["Coordinación de marketing", "Atención al cliente"];

/// Los roles base que además atienden chats (spec 017, decisión del dueño, 2026-12-15): toman, responden, pasan y resuelven.
/// Gerencia y Marketing solo los ven.
const ROLES_QUE_ATIENDEN_CHATS: [&str; 2] = ["Coordinación de marketing", "Atención al cliente"];

/// Lo que atienden y manejan todos los roles base en el seguimiento de las personas interesadas (decisión del dueño,
/// 2026-12-15, spec 018, D6).
const DE_TODO_ROL_BASE_EN_SEGUIMIENTO: [Permiso; 2] = [Permiso::SeguimientoVer, Permiso::SeguimientoManejar];

/// Los roles base que además ven el seguimiento de toda la empresa, no solo lo propio (spec 018, D6).
const ROLES_QUE_VEN_TODO_EL_SEGUIMIENTO: [&str; 2] = ["Gerencia", "Coordinación de marketing"];

/// Los roles base que además aprueban o devuelven publicaciones y deciden qué pasa por Coordinación (spec 023, P4-A; el
/// Administrador ya los tiene todos).
const ROLES_QUE_APRUEBAN_PUBLICACIONES: [&str; 1] = ["Coordinación de marketing"];

/// Los permisos iniciales del rol base con ese nombre; vacío si no es uno de los [`ROLES_BASE`]. El Administrador tiene
/// todos (y nadie se los cambia); Gerencia, Marketing y Coordinación de marketing ven personas, roles, marcas, contactos y
/// chats y piden y ven publicaciones; Atención al cliente ve lo mismo, sin publicaciones. Coordinación de marketing y
/// Atención al cliente también manejan contactos y atienden chats. Todos ven y manejan el seguimiento y Gerencia y
/// Coordinación de marketing lo ven de toda la empresa (`seguimiento:ver_todo`). Quienes piden publicaciones también las
/// programan (`publicaciones:programar`) y Coordinación de marketing además las aprueba y fija sus reglas (spec 023, P4-A). La usa el adaptador de salida al crear
/// los roles ([`crate::roles_base_que_faltan`]
/// dice cuáles faltan).
pub fn permisos_iniciales(rol: &str) -> Vec<Permiso> {
    if !ROLES_BASE.contains(&rol) {
        return Vec::new();
    }
    if rol == ROL_ADMINISTRADOR {
        return Permiso::TODOS.to_vec();
    }
    let mut permisos = DE_TODO_ROL_BASE.to_vec();
    if ROLES_QUE_MANEJAN_CONTACTOS.contains(&rol) {
        permisos.push(Permiso::ContactosManejar);
    }
    if ROLES_QUE_ATIENDEN_CHATS.contains(&rol) {
        permisos.push(Permiso::ChatsAtender);
    }
    if rol != ROL_SIN_PUBLICACIONES {
        permisos.extend([Permiso::PublicacionesPedir, Permiso::PublicacionesVer]);
    }
    permisos.extend(DE_TODO_ROL_BASE_EN_SEGUIMIENTO);
    if ROLES_QUE_VEN_TODO_EL_SEGUIMIENTO.contains(&rol) {
        permisos.push(Permiso::SeguimientoVerTodo);
    }
    if rol != ROL_SIN_PUBLICACIONES {
        permisos.push(Permiso::PublicacionesProgramar);
    }
    if ROLES_QUE_APRUEBAN_PUBLICACIONES.contains(&rol) {
        permisos.extend([Permiso::PublicacionesAprobar, Permiso::PublicacionesReglas]);
    }
    permisos
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::administrador::es_rol_administrador;

    #[test]
    fn el_administrador_nace_con_todos_los_permisos_del_catalogo() {
        assert_eq!(permisos_iniciales("Administrador"), Permiso::TODOS.to_vec());
    }

    #[test]
    fn los_otros_roles_solo_ven_hasta_que_el_administrador_les_de_mas() {
        for rol in ["Gerencia", "Marketing"] {
            let mut esperados = vec![
                Permiso::PersonasVer,
                Permiso::RolesVer,
                Permiso::MarcasVer,
                Permiso::ContactosVer,
                Permiso::ChatsVer,
                Permiso::PublicacionesPedir,
                Permiso::PublicacionesVer,
                Permiso::SeguimientoVer,
                Permiso::SeguimientoManejar,
            ];
            if rol == "Gerencia" {
                esperados.push(Permiso::SeguimientoVerTodo);
            }
            esperados.push(Permiso::PublicacionesProgramar);
            assert_eq!(permisos_iniciales(rol), esperados, "{rol}");
        }
    }

    #[test]
    fn coordinacion_y_atencion_manejan_contactos_y_los_demas_solo_los_ven() {
        // 015-R2: Atención al cliente y Coordinación de marketing ven y manejan contactos; Gerencia y Marketing solo ven.
        assert_eq!(
            permisos_iniciales("Coordinación de marketing"),
            vec![
                Permiso::PersonasVer,
                Permiso::RolesVer,
                Permiso::MarcasVer,
                Permiso::ContactosVer,
                Permiso::ChatsVer,
                Permiso::ContactosManejar,
                Permiso::ChatsAtender,
                Permiso::PublicacionesPedir,
                Permiso::PublicacionesVer,
                Permiso::SeguimientoVer,
                Permiso::SeguimientoManejar,
                Permiso::SeguimientoVerTodo,
                Permiso::PublicacionesProgramar,
                Permiso::PublicacionesAprobar,
                Permiso::PublicacionesReglas
            ]
        );
        assert_eq!(
            permisos_iniciales("Atención al cliente"),
            vec![
                Permiso::PersonasVer,
                Permiso::RolesVer,
                Permiso::MarcasVer,
                Permiso::ContactosVer,
                Permiso::ChatsVer,
                Permiso::ContactosManejar,
                Permiso::ChatsAtender,
                Permiso::SeguimientoVer,
                Permiso::SeguimientoManejar
            ]
        );
        for rol in ROLES_BASE {
            let p = permisos_iniciales(rol);
            assert!(p.contains(&Permiso::ContactosVer), "{rol} ve contactos");
            let maneja = [
                "Administrador",
                "Coordinación de marketing",
                "Atención al cliente",
            ]
            .contains(&rol);
            assert_eq!(p.contains(&Permiso::ContactosManejar), maneja, "{rol}");
        }
    }

    #[test]
    fn todos_ven_los_chats_y_solo_atencion_y_coordinacion_los_atienden() {
        // 017-R2 (decisión D3): Administrador, Atención al cliente y Coordinación de marketing ven y atienden chats;
        // Gerencia y Marketing solo los ven (leen la bandeja, no toman, no responden ni resuelven).
        for rol in ROLES_BASE {
            let p = permisos_iniciales(rol);
            assert!(p.contains(&Permiso::ChatsVer), "{rol} ve chats");
            let atiende = [
                "Administrador",
                "Coordinación de marketing",
                "Atención al cliente",
            ]
            .contains(&rol);
            assert_eq!(p.contains(&Permiso::ChatsAtender), atiende, "{rol}");
            // Solo el Administrador da de alta números, plantillas y respuestas rápidas (decisión del dueño, 2026-12-16).
            assert_eq!(
                p.contains(&Permiso::ChatsAdministrar),
                rol == ROL_ADMINISTRADOR,
                "{rol}"
            );
        }
    }

    #[test]
    fn todos_atienden_el_seguimiento_y_solo_tres_roles_lo_ven_de_toda_la_empresa() {
        // Aceptación: 018-A21
        for rol in ROLES_BASE {
            let p = permisos_iniciales(rol);
            assert!(p.contains(&Permiso::SeguimientoVer), "{rol} ve su seguimiento");
            assert!(
                p.contains(&Permiso::SeguimientoManejar),
                "{rol} maneja su seguimiento"
            );
            let ve_todo = ["Administrador", "Gerencia", "Coordinación de marketing"].contains(&rol);
            assert_eq!(p.contains(&Permiso::SeguimientoVerTodo), ve_todo, "{rol}");
        }
    }

    #[test]
    fn solo_el_administrador_maneja_algo_al_nacer() {
        for rol in ROLES_BASE.into_iter().filter(|r| *r != ROL_ADMINISTRADOR) {
            // Salvo los contactos y el seguimiento (decisiones del dueño, 015-R2 y 018-R2), ningún rol que no sea el
            // Administrador nace manejando algo.
            let maneja = permisos_iniciales(rol).iter().any(|p| {
                (p.codigo().ends_with(":manejar")
                    && !matches!(p, Permiso::ContactosManejar | Permiso::SeguimientoManejar))
                    || *p == Permiso::AuditoriaVer
            });
            assert!(!maneja, "{rol} no debería nacer manejando nada");
        }
    }

    #[test]
    fn solo_coordinacion_aprueba_y_quienes_piden_programan() {
        // Aceptación: 023-R8
        // P4-A: aprobar y reglas, Coordinación de marketing y Administrador; programar, quienes piden publicaciones;
        // Atención al cliente, ninguno.
        for rol in ROLES_BASE {
            let p = permisos_iniciales(rol);
            let aprueba = ["Administrador", "Coordinación de marketing"].contains(&rol);
            assert_eq!(p.contains(&Permiso::PublicacionesAprobar), aprueba, "{rol}");
            assert_eq!(p.contains(&Permiso::PublicacionesReglas), aprueba, "{rol}");
            assert_eq!(
                p.contains(&Permiso::PublicacionesProgramar),
                rol != "Atención al cliente",
                "{rol}"
            );
        }
    }

    #[test]
    fn un_rol_que_no_es_base_no_nace_con_permisos() {
        assert!(permisos_iniciales("Propio").is_empty());
        assert!(permisos_iniciales("administrador").is_empty());
        assert!(permisos_iniciales("").is_empty());
    }

    #[test]
    fn solo_el_administrador_es_el_rol_protegido() {
        assert!(es_rol_administrador("Administrador", true));
        for rol in ROLES_BASE.into_iter().filter(|r| *r != ROL_ADMINISTRADOR) {
            assert!(!es_rol_administrador(rol, true), "{rol}");
        }
        assert!(!es_rol_administrador("administrador", true));
    }

    #[test]
    fn el_administrador_es_uno_de_los_roles_base() {
        assert!(ROLES_BASE.contains(&ROL_ADMINISTRADOR));
    }
}
