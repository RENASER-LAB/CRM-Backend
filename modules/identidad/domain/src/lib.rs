//! Dominio de identidad: lo que Keycloak dice de un token y las reglas para convertirlo en sesión del CRM. Sin red ni
//! base: los datos llegan ya leídos por el adaptador de salida (ARCH-01, ARCH-05).

/// Rol de realm de Keycloak que administra la plataforma completa (FR-004 y FR-011).
pub const ROL_ADMIN_PLATAFORMA: &str = "admin-plataforma";

/// Rol de realm de Keycloak de la cuenta de servicio del bot externo (spec 017, D5): solo ella usa `/v1/bot`, y ella no sirve
/// para las rutas de las personas.
pub const ROL_BOT: &str = "bot";

/// Tamaño máximo de un token, en bytes. Los de Keycloak miden 1 a 2 KB; uno más grande se rechaza sin preguntar a
/// Keycloak, así nadie infla la memoria ni las llamadas con tokens enormes.
pub const TOPE_TOKEN: usize = 4096;

/// Revisa el token tal como llegó, antes de la introspección: no vacío y dentro de [`TOPE_TOKEN`].
pub fn revisar_token(token: &str) -> Result<(), ErrorSesion> {
    if token.is_empty() || token.len() > TOPE_TOKEN {
        return Err(ErrorSesion::TokenFueraDeTamano);
    }
    Ok(())
}

/// Lo que devuelve la introspección de Keycloak (RFC 7662) para un token, tal cual.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DatosToken {
    pub activo: bool,
    pub emisor: Option<String>,
    pub sujeto: Option<String>,
    pub correo: Option<String>,
    pub correo_verificado: bool,
    pub roles: Vec<String>,
    /// El cliente de Keycloak al que se emitió el token (`client_id`, RFC 7662): en una cuenta de servicio, el cliente mismo.
    pub cliente: Option<String>,
}

/// Por qué un token no da una sesión.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorSesion {
    #[error("el token no está activo")]
    Inactivo,
    #[error("el token no dice quién es su emisor o su sujeto")]
    SinCuenta,
    #[error("el token está vacío o es demasiado grande")]
    TokenFueraDeTamano,
    #[error("la persona de ese correo ya está enlazada a otra cuenta de Keycloak")]
    PersonaDeOtraCuenta,
}

/// Una sesión válida: la cuenta de Keycloak (emisor y sujeto) y lo que se sabe de ella. Solo existe si el token está
/// activo; se arma con [`Sesion::desde`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sesion {
    emisor: String,
    sujeto: String,
    correo_verificado: Option<String>,
    admin_plataforma: bool,
    bot: bool,
    cliente: Option<String>,
}

impl Sesion {
    /// Valida lo que dijo Keycloak: activo y con emisor y sujeto. El correo solo se guarda si viene verificado, en
    /// minúsculas, para que nadie se enlace con un correo ajeno (FR-010).
    pub fn desde(d: DatosToken) -> Result<Self, ErrorSesion> {
        if !d.activo {
            return Err(ErrorSesion::Inactivo);
        }
        let (Some(emisor), Some(sujeto)) = (d.emisor, d.sujeto) else {
            return Err(ErrorSesion::SinCuenta);
        };
        if emisor.is_empty() || sujeto.is_empty() {
            return Err(ErrorSesion::SinCuenta);
        }
        let correo_verificado = d
            .correo
            .filter(|c| d.correo_verificado && !c.trim().is_empty())
            .map(|c| c.trim().to_lowercase());
        Ok(Self {
            emisor,
            sujeto,
            correo_verificado,
            admin_plataforma: d.roles.iter().any(|r| r == ROL_ADMIN_PLATAFORMA),
            bot: d.roles.iter().any(|r| r == ROL_BOT),
            cliente: d.cliente.filter(|c| !c.trim().is_empty()),
        })
    }

    /// Quién emitió el token (el realm de Keycloak); con el sujeto, identifica la cuenta.
    pub fn emisor(&self) -> &str {
        &self.emisor
    }

    /// La cuenta dentro del realm (`sub`). No cambia aunque la persona cambie de correo.
    pub fn sujeto(&self) -> &str {
        &self.sujeto
    }

    /// El correo con el que se puede enlazar la cuenta a una persona; `None` si Keycloak no lo dio verificado.
    pub fn correo_para_enlazar(&self) -> Option<&str> {
        self.correo_verificado.as_deref()
    }

