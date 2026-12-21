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

/// Los roles base que manejan productos y eventos y aprueban reembolsos (spec 020, plan §5, decisión del dueño): Gerencia.
/// El Administrador ya recibe todos.
const ROLES_QUE_MANEJAN_VENTAS_Y_EVENTOS: [&str; 1] = ["Gerencia"];

/// Los roles base que cobran, inscriben y hacen check-in (spec 020, plan §5): Atención al cliente. Registran reembolsos
/// pero no los aprueban.
const ROLES_QUE_ATIENDEN_INSCRIPCIONES: [&str; 1] = ["Atención al cliente"];

/// Los roles base que ven las campañas (spec 024, plan §12): Gerencia, Marketing y Coordinación de marketing.
const ROLES_QUE_VEN_CAMPANAS: [&str; 3] = ["Gerencia", "Marketing", "Coordinación de marketing"];

/// Los roles base que arman, publican y piden landings con IA (spec 024, plan §12): Coordinación de marketing.
const ROLES_QUE_ARMAN_CAMPANAS: [&str; 1] = ["Coordinación de marketing"];

/// Los roles base que ven las cuentas que anuncian y sus Pixeles (spec 024, plan §12): Gerencia y Coordinación de marketing.
/// Solo el Administrador las maneja.
const ROLES_QUE_VEN_ANUNCIOS: [&str; 2] = ["Gerencia", "Coordinación de marketing"];

/// Los roles base que además aprueban o devuelven publicaciones y deciden qué pasa por Coordinación (spec 023, P4-A; el
/// Administrador ya los tiene todos).
const ROLES_QUE_APRUEBAN_PUBLICACIONES: [&str; 1] = ["Coordinación de marketing"];
/// Los roles base que ven los documentos de la IA (spec 025, Q7): Coordinación de marketing también los maneja; Gerencia
/// solo los ve. Marketing y Atención al cliente, ninguno de los dos.
const ROLES_QUE_VEN_DOCUMENTOS: [&str; 2] = ["Gerencia", "Coordinación de marketing"];
const ROLES_QUE_MANEJAN_DOCUMENTOS: [&str; 1] = ["Coordinación de marketing"];

/// Los roles base que piden y aprueban videos de Studios (spec 041, «Decisiones por confirmar» 3): Coordinación de marketing.
/// El Administrador ya recibe todos.
const ROLES_QUE_PIDEN_Y_APRUEBAN_STUDIOS: [&str; 1] = ["Coordinación de marketing"];

/// Los roles base que ven y piden videos, sin aprobarlos (spec 041): Marketing.
const ROLES_QUE_PIDEN_STUDIOS: [&str; 1] = ["Marketing"];

/// Los roles base que ven y aprueban videos, sin pedirlos (spec 041): Gerencia.
const ROLES_QUE_APRUEBAN_STUDIOS: [&str; 1] = ["Gerencia"];

/// Los permisos iniciales del rol base con ese nombre; vacío si no es uno de los [`ROLES_BASE`]. El Administrador tiene
/// todos (y nadie se los cambia); Gerencia, Marketing y Coordinación de marketing ven personas, roles, marcas, contactos y
/// chats y piden y ven publicaciones; Atención al cliente ve lo mismo, sin publicaciones. Coordinación de marketing y
/// Atención al cliente también manejan contactos y atienden chats. Todos ven y manejan el seguimiento y Gerencia y
/// Coordinación de marketing lo ven de toda la empresa (`seguimiento:ver_todo`). Todos ven los eventos; Gerencia maneja
/// productos y eventos y aprueba reembolsos; Atención al cliente inscribe, valida pagos, hace check-in y registra reembolsos.
/// Gerencia, Marketing y Coordinación ven las campañas; Coordinación las arma, las publica y pide landings con IA; Gerencia y
/// Coordinación ven las cuentas que anuncian (specs 020 y 024). Quienes piden publicaciones pueden programarlas. Coordinación también
/// aprueba y fija las reglas de publicación (spec 023). Gerencia y Coordinación ven los documentos de la IA y Coordinación
/// también los maneja (spec 025). El adaptador de salida usa esta función al crear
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
    permisos.push(Permiso::EventosVer);
    if ROLES_QUE_MANEJAN_VENTAS_Y_EVENTOS.contains(&rol) {
        permisos.extend([
            Permiso::ProductosManejar,
            Permiso::EventosManejar,
            Permiso::ReembolsosAprobar,
        ]);
    }
    if ROLES_QUE_ATIENDEN_INSCRIPCIONES.contains(&rol) {
        permisos.extend([
            Permiso::InscripcionesManejar,
            Permiso::PagosValidar,
            Permiso::CheckinRegistrar,
            Permiso::ReembolsosRegistrar,
        ]);
    }
    if ROLES_QUE_VEN_CAMPANAS.contains(&rol) {
        permisos.push(Permiso::CampanasVer);
    }
    if ROLES_QUE_ARMAN_CAMPANAS.contains(&rol) {
        permisos.extend([
            Permiso::CampanasManejar,
            Permiso::CampanasPublicar,
            Permiso::LandingsGenerar,
        ]);
    }
    if ROLES_QUE_VEN_ANUNCIOS.contains(&rol) {
        permisos.push(Permiso::AnunciosVer);
    }
    if rol != ROL_SIN_PUBLICACIONES {
        permisos.push(Permiso::PublicacionesProgramar);
    }
    if ROLES_QUE_APRUEBAN_PUBLICACIONES.contains(&rol) {
        permisos.extend([Permiso::PublicacionesAprobar, Permiso::PublicacionesReglas]);
    }
    if ROLES_QUE_VEN_DOCUMENTOS.contains(&rol) {
        permisos.push(Permiso::DocumentosVer);
    }
    if ROLES_QUE_MANEJAN_DOCUMENTOS.contains(&rol) {
        permisos.push(Permiso::DocumentosManejar);
    }
    permisos.extend(studios_iniciales(rol));
    permisos
}

