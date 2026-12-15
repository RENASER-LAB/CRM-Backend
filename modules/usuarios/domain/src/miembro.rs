//! Roles de una empresa y la membresía de una persona en ella.

use crate::valores::{Correo, ErrorDato, NombrePersona};
use kernel::{RolId, UsuarioId, Version};
use std::collections::HashSet;
use time::OffsetDateTime;

/// Los roles con que nace toda empresa: los cinco del frontend. Son del sistema y no se borran.
pub const ROLES_BASE: [&str; 5] = [
    "Gerencia",
    "Marketing",
    "Coordinación de marketing",
    "Atención al cliente",
    "Administrador",
];

/// Cuáles de los [`ROLES_BASE`] no están entre los roles que la empresa ya tiene (por nombre). Es una función pura: el
/// almacén le pasa los nombres y crea solo los que devuelve, sin contar ni comparar nada por su cuenta.
pub fn roles_base_que_faltan<'a>(tiene: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    let tiene: HashSet<&str> = tiene.into_iter().collect();
    ROLES_BASE
        .into_iter()
        .filter(|nombre| !tiene.contains(nombre))
        .collect()
}

/// Un rol de una empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rol {
    pub id: RolId,
    pub nombre: String,
    pub es_sistema: bool,
}

/// Estado de la membresía de una persona en una empresa. Suspender no borra: se puede reactivar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoMembresia {
    Activa,
    Suspendida,
}

impl EstadoMembresia {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Activa => "activa",
            Self::Suspendida => "suspendida",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "activa" => Ok(Self::Activa),
            "suspendida" => Ok(Self::Suspendida),
            _ => Err(ErrorDato {
                campo: "estado",
                motivo: "usa activa o suspendida".into(),
            }),
        }
    }
}

/// Lo necesario para sumar una persona a una empresa, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoMiembro {
    pub correo: Correo,
    pub nombre: NombrePersona,
}

impl NuevoMiembro {
    /// Valida correo y nombre con sus tipos y devuelve el primer error.
    pub fn validar(correo: &str, nombre: &str) -> Result<Self, ErrorDato> {
        Ok(Self {
            correo: Correo::nuevo(correo)?,
            nombre: NombrePersona::nuevo(nombre)?,
        })
    }
}

/// Una persona dentro de una empresa: quién es, con qué rol y en qué estado. Se arma desde el almacén. El nombre es el
/// que le puso esta empresa: otra empresa puede llamarla distinto y no ve este (issue #3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Miembro {
    pub usuario_id: UsuarioId,
    pub correo: Correo,
    pub nombre: NombrePersona,
    pub rol: Rol,
    pub estado: EstadoMembresia,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

impl Miembro {
    /// El estado al que pasa si se pide `objetivo`, o `None` si ya está ahí: repetirlo no cambia nada.
    pub fn transicion_a(&self, objetivo: EstadoMembresia) -> Option<EstadoMembresia> {
        (self.estado != objetivo).then_some(objetivo)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn faltan_solo_los_roles_base_que_la_empresa_no_tiene() {
        assert_eq!(roles_base_que_faltan([]), ROLES_BASE.to_vec());
        assert_eq!(
            roles_base_que_faltan(["Gerencia", "Administrador", "Otro rol"]),
            vec!["Marketing", "Coordinación de marketing", "Atención al cliente"]
        );
        assert!(roles_base_que_faltan(ROLES_BASE).is_empty());
    }

    #[test]
    fn hay_cinco_roles_base_sin_repetir() {
        let mut v = ROLES_BASE.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), 5);
    }

    #[test]
    fn nuevo_miembro_devuelve_el_campo_que_falla() {
        assert_eq!(
            NuevoMiembro::validar("mal", "Rosa Quispe").unwrap_err().campo,
            "correo"
        );
        assert_eq!(
            NuevoMiembro::validar("rosa@renaser.pe", "R").unwrap_err().campo,
            "nombre"
        );
    }

    #[test]
    fn suspender_una_membresia_suspendida_no_cambia_nada() {
        let m = Miembro {
            usuario_id: UsuarioId::desde(uuid::Uuid::nil()),
            correo: Correo::nuevo("rosa@renaser.pe").unwrap(),
            nombre: NombrePersona::nuevo("Rosa Quispe").unwrap(),
            rol: Rol {
                id: RolId::desde(uuid::Uuid::nil()),
                nombre: "Gerencia".into(),
                es_sistema: true,
            },
            estado: EstadoMembresia::Suspendida,
            version: Version(1),
            creado_en: OffsetDateTime::UNIX_EPOCH,
        };
        assert_eq!(m.transicion_a(EstadoMembresia::Suspendida), None);
        assert_eq!(
            m.transicion_a(EstadoMembresia::Activa),
            Some(EstadoMembresia::Activa)
        );
    }
}
