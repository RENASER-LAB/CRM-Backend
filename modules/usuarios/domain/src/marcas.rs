//! Las marcas de una persona (spec 019, ABAC): qué marcas ve según su rol y las que le asignaron, y cómo se valida el
//! conjunto que se le asigna. Son reglas puras: no leen la base ni preguntan si la marca existe (eso lo hace el caso de
//! uso con la API de empresas).

use crate::valores::ErrorDato;
use kernel::{MarcaId, MarcasVisibles, ROL_ADMINISTRADOR};
use std::collections::BTreeSet;

/// El rol base «Gerencia». Junto con el Administrador, siempre ve todas las marcas (spec 019, «Aclarado» 2). Es una de las
/// entradas de [`ROLES_BASE`].
pub const ROL_GERENCIA: &str = "Gerencia";

/// Cuántas marcas se le pueden asignar como máximo a una persona: un tope para que una lista no crezca sin límite.
pub const MAX_MARCAS_POR_PERSONA: usize = 50;

/// Qué marcas ve quien tiene ese `rol` (por nombre) y esas `asignadas`: el Administrador y Gerencia, todas; quien no tiene
/// ninguna asignada, todas (asignar sirve para restringir); quien tiene asignadas, solo esas. La usa la consulta pública
/// `marcas_visibles` de usuarios (019-R2); a otros módulos les llega ya decidida, nunca el rol.
pub fn marcas_visibles(rol: &str, asignadas: Vec<MarcaId>) -> MarcasVisibles {
    if rol == ROL_ADMINISTRADOR || rol == ROL_GERENCIA || asignadas.is_empty() {
        MarcasVisibles::Todas
    } else {
        MarcasVisibles::Solo(asignadas)
    }
}

/// Las marcas pedidas para una persona, sin repetir y ordenadas. Vacío es válido (quita todas las restricciones); más de
/// [`MAX_MARCAS_POR_PERSONA`] distintas, no. La usa el caso de uso de asignar antes de comprobar las marcas con empresas.
pub fn marcas_pedidas(pedidas: &[MarcaId]) -> Result<Vec<MarcaId>, ErrorDato> {
    let distintas: BTreeSet<MarcaId> = pedidas.iter().copied().collect();
    if distintas.len() > MAX_MARCAS_POR_PERSONA {
        return Err(ErrorDato {
            campo: "marcas",
            motivo: format!("máximo {MAX_MARCAS_POR_PERSONA} marcas por persona"),
        });
    }
    Ok(distintas.into_iter().collect())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::miembro::ROLES_BASE;
    use uuid::Uuid;

    const A: MarcaId = MarcaId::desde(Uuid::from_u128(1));
    const B: MarcaId = MarcaId::desde(Uuid::from_u128(2));

    #[test]
    fn los_cinco_roles_sin_marcas_asignadas_ven_todas() {
        // Aceptación: 019-R2
        for rol in ROLES_BASE {
            assert_eq!(marcas_visibles(rol, vec![]), MarcasVisibles::Todas, "{rol}");
        }
    }

    #[test]
    fn administrador_y_gerencia_ven_todas_aunque_tengan_marcas_asignadas() {
        // Aceptación: 019-R2
        for rol in [ROL_ADMINISTRADOR, ROL_GERENCIA] {
            assert_eq!(marcas_visibles(rol, vec![A]), MarcasVisibles::Todas, "{rol}");
        }
    }

    #[test]
    fn los_otros_tres_roles_con_marcas_asignadas_ven_solo_esas() {
        // Aceptación: 019-R2
        let otros = ROLES_BASE
            .into_iter()
            .filter(|r| ![ROL_ADMINISTRADOR, ROL_GERENCIA].contains(r))
            .collect::<Vec<_>>();
        assert_eq!(otros.len(), 3);
        for rol in otros {
            assert_eq!(
                marcas_visibles(rol, vec![A, B]),
                MarcasVisibles::Solo(vec![A, B]),
                "{rol}"
            );
        }
    }

    #[test]
    fn un_rol_propio_se_trata_como_los_que_se_restringen() {
        // Un rol que no es base no es Administrador ni Gerencia: con marcas asignadas, solo esas. El nombre es exacto.
        assert_eq!(marcas_visibles("Propio", vec![A]), MarcasVisibles::Solo(vec![A]));
        assert_eq!(
            marcas_visibles("gerencia", vec![A]),
            MarcasVisibles::Solo(vec![A])
        );
    }

    #[test]
    fn gerencia_es_un_rol_base() {
        assert!(ROLES_BASE.contains(&ROL_GERENCIA));
    }

    #[test]
    fn las_marcas_pedidas_salen_sin_repetir_y_ordenadas() {
        assert_eq!(marcas_pedidas(&[B, A, B]).unwrap(), vec![A, B]);
        assert_eq!(marcas_pedidas(&[]).unwrap(), Vec::<MarcaId>::new());
    }

    #[test]
    fn mas_marcas_que_el_tope_no_se_aceptan_y_justo_el_tope_si() {
        let de = |n: usize| -> Vec<MarcaId> {
            (0..n as u128)
                .map(|i| MarcaId::desde(Uuid::from_u128(i + 1)))
                .collect()
        };
        assert_eq!(
            marcas_pedidas(&de(MAX_MARCAS_POR_PERSONA)).unwrap().len(),
            MAX_MARCAS_POR_PERSONA
        );
        let e = marcas_pedidas(&de(MAX_MARCAS_POR_PERSONA + 1)).unwrap_err();
        assert_eq!(e.campo, "marcas");
    }
}
