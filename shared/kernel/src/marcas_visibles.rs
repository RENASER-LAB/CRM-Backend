//! Qué marcas de una empresa ve una persona (spec 019, ABAC). Es el contrato entre `usuarios`, que decide cuáles son, y los
//! módulos que tienen algo con marca (publicaciones, chats, seguimiento…), que filtran con ellas. Vive aquí porque lo
//! nombran las capas de aplicación de varios módulos y ninguna puede depender de la API de otro (arquitectura, sección 3).

use crate::{Actor, MarcaId, UsuarioId};
use uuid::Uuid;

/// Las marcas que ve una persona en una empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarcasVisibles {
    /// Todas las de la empresa, también las que se creen después.
    Todas,
    /// Solo estas. Vacía significa ninguna: es lo que se devuelve cuando no hay a quién preguntarle (se niega por defecto).
    Solo(Vec<MarcaId>),
}

impl MarcasVisibles {
    /// Lo que se sabe de las marcas del actor sin preguntarle a nadie, para que cada módulo con algo que lleve marca (publicaciones,
    /// chats, seguimiento, eventos, ventas) no copie la regla. El admin-plataforma ve todas (puede todo, como en
    /// [`Actor::puede`]); un actor sin persona enlazada y sin ser admin-plataforma, ninguna (se niega por defecto). En los demás
    /// casos no se sabe: devuelve `Err` con la persona, a la que hay que preguntarle con `ConsultaPersonas::marcas_visibles`
    /// de usuarios. Se llama después de comprobar el permiso: no decide si el actor puede ver lo que pide, solo de qué marcas.
    pub fn de_actor(actor: &Actor) -> Result<Self, UsuarioId> {
        if actor.admin_plataforma {
            return Ok(Self::Todas);
        }
        match actor.usuario {
            Some(usuario) => Err(usuario),
            None => Ok(Self::Solo(Vec::new())),
        }
    }

    /// ¿Ve esta marca? Con [`MarcasVisibles::Todas`], siempre; con [`MarcasVisibles::Solo`], si está en la lista. Lo usan
    /// los casos de uso para ocultar (404) lo que tiene una marca que la persona no ve.
    pub fn permite(&self, marca: MarcaId) -> bool {
        match self {
            Self::Todas => true,
            Self::Solo(marcas) => marcas.contains(&marca),
        }
    }

    /// El filtro para SQL: `None` si ve todas (no se filtra) o los ids a los que se limita (`marca_id = ANY($n)`).
    pub fn como_filtro(&self) -> Option<Vec<Uuid>> {
        match self {
            Self::Todas => None,
            Self::Solo(marcas) => Some(marcas.iter().map(|m| m.valor()).collect()),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const A: MarcaId = MarcaId::desde(Uuid::from_u128(1));
    const B: MarcaId = MarcaId::desde(Uuid::from_u128(2));

    #[test]
    fn todas_permite_cualquier_marca_y_no_filtra() {
        assert!(MarcasVisibles::Todas.permite(A) && MarcasVisibles::Todas.permite(B));
        assert_eq!(MarcasVisibles::Todas.como_filtro(), None);
    }

    #[test]
    fn solo_permite_las_de_su_lista_y_filtra_por_ellas() {
        let v = MarcasVisibles::Solo(vec![A]);
        assert!(v.permite(A));
        assert!(!v.permite(B));
        assert_eq!(v.como_filtro(), Some(vec![A.valor()]));
    }

    #[test]
    fn solo_vacia_no_permite_ninguna() {
        let v = MarcasVisibles::Solo(vec![]);
        assert!(!v.permite(A));
        assert_eq!(v.como_filtro(), Some(vec![]));
    }

    fn actor(usuario: Option<u128>, admin_plataforma: bool) -> Actor {
        Actor {
            usuario: usuario.map(|u| UsuarioId::desde(Uuid::from_u128(u))),
            admin_plataforma,
            membresias: vec![],
        }
    }

    #[test]
    fn el_admin_de_plataforma_ve_todas_con_o_sin_persona() {
        for usuario in [None, Some(9)] {
            assert_eq!(
                MarcasVisibles::de_actor(&actor(usuario, true)),
                Ok(MarcasVisibles::Todas)
            );
        }
    }

    #[test]
    fn un_actor_sin_persona_ni_ser_admin_de_plataforma_no_ve_ninguna() {
        assert_eq!(
            MarcasVisibles::de_actor(&actor(None, false)),
            Ok(MarcasVisibles::Solo(vec![]))
        );
    }

    #[test]
    fn una_persona_hay_que_preguntarla_y_se_devuelve_su_id() {
        assert_eq!(
            MarcasVisibles::de_actor(&actor(Some(9), false)),
            Err(UsuarioId::desde(Uuid::from_u128(9)))
        );
    }
}
