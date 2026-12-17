//! Invitaciones: una persona se invita por correo con un rol y entra a la empresa al aceptar. Reglas puras (sin hora ni
//! aleatoriedad propias, ARCH-05): la hora llega como parámetro. Las usa `usuarios-application` y las guarda
//! `usuarios-outbound`; el token nunca aparece aquí, solo su hash vive en la base.

use crate::valores::{Correo, ErrorDato, NombrePersona};
use kernel::{EmpresaId, RolId, UsuarioId};
use std::fmt;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Cuánto vale una invitación desde que se manda o se reenvía. Decisión por confirmar con el dueño (spec 013, pieza B).
pub const VIGENCIA_INVITACION: Duration = Duration::days(7);

/// Cuántas veces se puede mandar una misma invitación: el primer envío (al invitar) cuenta. Tope contra el abuso del correo
/// (decisión del dueño, 2026-12-16).
pub const MAX_ENVIOS_POR_INVITACION: i32 = 5;

/// Lo mínimo que tiene que pasar entre dos envíos de la misma invitación.
pub const ESPERA_ENTRE_ENVIOS: Duration = Duration::minutes(1);

/// Cuántas invitaciones puede crear una empresa dentro de la ventana [`VENTANA_DE_INVITACIONES`] (cuentan las creadas, aunque
/// luego se hayan anulado o aceptado).
pub const MAX_INVITACIONES_POR_VENTANA: i64 = 50;

/// La ventana en la que se cuentan las invitaciones creadas por empresa.
pub const VENTANA_DE_INVITACIONES: Duration = Duration::hours(24);

/// Qué tope contra el abuso del correo se pasó. Hacia afuera, 429 con un código propio por cada uno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TopeDeCorreo {
    #[error("la invitación ya se mandó el máximo de veces")]
    DemasiadosEnvios,
    #[error("hay que esperar antes de volver a mandar la invitación")]
    EnvioMuyReciente,
    #[error("la empresa ya creó el máximo de invitaciones por día")]
    DemasiadasInvitaciones,
}

/// Id de una invitación. Lo genera la base con `uuidv7()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InvitacionId(Uuid);

impl InvitacionId {
    /// Envuelve un `Uuid` que ya existe (de la base o de la ruta HTTP).
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// El `Uuid` de adentro, para guardarlo o enviarlo.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for InvitacionId {
    /// Lo muestra como el `Uuid`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Cómo va a entrar la persona invitada. Con contraseña, el backend le crea la cuenta en Keycloak; con Google solo acepta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccesoInvitado {
    Contrasena,
    Google,
}

impl AccesoInvitado {
    /// El texto con que viaja y se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Contrasena => "contrasena",
            Self::Google => "google",
        }
    }

    /// Lee el acceso desde su texto; otro texto es un dato inválido del campo `acceso`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "contrasena" => Ok(Self::Contrasena),
            "google" => Ok(Self::Google),
            _ => Err(ErrorDato {
                campo: "acceso",
                motivo: "usa contrasena o google".into(),
            }),
        }
    }
}

/// El estado que se guarda. «Vencida» no se guarda: se calcula con [`Invitacion::estado_en`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoInvitacion {
    Pendiente,
    Aceptada,
    Anulada,
}

impl EstadoInvitacion {
    /// El texto con que se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pendiente => "pendiente",
            Self::Aceptada => "aceptada",
            Self::Anulada => "anulada",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "pendiente" => Ok(Self::Pendiente),
            "aceptada" => Ok(Self::Aceptada),
            "anulada" => Ok(Self::Anulada),
            _ => Err(ErrorDato {
                campo: "estado",
                motivo: "usa pendiente, aceptada o anulada".into(),
            }),
        }
    }
}

/// Lo que se ve de una invitación: lo guardado más el vencimiento, que depende de la hora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoVisible {
    Pendiente,
    Vencida,
    Aceptada,
    Anulada,
}

impl EstadoVisible {
    /// El texto con que se muestra.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pendiente => "pendiente",
            Self::Vencida => "vencida",
            Self::Aceptada => "aceptada",
            Self::Anulada => "anulada",
        }
    }
}

