//! El contacto, sus identidades y los datos validados para crearlo o cambiarlo.

use crate::consentimiento::Consentimiento;
use crate::valores::{Correo, Documento, ErrorDato, IdWhatsapp, NombreContacto, Telefono};
use kernel::{ContactoId, Version};
use time::OffsetDateTime;
use uuid::Uuid;

/// Qué clase de dato identifica al contacto. Un contacto puede tener uno de cada clase como principal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoIdentidad {
    Telefono,
    WhatsappId,
    Email,
}

impl TipoIdentidad {
    /// El texto que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Telefono => "telefono",
            Self::WhatsappId => "whatsapp_id",
            Self::Email => "email",
        }
    }

    /// Lee el tipo desde su texto; uno desconocido es un dato inválido (de la base: una falla interna).
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "telefono" => Ok(Self::Telefono),
            "whatsapp_id" => Ok(Self::WhatsappId),
            "email" => Ok(Self::Email),
            _ => Err(ErrorDato::de("tipo", "usa telefono, whatsapp_id o email")),
        }
    }
}

/// Id de una identidad de un contacto (la fila de su teléfono, correo o id de WhatsApp). Lo genera la base con `uuidv7()`; sirve
/// para quitarla (`DELETE …/identidades/{identidad_id}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentidadId(Uuid);

impl IdentidadId {
    /// Envuelve un `Uuid` que ya existe (de la base o de la ruta HTTP).
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

/// Una de las formas de encontrar al contacto: su teléfono, su correo o su id de WhatsApp. Se arma desde el almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identidad {
    pub id: IdentidadId,
    pub tipo: TipoIdentidad,
    pub valor: String,
    pub es_principal: bool,
}

/// Una persona de la empresa: sus datos, cómo encontrarla y lo que aceptó. Se arma desde el almacén.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contacto {
    pub id: ContactoId,
    pub nombre: Option<NombreContacto>,
    pub documento: Option<Documento>,
    pub identidades: Vec<Identidad>,
    /// Lo que dice hoy cada par (finalidad, canal): el último consentimiento registrado.
    pub consentimientos: Vec<Consentimiento>,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

impl Contacto {
    /// El valor de la identidad principal de ese tipo, si la tiene.
    pub fn principal(&self, tipo: TipoIdentidad) -> Option<&str> {
        self.identidades
            .iter()
            .find(|i| i.tipo == tipo && i.es_principal)
            .map(|i| i.valor.as_str())
    }
}

/// Lo que llega sin validar para crear un contacto: textos tal como los mandó quien pide.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatosContacto<'a> {
    pub nombre: Option<&'a str>,
    pub tipo_documento: Option<&'a str>,
    pub numero_documento: Option<&'a str>,
    pub telefono: Option<&'a str>,
    pub correo: Option<&'a str>,
    pub whatsapp_id: Option<&'a str>,
}

/// Lo necesario para crear un contacto, ya validado: al menos una identidad y el documento completo o ausente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoContacto {
    pub nombre: Option<NombreContacto>,
    pub documento: Option<Documento>,
    pub telefono: Option<Telefono>,
    pub correo: Option<Correo>,
    pub whatsapp_id: Option<IdWhatsapp>,
}

/// Junta el tipo y el número de un documento: los dos o ninguno; uno solo es un dato inválido del campo `documento`.
fn documento_de(tipo: Option<&str>, numero: Option<&str>) -> Result<Option<Documento>, ErrorDato> {
    match (tipo, numero) {
        (Some(t), Some(n)) => Documento::nuevo(t, n).map(Some),
        (None, None) => Ok(None),
        _ => Err(ErrorDato::de(
            "documento",
            "el tipo y el número del documento van juntos",
        )),
    }
}

impl NuevoContacto {
    /// Valida cada dato con su tipo y devuelve el primer error. Exige al menos una identidad (teléfono, correo o id de
    /// WhatsApp): sin ninguna, el contacto no se podría encontrar ni escribir.
    pub fn validar(d: DatosContacto<'_>) -> Result<Self, ErrorDato> {
        let nuevo = Self {
            nombre: d.nombre.map(NombreContacto::nuevo).transpose()?,
            documento: documento_de(d.tipo_documento, d.numero_documento)?,
            telefono: d.telefono.map(Telefono::nuevo).transpose()?,
            correo: d.correo.map(Correo::nuevo).transpose()?,
            whatsapp_id: d.whatsapp_id.map(IdWhatsapp::nuevo).transpose()?,
        };
        if nuevo.telefono.is_none() && nuevo.correo.is_none() && nuevo.whatsapp_id.is_none() {
            return Err(ErrorDato::de(
                "identidades",
                "manda al menos un teléfono, un correo o un id de WhatsApp",
            ));
        }
        Ok(nuevo)
    }

