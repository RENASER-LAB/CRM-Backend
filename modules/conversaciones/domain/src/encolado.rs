//! La plantilla que otro módulo pide enviar (spec 026): el nombre con que se busca y los valores con que se llena. Son datos ya
//! validados: el caso de uso los arma en la frontera y el adaptador de salida los guarda sin volver a decidir nada. Los valores van en
//! orden (`{{1}}`, `{{2}}`…) y los aplica quien envía. La clave, si viene, hace el pedido idempotente (D13).

use crate::error::ErrorDato;
use crate::valores::{ClaveDeEncolado, NombreDePlantilla, VariableDePlantilla};

/// Cuántas variables lleva una plantilla como máximo.
pub const MAXIMO_VARIABLES: usize = 20;

/// Una plantilla por enviar: su nombre, sus variables y, si quien la pide quiere poder repetir el pedido sin duplicarlo, su clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlantillaAEnviar {
    pub nombre: NombreDePlantilla,
    pub variables: Vec<VariableDePlantilla>,
    pub clave: Option<ClaveDeEncolado>,
}

impl PlantillaAEnviar {
    /// Valida el nombre ([`NombreDePlantilla`]) y las variables: hasta [`MAXIMO_VARIABLES`], cada una de 1 a 1024 caracteres, sin
    /// caracteres de control ni saltos de línea (ver [`VariableDePlantilla`]), y la clave ([`ClaveDeEncolado`]) si viene. El campo
    /// del error dice cuál falló (`nombre`, `variables` o `clave`).
    pub fn nuevo(nombre: &str, variables: &[String], clave: Option<&str>) -> Result<Self, ErrorDato> {
        if variables.len() > MAXIMO_VARIABLES {
            return Err(ErrorDato::nuevo(
                "variables",
                format!("una plantilla lleva hasta {MAXIMO_VARIABLES} variables"),
            ));
        }
        Ok(Self {
            nombre: NombreDePlantilla::nuevo(nombre)?,
            variables: variables
                .iter()
                .map(|v| VariableDePlantilla::nuevo(v))
                .collect::<Result<_, _>>()?,
            clave: clave.map(ClaveDeEncolado::nuevo).transpose()?,
        })
    }

    /// Las variables como textos, en orden.
    pub fn variables_como_texto(&self) -> Vec<&str> {
        self.variables.iter().map(|v| v.como_texto()).collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_el_nombre_y_las_variables() {
        let p = PlantillaAEnviar::nuevo("recordatorio", &["Ana".into(), " 20 de diciembre ".into()], None)
            .unwrap();
        assert_eq!(p.variables_como_texto(), vec!["Ana", "20 de diciembre"]);
        assert!(
            PlantillaAEnviar::nuevo("recordatorio", &[], None)
                .unwrap()
                .variables
                .is_empty()
        );
        let veintiuna: Vec<String> = (0..21).map(|n| n.to_string()).collect();
        for (nombre, variables, campo) in [
            ("", vec![], "nombre"),
            ("recordatorio", vec!["".to_owned()], "variables"),
            ("recordatorio", vec!["a".repeat(1025)], "variables"),
            ("recordatorio", vec!["con\0nulo".to_owned()], "variables"),
            ("recordatorio", veintiuna, "variables"),
        ] {
            assert_eq!(
                PlantillaAEnviar::nuevo(nombre, &variables, None)
                    .unwrap_err()
                    .campo,
                campo
            );
        }
    }

    #[test]
    fn la_clave_se_limpia_y_respeta_su_largo() {
        let p = PlantillaAEnviar::nuevo("recordatorio", &[], Some(" cita-123 ")).unwrap();
        assert_eq!(p.clave.unwrap().como_texto(), "cita-123");
        assert!(
            PlantillaAEnviar::nuevo("recordatorio", &[], None)
                .unwrap()
                .clave
                .is_none()
        );
        for mala in ["", "  ", "con\0nulo", &"a".repeat(201)] {
            assert_eq!(
                PlantillaAEnviar::nuevo("recordatorio", &[], Some(mala))
                    .unwrap_err()
                    .campo,
                "clave",
                "{mala:?}"
            );
        }
    }
}