/// Lo que hace falta para invitar, ya validado: el correo en minúsculas, el nombre limpio y cómo entrará.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaInvitacion {
    pub correo: Correo,
    pub nombre: NombrePersona,
    pub acceso: AccesoInvitado,
}

impl NuevaInvitacion {
    /// Valida los tres datos con sus reglas ([`Correo::nuevo`], [`NombrePersona::nuevo`], [`AccesoInvitado::desde_texto`]).
    pub fn validar(correo: &str, nombre: &str, acceso: &str) -> Result<Self, ErrorDato> {
        Ok(Self {
            correo: Correo::nuevo(correo)?,
            nombre: NombrePersona::nuevo(nombre)?,
            acceso: AccesoInvitado::desde_texto(acceso)?,
        })
    }
}

/// Por qué una invitación no se puede aceptar. Hacia afuera todas se muestran igual (no revelar cuál fue); la causa va a las
/// trazas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MotivoNoValida {
    #[error("la invitación ya no está pendiente")]
    NoPendiente,
    #[error("la invitación venció")]
    Vencida,
    #[error("la sesión es de otro correo")]
    OtroCorreo,
}

/// Una invitación tal como está guardada (sin su token).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitacion {
    pub id: InvitacionId,
    pub empresa: EmpresaId,
    pub correo: Correo,
    pub nombre: NombrePersona,
    pub rol: RolId,
    pub acceso: AccesoInvitado,
    pub estado: EstadoInvitacion,
    /// Quién invitó; `None` si lo hizo admin-plataforma sin membresía.
    pub invitado_por: Option<UsuarioId>,
    /// Cuántas veces se mandó (1 al invitar, +1 por cada reenvío).
    pub envios: i32,
    pub expira_en: OffsetDateTime,
    pub creado_en: OffsetDateTime,
}

impl Invitacion {
    /// Cuándo vence una invitación mandada `ahora`: [`VIGENCIA_INVITACION`] después.
    pub fn vence_desde(ahora: OffsetDateTime) -> OffsetDateTime {
        ahora + VIGENCIA_INVITACION
    }

    /// Si pasó su plazo. Vence justo en `expira_en`: desde ese instante ya no sirve.
    pub fn vencida_en(&self, ahora: OffsetDateTime) -> bool {
        ahora >= self.expira_en
    }

    /// El estado que ve quien la lista: una pendiente cuyo plazo pasó es `Vencida`.
    pub fn estado_en(&self, ahora: OffsetDateTime) -> EstadoVisible {
        match self.estado {
            EstadoInvitacion::Aceptada => EstadoVisible::Aceptada,
            EstadoInvitacion::Anulada => EstadoVisible::Anulada,
            EstadoInvitacion::Pendiente if self.vencida_en(ahora) => EstadoVisible::Vencida,
            EstadoInvitacion::Pendiente => EstadoVisible::Pendiente,
        }
    }

    /// ¿Se puede aceptar con una sesión de ese correo verificado? Solo si sigue pendiente, no venció y el correo es el MISMO
    /// que se invitó (ya en minúsculas, como lo deja [`Correo`]).
    pub fn comprobar_aceptacion(
        &self,
        correo_de_la_sesion: &str,
        ahora: OffsetDateTime,
    ) -> Result<(), MotivoNoValida> {
        if self.estado != EstadoInvitacion::Pendiente {
            return Err(MotivoNoValida::NoPendiente);
        }
        if self.vencida_en(ahora) {
            return Err(MotivoNoValida::Vencida);
        }
        if self.correo.como_texto() != correo_de_la_sesion.trim().to_lowercase() {
            return Err(MotivoNoValida::OtroCorreo);
        }
        Ok(())
    }