    /// Las identidades que se guardan, de a una por tipo y todas principales: (tipo, valor).
    pub fn identidades(&self) -> Vec<(TipoIdentidad, &str)> {
        let mut v = Vec::with_capacity(3);
        if let Some(t) = &self.telefono {
            v.push((TipoIdentidad::Telefono, t.como_texto()));
        }
        if let Some(c) = &self.correo {
            v.push((TipoIdentidad::Email, c.como_texto()));
        }
        if let Some(w) = &self.whatsapp_id {
            v.push((TipoIdentidad::WhatsappId, w.como_texto()));
        }
        v
    }
}

/// Una identidad que se agrega a un contacto que ya existe, validada según su tipo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaIdentidad {
    pub tipo: TipoIdentidad,
    /// El valor ya normalizado: teléfono E.164, correo en minúsculas o id de WhatsApp sin espacios.
    pub valor: String,
}

impl NuevaIdentidad {
    /// Valida el `tipo` (`telefono`, `whatsapp_id` o `email`) y el `valor` con el tipo de valor que le toca
    /// ([`Telefono`], [`Correo`] o [`IdWhatsapp`]). Un valor malo es un dato inválido del campo `valor`.
    pub fn validar(tipo: &str, valor: &str) -> Result<Self, ErrorDato> {
        let tipo = TipoIdentidad::desde_texto(tipo)?;
        let normalizado = match tipo {
            TipoIdentidad::Telefono => Telefono::nuevo(valor).map(|t| t.como_texto().to_owned()),
            TipoIdentidad::Email => Correo::nuevo(valor).map(|c| c.como_texto().to_owned()),
            TipoIdentidad::WhatsappId => IdWhatsapp::nuevo(valor).map(|w| w.como_texto().to_owned()),
        };
        normalizado
            .map(|valor| Self { tipo, valor })
            .map_err(|e| ErrorDato::de("valor", &e.motivo))
    }
}

/// Lo que llega sin validar para editar: cada campo puede venir (con valor o `null` para quitarlo) o no venir.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatosCambio<'a> {
    pub nombre: Option<Option<&'a str>>,
    pub tipo_documento: Option<Option<&'a str>>,
    pub numero_documento: Option<Option<&'a str>>,
}

/// Lo que se cambia de un contacto, ya validado. `None` deja el campo como está; `Some(None)` lo quita.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambiosContacto {
    pub nombre: Option<Option<NombreContacto>>,
    pub documento: Option<Option<Documento>>,
}

impl CambiosContacto {
    /// Valida los campos que vienen. El documento se cambia o se quita entero: tipo y número vienen los dos con valor, los
    /// dos con `null`, o ninguno. Si no viene ningún campo, no hay nada que cambiar.
    pub fn validar(d: DatosCambio<'_>) -> Result<Self, ErrorDato> {
        let documento = match (d.tipo_documento, d.numero_documento) {
            (None, None) => None,
            (Some(t), Some(n)) => Some(documento_de(t, n)?),
            _ => {
                return Err(ErrorDato::de(
                    "documento",
                    "el tipo y el número del documento van juntos",
                ));
            }
        };
        let nombre = match d.nombre {
            None => None,
            Some(n) => Some(n.map(NombreContacto::nuevo).transpose()?),
        };
        if nombre.is_none() && documento.is_none() {
            return Err(ErrorDato::de("cambios", "manda al menos un campo para cambiar"));
        }
        Ok(Self { nombre, documento })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn con_telefono() -> DatosContacto<'static> {
        DatosContacto {
            telefono: Some("+51987654321"),
            ..DatosContacto::default()
        }
    }

    #[test]
    fn crear_exige_al_menos_una_identidad() {
        let e = NuevoContacto::validar(DatosContacto::default()).unwrap_err();
        assert_eq!(e.campo, "identidades");
        let solo_nombre = DatosContacto {
            nombre: Some("Rosa Quispe"),
            ..DatosContacto::default()
        };
        assert_eq!(
            NuevoContacto::validar(solo_nombre).unwrap_err().campo,
            "identidades"
        );
        for d in [
            con_telefono(),
            DatosContacto {
                correo: Some("rosa@renaser.pe"),
                ..DatosContacto::default()
            },
            DatosContacto {
                whatsapp_id: Some("51987654321"),
                ..DatosContacto::default()
            },
        ] {
            assert!(NuevoContacto::validar(d).is_ok());
        }
    }

    #[test]
    fn crear_devuelve_el_campo_que_falla() {
        let casos: [(DatosContacto, &str); 5] = [
            (
                DatosContacto {
                    telefono: Some("987"),
                    ..con_telefono()
                },
                "telefono",
            ),
            (
                DatosContacto {
                    correo: Some("mal"),
                    ..con_telefono()
                },
                "correo",
            ),
            (
                DatosContacto {
                    whatsapp_id: Some("  "),
                    ..con_telefono()
                },
                "whatsapp_id",
            ),
            (
                DatosContacto {
                    nombre: Some("R"),
                    ..con_telefono()
                },
                "nombre",
            ),
            (
                DatosContacto {
                    tipo_documento: Some("dni"),
                    ..con_telefono()
                },
                "documento",
            ),
        ];
        for (datos, campo) in casos {
            assert_eq!(NuevoContacto::validar(datos).unwrap_err().campo, campo);
        }
    }