    /// ¿Es la cuenta de servicio del bot (rol de realm [`ROL_BOT`])?
    pub fn es_bot(&self) -> bool {
        self.bot
    }

    /// El cliente de Keycloak del token, si lo dijo: con él se sabe de qué número es la cuenta del bot.
    pub fn cliente(&self) -> Option<&str> {
        self.cliente.as_deref()
    }

    /// ¿Tiene el rol de realm [`ROL_ADMIN_PLATAFORMA`]?
    pub fn admin_plataforma(&self) -> bool {
        self.admin_plataforma
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn activo() -> DatosToken {
        DatosToken {
            activo: true,
            emisor: Some("http://keycloak/realms/crm".into()),
            sujeto: Some("abc".into()),
            correo: Some(" Rosa@Renaser.pe ".into()),
            correo_verificado: true,
            roles: vec!["offline_access".into()],
            cliente: None,
        }
    }

    #[test]
    fn un_token_activo_da_sesion_con_el_correo_normalizado() {
        let s = Sesion::desde(activo()).unwrap();
        assert_eq!((s.emisor(), s.sujeto()), ("http://keycloak/realms/crm", "abc"));
        assert_eq!(s.correo_para_enlazar(), Some("rosa@renaser.pe"));
        assert!(!s.admin_plataforma());
    }

    #[test]
    fn un_token_inactivo_no_da_sesion() {
        let d = DatosToken {
            activo: false,
            ..activo()
        };
        assert_eq!(Sesion::desde(d), Err(ErrorSesion::Inactivo));
    }

    #[test]
    fn sin_emisor_o_sujeto_no_hay_sesion() {
        let sin_sujeto = DatosToken {
            sujeto: None,
            ..activo()
        };
        let vacio = DatosToken {
            emisor: Some(String::new()),
            ..activo()
        };
        assert_eq!(Sesion::desde(sin_sujeto), Err(ErrorSesion::SinCuenta));
        assert_eq!(Sesion::desde(vacio), Err(ErrorSesion::SinCuenta));
    }

    #[test]
    fn un_correo_sin_verificar_no_sirve_para_enlazar() {
        let d = DatosToken {
            correo_verificado: false,
            ..activo()
        };
        assert_eq!(Sesion::desde(d).unwrap().correo_para_enlazar(), None);
    }

    #[test]
    fn un_token_vacio_o_mas_grande_que_el_tope_se_rechaza() {
        assert_eq!(revisar_token(""), Err(ErrorSesion::TokenFueraDeTamano));
        assert_eq!(
            revisar_token(&"a".repeat(TOPE_TOKEN + 1)),
            Err(ErrorSesion::TokenFueraDeTamano)
        );
        assert_eq!(revisar_token(&"a".repeat(TOPE_TOKEN)), Ok(()));
    }

    #[test]
    fn el_cliente_del_token_se_guarda_si_trae_algo() {
        let con = DatosToken {
            cliente: Some("bot-linea-a".into()),
            ..activo()
        };
        assert_eq!(Sesion::desde(con).unwrap().cliente(), Some("bot-linea-a"));
        for vacio in [None, Some(String::new()), Some("  ".into())] {
            let d = DatosToken {
                cliente: vacio,
                ..activo()
            };
            assert_eq!(Sesion::desde(d).unwrap().cliente(), None);
        }
    }

    #[test]
    fn el_rol_bot_se_reconoce_y_no_se_confunde_con_otro() {
        let con_bot = DatosToken {
            roles: vec![ROL_BOT.into()],
            ..activo()
        };
        assert!(Sesion::desde(con_bot).unwrap().es_bot());
        for otro in ["Bot", "bot ", "admin-plataforma", "robot"] {
            let d = DatosToken {
                roles: vec![otro.into()],
                ..activo()
            };
            assert!(!Sesion::desde(d).unwrap().es_bot(), "{otro}");
        }
        assert!(!Sesion::desde(activo()).unwrap().es_bot());
    }

    #[test]
    fn el_rol_admin_plataforma_se_reconoce() {
        let d = DatosToken {
            roles: vec![ROL_ADMIN_PLATAFORMA.into()],
            ..activo()
        };
        assert!(Sesion::desde(d).unwrap().admin_plataforma());
    }
}
