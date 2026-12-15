//! Los permisos con que nace cada rol base (spec 013, 013-R2). Es la única fuente en el código: el almacén la usa al crear
//! los roles de una empresa, y la migración 0005 de usuarios repite la misma tabla para las empresas que ya existían.

use crate::miembro::ROLES_BASE;
use kernel::{Permiso, ROL_ADMINISTRADOR};

/// El rol base que no pide ni ve publicaciones (decisión del dueño, 2026-12-15).
const ROL_SIN_PUBLICACIONES: &str = "Atención al cliente";

/// Lo que ven todos los roles base: personas, roles y marcas.
const DE_TODO_ROL_BASE: [Permiso; 3] = [Permiso::PersonasVer, Permiso::RolesVer, Permiso::MarcasVer];

/// Los permisos iniciales del rol base con ese nombre; vacío si no es uno de los [`ROLES_BASE`]. El Administrador tiene
/// todos (y nadie se los cambia); Gerencia, Marketing y Coordinación de marketing ven personas, roles y marcas y piden y
/// ven publicaciones; Atención al cliente solo ve personas, roles y marcas. La usa el adaptador de salida al crear los
/// roles ([`crate::roles_base_que_faltan`] dice cuáles faltan).
pub fn permisos_iniciales(rol: &str) -> Vec<Permiso> {
    if !ROLES_BASE.contains(&rol) {
        return Vec::new();
    }
    if rol == ROL_ADMINISTRADOR {
        return Permiso::TODOS.to_vec();
    }
    let mut permisos = DE_TODO_ROL_BASE.to_vec();
    if rol != ROL_SIN_PUBLICACIONES {
        permisos.extend([Permiso::PublicacionesPedir, Permiso::PublicacionesVer]);
    }
    permisos
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_administrador_nace_con_todos_los_permisos_del_catalogo() {
        assert_eq!(permisos_iniciales("Administrador"), Permiso::TODOS.to_vec());
    }

    #[test]
    fn los_otros_roles_solo_ven_hasta_que_el_administrador_les_de_mas() {
        for rol in ["Gerencia", "Marketing", "Coordinación de marketing"] {
            assert_eq!(
                permisos_iniciales(rol),
                vec![
                    Permiso::PersonasVer,
                    Permiso::RolesVer,
                    Permiso::MarcasVer,
                    Permiso::PublicacionesPedir,
                    Permiso::PublicacionesVer
                ],
                "{rol}"
            );
        }
        assert_eq!(
            permisos_iniciales("Atención al cliente"),
            vec![Permiso::PersonasVer, Permiso::RolesVer, Permiso::MarcasVer]
        );
    }

    #[test]
    fn solo_el_administrador_maneja_algo_al_nacer() {
        for rol in ROLES_BASE.into_iter().filter(|r| *r != ROL_ADMINISTRADOR) {
            let maneja = permisos_iniciales(rol)
                .iter()
                .any(|p| p.codigo().ends_with(":manejar") || *p == Permiso::AuditoriaVer);
            assert!(!maneja, "{rol} no debería nacer manejando nada");
        }
    }

    #[test]
    fn un_rol_que_no_es_base_no_nace_con_permisos() {
        assert!(permisos_iniciales("Propio").is_empty());
        assert!(permisos_iniciales("administrador").is_empty());
        assert!(permisos_iniciales("").is_empty());
    }

    #[test]
    fn el_administrador_es_uno_de_los_roles_base() {
        assert!(ROLES_BASE.contains(&ROL_ADMINISTRADOR));
    }
}
