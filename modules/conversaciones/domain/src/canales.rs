//! Los canales de redes que da de alta y edita el Administrador (spec 026): Facebook, Instagram y TikTok. Son datos ya
//! validados: el caso de uso los arma en la frontera y el adaptador de salida los guarda sin volver a decidir nada. Editar es
//! parcial: lo que no viene no cambia, y la marca distingue «no vino» (`None`) de «vino vacío» (`Some(None)`, la quita). La
//! plataforma de un canal no cambia (otra plataforma es otro canal) y WhatsApp se administra por sus líneas.

use crate::error::ErrorDato;
use crate::estados::{EstadoDeCanal, RedSocial};
use crate::valores::{IdExterno, NombreDeCanal};
use kernel::MarcaId;

/// Un canal de una red social nuevo. Nace `conectado`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoCanal {
    pub red: RedSocial,
    pub nombre: NombreDeCanal,
    pub id_externo: IdExterno,
    pub marca: Option<MarcaId>,
    pub requiere_autorizacion: bool,
}

impl NuevoCanal {
    /// Valida cada dato del alta. Una plataforma que no es de [`RedSocial`] es un dato inválido del campo `plataforma`; WhatsApp
    /// lleva un motivo propio, porque sus números se dan de alta por las líneas.
    pub fn nuevo(
        plataforma: &str,
        nombre: &str,
        id_externo: &str,
        marca: Option<MarcaId>,
        requiere_autorizacion: bool,
    ) -> Result<Self, ErrorDato> {
        let red = RedSocial::desde_texto(plataforma).map_err(|e| {
            if plataforma == "whatsapp" {
                ErrorDato::nuevo(
                    "plataforma",
                    "los números de WhatsApp se dan de alta en las líneas, no aquí",
                )
            } else {
                e
            }
        })?;
        Ok(Self {
            red,
            nombre: NombreDeCanal::nuevo(nombre)?,
            id_externo: IdExterno::nuevo(id_externo)?,
            marca,
            requiere_autorizacion,
        })
    }
}

/// Lo que cambia de un canal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CambiosCanal {
    pub nombre: Option<NombreDeCanal>,
    pub marca: Option<Option<MarcaId>>,
    pub estado: Option<EstadoDeCanal>,
    pub requiere_autorizacion: Option<bool>,
}

impl CambiosCanal {
    /// Valida lo que vino. Si no vino nada, no hay nada que cambiar.
    pub fn nuevo(
        nombre: Option<&str>,
        marca: Option<Option<MarcaId>>,
        estado: Option<&str>,
        requiere_autorizacion: Option<bool>,
    ) -> Result<Self, ErrorDato> {
        let c = Self {
            nombre: nombre.map(NombreDeCanal::nuevo).transpose()?,
            marca,
            estado: estado.map(EstadoDeCanal::desde_texto).transpose()?,
            requiere_autorizacion,
        };
        if c == Self::default() {
            return Err(ErrorDato::nuevo("cambios", "no hay nada que cambiar"));
        }
        Ok(c)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn un_canal_nuevo_valida_plataforma_nombre_e_id_externo() {
        let marca = MarcaId::desde(Uuid::new_v4());
        let c = NuevoCanal::nuevo("facebook", " Escuela ", "1234567890", Some(marca), true).unwrap();
        assert_eq!(c.red, RedSocial::Facebook);
        assert_eq!(c.nombre.como_texto(), "Escuela");
        assert_eq!(c.marca, Some(marca));
        assert!(c.requiere_autorizacion);
        for (p, n, i, campo) in [
            ("youtube", "x", "1", "plataforma"),
            ("whatsapp", "x", "1", "plataforma"),
            ("tiktok", "", "1", "nombre"),
            ("tiktok", &"a".repeat(121), "1", "nombre"),
            ("instagram", "x", "", "id_externo"),
            ("instagram", "x", "con espacio", "id_externo"),
        ] {
            assert_eq!(
                NuevoCanal::nuevo(p, n, i, None, false).unwrap_err().campo,
                campo,
                "{p} {n} {i}"
            );
        }
    }

    #[test]
    fn el_motivo_de_whatsapp_manda_a_las_lineas() {
        let e = NuevoCanal::nuevo("whatsapp", "x", "1", None, false).unwrap_err();
        assert!(e.motivo.contains("líneas"), "{e}");
    }

    #[test]
    fn editar_distingue_no_vino_de_vino_vacio_y_exige_algo() {
        assert_eq!(
            CambiosCanal::nuevo(None, None, None, None).unwrap_err().campo,
            "cambios"
        );
        let quita = CambiosCanal::nuevo(None, Some(None), None, None).unwrap();
        assert_eq!(quita.marca, Some(None));
        let todo = CambiosCanal::nuevo(Some("Nuevo"), None, Some("desconectado"), Some(false)).unwrap();
        assert_eq!(todo.estado, Some(EstadoDeCanal::Desconectado));
        assert_eq!(todo.requiere_autorizacion, Some(false));
        assert_eq!(
            CambiosCanal::nuevo(None, None, Some("roto"), None)
                .unwrap_err()
                .campo,
            "estado"
        );
        assert_eq!(
            CambiosCanal::nuevo(Some(" "), None, None, None)
                .unwrap_err()
                .campo,
            "nombre"
        );
    }
}