/// Los permisos de Studios con los que nace un rol base no administrador (spec 041): Marketing, ver y pedir; Coordinación de
/// marketing, los tres; Gerencia, ver y aprobar; Atención al cliente, ninguno. La usa [`permisos_iniciales`].
fn studios_iniciales(rol: &str) -> Vec<Permiso> {
    if ROLES_QUE_PIDEN_Y_APRUEBAN_STUDIOS.contains(&rol) {
        vec![
            Permiso::StudiosVer,
            Permiso::StudiosPedir,
            Permiso::StudiosAprobar,
        ]
    } else if ROLES_QUE_PIDEN_STUDIOS.contains(&rol) {
        vec![Permiso::StudiosVer, Permiso::StudiosPedir]
    } else if ROLES_QUE_APRUEBAN_STUDIOS.contains(&rol) {
        vec![Permiso::StudiosVer, Permiso::StudiosAprobar]
    } else {
        Vec::new()
    }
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
            esperados.push(Permiso::EventosVer);
            if rol == "Gerencia" {
                esperados.extend([
                    Permiso::ProductosManejar,
                    Permiso::EventosManejar,
                    Permiso::ReembolsosAprobar,
                ]);
            }
            esperados.push(Permiso::CampanasVer);
            if rol == "Gerencia" {
                esperados.push(Permiso::AnunciosVer);
            }
            esperados.push(Permiso::PublicacionesProgramar);
            if rol == "Gerencia" {
                esperados.push(Permiso::DocumentosVer);
                esperados.extend([Permiso::StudiosVer, Permiso::StudiosAprobar]);
            } else {
                esperados.extend([Permiso::StudiosVer, Permiso::StudiosPedir]);
            }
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
                Permiso::EventosVer,
                Permiso::CampanasVer,
                Permiso::CampanasManejar,
                Permiso::CampanasPublicar,
                Permiso::LandingsGenerar,
                Permiso::AnunciosVer,
                Permiso::PublicacionesProgramar,
                Permiso::PublicacionesAprobar,
                Permiso::PublicacionesReglas,
                Permiso::DocumentosVer,
                Permiso::DocumentosManejar,
                Permiso::StudiosVer,
                Permiso::StudiosPedir,
                Permiso::StudiosAprobar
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
                Permiso::SeguimientoManejar,
                Permiso::EventosVer,
                Permiso::InscripcionesManejar,
                Permiso::PagosValidar,
                Permiso::CheckinRegistrar,
                Permiso::ReembolsosRegistrar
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
    fn los_permisos_de_campanas_y_anuncios_nacen_como_dice_el_plan() {
        // Aceptación: 024-A42 (plan §12 de la spec 024: los roles base nacen con ellos).
        let quien = |p: Permiso| -> Vec<&str> {
            let mut v: Vec<&str> = ROLES_BASE
                .into_iter()
                .filter(|r| permisos_iniciales(r).contains(&p))
                .collect();
            v.sort();
            v
        };
        let ordenar = |mut v: Vec<&'static str>| {
            v.sort();
            v
        };
        assert_eq!(
            quien(Permiso::CampanasVer),
            ordenar(vec![
                "Gerencia",
                "Marketing",
                "Coordinación de marketing",
                "Administrador"
            ])
        );
        for p in [
            Permiso::CampanasManejar,
            Permiso::CampanasPublicar,
            Permiso::LandingsGenerar,
        ] {
            assert_eq!(
                quien(p),
                ordenar(vec!["Coordinación de marketing", "Administrador"]),
                "{p}"
            );
        }
        assert_eq!(
            quien(Permiso::AnunciosVer),
            ordenar(vec!["Gerencia", "Coordinación de marketing", "Administrador"])
        );
        assert_eq!(quien(Permiso::AnunciosManejar), vec!["Administrador"]);
    }

    #[test]
    fn los_permisos_de_ventas_y_eventos_nacen_como_decidio_el_dueno() {
        // Decisión del dueño, plan §5 de la spec 020 (la spec aún no define ids de aceptación).
        let quien = |p: Permiso| -> Vec<&str> {
            ROLES_BASE
                .into_iter()
                .filter(|r| permisos_iniciales(r).contains(&p))
                .collect()
        };
        let gerencia_y_admin = vec!["Gerencia", "Administrador"];
        let atencion_y_admin = vec!["Atención al cliente", "Administrador"];
        let ordenado = |mut v: Vec<&'static str>| {
            v.sort();
            v
        };
        for p in [
            Permiso::ProductosManejar,
            Permiso::EventosManejar,
            Permiso::ReembolsosAprobar,
        ] {
            assert_eq!(ordenado(quien(p)), ordenado(gerencia_y_admin.clone()), "{p}");
        }
        for p in [
            Permiso::InscripcionesManejar,
            Permiso::PagosValidar,
            Permiso::CheckinRegistrar,
            Permiso::ReembolsosRegistrar,
        ] {
            assert_eq!(ordenado(quien(p)), ordenado(atencion_y_admin.clone()), "{p}");
        }
        assert_eq!(quien(Permiso::EventosVer).len(), ROLES_BASE.len());
    }

    #[test]
    fn los_permisos_de_studios_nacen_como_decidio_el_dueno() {
        // Spec 041, «Decisiones por confirmar» 3.
        let quien = |p: Permiso| -> Vec<&str> {
            let mut v: Vec<&str> = ROLES_BASE
                .into_iter()
                .filter(|r| permisos_iniciales(r).contains(&p))
                .collect();
            v.sort();
            v
        };
        assert_eq!(
            quien(Permiso::StudiosVer),
            [
                "Administrador",
                "Coordinación de marketing",
                "Gerencia",
                "Marketing"
            ]
        );
        assert_eq!(
            quien(Permiso::StudiosPedir),
            ["Administrador", "Coordinación de marketing", "Marketing"]
        );
        assert_eq!(
            quien(Permiso::StudiosAprobar),
            ["Administrador", "Coordinación de marketing", "Gerencia"]
        );
        assert!(
            permisos_iniciales("Atención al cliente")
                .iter()
                .all(|p| !p.codigo().starts_with("studios:"))
        );
    }

    #[test]
    fn solo_el_administrador_maneja_algo_al_nacer() {
        for rol in ROLES_BASE.into_iter().filter(|r| *r != ROL_ADMINISTRADOR) {
            // Salvo los contactos, el seguimiento, los productos, los eventos y las inscripciones (decisiones del dueño,
            // 015-R2, 018-R2, spec 020, las campañas de la 024 y los documentos de la 025), ningún rol que no sea el Administrador nace manejando algo.
            let maneja = permisos_iniciales(rol).iter().any(|p| {
                (p.codigo().ends_with(":manejar")
                    && !matches!(
                        p,
                        Permiso::ContactosManejar
                            | Permiso::SeguimientoManejar
                            | Permiso::ProductosManejar
                            | Permiso::EventosManejar
                            | Permiso::InscripcionesManejar
                            | Permiso::CampanasManejar
                            | Permiso::DocumentosManejar
                    ))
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
    fn ven_los_documentos_de_la_ia_tres_roles_y_los_manejan_dos() {
        // Aceptación: 025-R11
        for rol in ROLES_BASE {
            let p = permisos_iniciales(rol);
            let ve = ["Administrador", "Gerencia", "Coordinación de marketing"].contains(&rol);
            let maneja = ["Administrador", "Coordinación de marketing"].contains(&rol);
            assert_eq!(p.contains(&Permiso::DocumentosVer), ve, "{rol}");
            assert_eq!(p.contains(&Permiso::DocumentosManejar), maneja, "{rol}");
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