    #[test]
    fn las_identidades_salen_de_a_una_por_tipo_en_orden_fijo() {
        let n = NuevoContacto::validar(DatosContacto {
            nombre: Some(" rosa  quispe "),
            telefono: Some("+51 987 654 321"),
            correo: Some("Rosa@Renaser.pe"),
            whatsapp_id: Some("51987654321"),
            tipo_documento: Some("dni"),
            numero_documento: Some("12345678"),
        })
        .unwrap();
        assert_eq!(n.nombre.as_ref().unwrap().como_texto(), "rosa quispe");
        assert_eq!(
            n.identidades(),
            vec![
                (TipoIdentidad::Telefono, "+51987654321"),
                (TipoIdentidad::Email, "rosa@renaser.pe"),
                (TipoIdentidad::WhatsappId, "51987654321"),
            ]
        );
    }

    #[test]
    fn una_identidad_nueva_se_valida_segun_su_tipo_y_dice_el_campo_valor() {
        // 015-R17
        for (tipo, valor, esperado) in [
            ("telefono", " +51 987 654 321 ", "+51987654321"),
            ("email", "Rosa@Renaser.PE", "rosa@renaser.pe"),
            ("whatsapp_id", " 51987654321 ", "51987654321"),
        ] {
            assert_eq!(
                NuevaIdentidad::validar(tipo, valor).unwrap().valor,
                esperado,
                "{tipo}"
            );
        }
        for (tipo, malo) in [
            ("telefono", "987654321"),
            ("telefono", ""),
            ("email", "sin-arroba"),
            ("whatsapp_id", "con espacio"),
            ("whatsapp_id", ""),
        ] {
            assert_eq!(
                NuevaIdentidad::validar(tipo, malo).unwrap_err().campo,
                "valor",
                "{tipo} {malo:?}"
            );
        }
        for tipo in ["correo", "Telefono", "", "sms"] {
            assert_eq!(
                NuevaIdentidad::validar(tipo, "x").unwrap_err().campo,
                "tipo",
                "{tipo:?}"
            );
        }
    }

    #[test]
    fn el_tipo_de_identidad_vuelve_a_su_texto_y_uno_desconocido_no() {
        for t in [
            TipoIdentidad::Telefono,
            TipoIdentidad::WhatsappId,
            TipoIdentidad::Email,
        ] {
            assert_eq!(TipoIdentidad::desde_texto(t.como_texto()).unwrap(), t);
        }
        assert!(TipoIdentidad::desde_texto("correo").is_err());
    }

    #[test]
    fn editar_distingue_no_venir_de_venir_null() {
        let c = CambiosContacto::validar(DatosCambio {
            nombre: Some(None),
            ..DatosCambio::default()
        })
        .unwrap();
        assert_eq!(c.nombre, Some(None));
        assert_eq!(c.documento, None);
        let c = CambiosContacto::validar(DatosCambio {
            nombre: Some(Some("Ana Ríos")),
            tipo_documento: Some(Some("ce")),
            numero_documento: Some(Some("a12345678")),
        })
        .unwrap();
        assert_eq!(c.nombre.unwrap().unwrap().como_texto(), "Ana Ríos");
        assert_eq!(c.documento.unwrap().unwrap().numero.como_texto(), "A12345678");
        let c = CambiosContacto::validar(DatosCambio {
            tipo_documento: Some(None),
            numero_documento: Some(None),
            ..DatosCambio::default()
        })
        .unwrap();
        assert_eq!(c.documento, Some(None));
    }

    #[test]
    fn editar_rechaza_el_documento_a_medias_y_no_cambiar_nada() {
        for d in [
            DatosCambio {
                tipo_documento: Some(Some("dni")),
                ..DatosCambio::default()
            },
            DatosCambio {
                numero_documento: Some(Some("12345678")),
                ..DatosCambio::default()
            },
            DatosCambio {
                tipo_documento: Some(Some("dni")),
                numero_documento: Some(None),
                ..DatosCambio::default()
            },
            DatosCambio {
                tipo_documento: Some(None),
                numero_documento: Some(Some("12345678")),
                ..DatosCambio::default()
            },
        ] {
            assert_eq!(CambiosContacto::validar(d).unwrap_err().campo, "documento");
        }
        assert_eq!(
            CambiosContacto::validar(DatosCambio::default())
                .unwrap_err()
                .campo,
            "cambios"
        );
        assert_eq!(
            CambiosContacto::validar(DatosCambio {
                nombre: Some(Some("R")),
                ..DatosCambio::default()
            })
            .unwrap_err()
            .campo,
            "nombre"
        );
    }
}