    /// ¿Se puede mandar otra vez una invitación que se mandó `envios` veces, la última a `ultimo_envio`? No si ya se mandó
    /// [`MAX_ENVIOS_POR_INVITACION`] veces ni si pasó menos de [`ESPERA_ENTRE_ENVIOS`]. La hora llega de afuera (ARCH-05). Es
    /// la regla que PostgreSQL hace cumplir en la misma sentencia que reenvía, y la que cumplen los dobles de las pruebas.
    pub fn comprobar_reenvio(
        envios: i32,
        ultimo_envio: OffsetDateTime,
        ahora: OffsetDateTime,
    ) -> Result<(), TopeDeCorreo> {
        if envios >= MAX_ENVIOS_POR_INVITACION {
            return Err(TopeDeCorreo::DemasiadosEnvios);
        }
        if ahora - ultimo_envio < ESPERA_ENTRE_ENVIOS {
            return Err(TopeDeCorreo::EnvioMuyReciente);
        }
        Ok(())
    }

    /// ¿Puede la empresa crear otra invitación, si ya creó `creadas_en_la_ventana` en las últimas
    /// [`VENTANA_DE_INVITACIONES`]? No si llegó a [`MAX_INVITACIONES_POR_VENTANA`].
    pub fn comprobar_alta(creadas_en_la_ventana: i64) -> Result<(), TopeDeCorreo> {
        if creadas_en_la_ventana >= MAX_INVITACIONES_POR_VENTANA {
            return Err(TopeDeCorreo::DemasiadasInvitaciones);
        }
        Ok(())
    }

    /// ¿Se puede reenviar o anular? Solo una pendiente (vencida o no): lo aceptado y lo anulado ya no cambia.
    pub fn se_puede_cambiar(&self) -> bool {
        self.estado == EstadoInvitacion::Pendiente
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// 2026-12-16 10:00 UTC, sin la macro `datetime!` (su `feature` de `time` no está aprobado).
    const AHORA: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1_797_415_200) {
        Ok(t) => t,
        Err(_) => OffsetDateTime::UNIX_EPOCH,
    };

    fn invitacion(estado: EstadoInvitacion) -> Invitacion {
        Invitacion {
            id: InvitacionId::desde(Uuid::from_u128(1)),
            empresa: EmpresaId::desde(Uuid::from_u128(2)),
            correo: Correo::nuevo("Rosa@Renaser.pe").unwrap(),
            nombre: NombrePersona::nuevo("Rosa Quispe").unwrap(),
            rol: RolId::desde(Uuid::from_u128(3)),
            acceso: AccesoInvitado::Contrasena,
            estado,
            invitado_por: None,
            envios: 1,
            expira_en: Invitacion::vence_desde(AHORA),
            creado_en: AHORA,
        }
    }

    #[test]
    fn vence_a_los_siete_dias() {
        assert_eq!(
            Invitacion::vence_desde(AHORA).unix_timestamp(),
            AHORA.unix_timestamp() + 7 * 86_400
        );
    }

    #[test]
    fn nueva_invitacion_valida_correo_nombre_y_acceso() {
        let n = NuevaInvitacion::validar(" Rosa@Renaser.PE ", " Rosa   Quispe ", "google").unwrap();
        assert_eq!(n.correo.como_texto(), "rosa@renaser.pe");
        assert_eq!(n.nombre.como_texto(), "Rosa Quispe");
        assert_eq!(n.acceso, AccesoInvitado::Google);
        // El camino que falla: cada dato malo dice su campo.
        for (c, n, a, campo) in [
            ("rosa", "Rosa", "google", "correo"),
            ("rosa@renaser.pe", "R", "google", "nombre"),
            ("rosa@renaser.pe", "Rosa", "huella", "acceso"),
        ] {
            assert_eq!(NuevaInvitacion::validar(c, n, a).unwrap_err().campo, campo);
        }
    }

    #[test]
    fn el_estado_visible_distingue_la_vencida() {
        let i = invitacion(EstadoInvitacion::Pendiente);
        assert_eq!(i.estado_en(AHORA), EstadoVisible::Pendiente);
        assert_eq!(i.estado_en(i.expira_en), EstadoVisible::Vencida);
        assert_eq!(
            invitacion(EstadoInvitacion::Aceptada).estado_en(i.expira_en),
            EstadoVisible::Aceptada
        );
        assert_eq!(
            invitacion(EstadoInvitacion::Anulada).estado_en(AHORA),
            EstadoVisible::Anulada
        );
    }

    // Aceptación: 013-R7
    #[test]
    fn acepta_solo_pendiente_vigente_y_del_mismo_correo() {
        let i = invitacion(EstadoInvitacion::Pendiente);
        assert_eq!(i.comprobar_aceptacion("rosa@renaser.pe", AHORA), Ok(()));
        assert_eq!(i.comprobar_aceptacion(" ROSA@renaser.pe ", AHORA), Ok(()));
        // Los caminos que fallan.
        assert_eq!(
            i.comprobar_aceptacion("otra@renaser.pe", AHORA),
            Err(MotivoNoValida::OtroCorreo)
        );
        assert_eq!(
            i.comprobar_aceptacion("rosa@renaser.pe", i.expira_en),
            Err(MotivoNoValida::Vencida)
        );
        for e in [EstadoInvitacion::Aceptada, EstadoInvitacion::Anulada] {
            assert_eq!(
                invitacion(e).comprobar_aceptacion("rosa@renaser.pe", AHORA),
                Err(MotivoNoValida::NoPendiente)
            );
        }
    }

    // Aceptación: 013-R14
    // Seguridad: el reenvío tiene tope de envíos y espera mínima (abuso del correo).
    #[test]
    fn el_reenvio_tiene_tope_de_cinco_envios_y_un_minuto_de_espera() {
        let un_minuto = AHORA + ESPERA_ENTRE_ENVIOS;
        assert_eq!(Invitacion::comprobar_reenvio(1, AHORA, un_minuto), Ok(()));
        assert_eq!(Invitacion::comprobar_reenvio(4, AHORA, un_minuto), Ok(()));
        // Los caminos que fallan: el quinto envío ya es el último y un segundo antes del minuto aún es pronto.
        assert_eq!(
            Invitacion::comprobar_reenvio(5, AHORA, un_minuto),
            Err(TopeDeCorreo::DemasiadosEnvios)
        );
        assert_eq!(
            Invitacion::comprobar_reenvio(2, AHORA, un_minuto - Duration::seconds(1)),
            Err(TopeDeCorreo::EnvioMuyReciente)
        );
        // Si fallan las dos, manda el tope de envíos (el que no se arregla esperando).
        assert_eq!(
            Invitacion::comprobar_reenvio(5, AHORA, AHORA),
            Err(TopeDeCorreo::DemasiadosEnvios)
        );
    }

    // Aceptación: 013-R14
    // Seguridad: una empresa crea como máximo 50 invitaciones por día (abuso del correo).
    #[test]
    fn una_empresa_crea_como_maximo_cincuenta_invitaciones_por_dia() {
        assert_eq!(Invitacion::comprobar_alta(0), Ok(()));
        assert_eq!(Invitacion::comprobar_alta(49), Ok(()));
        assert_eq!(
            Invitacion::comprobar_alta(50),
            Err(TopeDeCorreo::DemasiadasInvitaciones)
        );
        assert_eq!(VENTANA_DE_INVITACIONES, Duration::hours(24));
    }

    #[test]
    fn solo_la_pendiente_se_puede_cambiar() {
        assert!(invitacion(EstadoInvitacion::Pendiente).se_puede_cambiar());
        assert!(!invitacion(EstadoInvitacion::Aceptada).se_puede_cambiar());
        assert!(!invitacion(EstadoInvitacion::Anulada).se_puede_cambiar());
    }

    #[test]
    fn los_textos_de_acceso_y_estado_van_y_vuelven() {
        for a in [AccesoInvitado::Contrasena, AccesoInvitado::Google] {
            assert_eq!(AccesoInvitado::desde_texto(a.como_texto()), Ok(a));
        }
        for e in [
            EstadoInvitacion::Pendiente,
            EstadoInvitacion::Aceptada,
            EstadoInvitacion::Anulada,
        ] {
            assert_eq!(EstadoInvitacion::desde_texto(e.como_texto()), Ok(e));
        }
        assert!(EstadoInvitacion::desde_texto("vencida").is_err());
    }
}
