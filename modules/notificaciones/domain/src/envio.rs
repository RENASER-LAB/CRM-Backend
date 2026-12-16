//! El envío: lo que se quiere mandar ([`NuevoEnvio`]) y el envío ya tomado de la cola ([`Envio`]).

use crate::reintentos::{Decision, FalloEnvio, Motivo, PoliticaReintentos};
use crate::valores::{Asunto, Clave, Correo, Cuerpo, ErrorDato, NombreDestinatario};
use kernel::EmpresaId;
use uuid::Uuid;

/// Id de un envío. Lo genera la base con `uuidv7()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EnvioId(Uuid);

impl EnvioId {
    /// Envuelve un `Uuid` que ya existe.
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

/// En qué punto de su vida está un envío en la cola.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEnvio {
    /// Espera su turno o su próximo intento.
    Pendiente,
    /// El servidor de correo lo aceptó.
    Enviado,
    /// No se va a intentar más.
    Fallido,
}

impl EstadoEnvio {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pendiente => "pendiente",
            Self::Enviado => "enviado",
            Self::Fallido => "fallido",
        }
    }

    /// Lee el texto de la base; `None` si no es uno de los tres estados.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "pendiente" => Some(Self::Pendiente),
            "enviado" => Some(Self::Enviado),
            "fallido" => Some(Self::Fallido),
            _ => None,
        }
    }
}

/// Los textos de un envío tal como llegan, todavía sin validar.
#[derive(Debug, Clone, Copy)]
pub struct DatosEnvio<'a> {
    pub clave: &'a str,
    pub correo: &'a str,
    pub nombre: &'a str,
    pub asunto: &'a str,
    pub cuerpo: &'a str,
}

/// Un correo por enviar, con todos sus datos válidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoEnvio {
    clave: Clave,
    correo: Correo,
    nombre: NombreDestinatario,
    asunto: Asunto,
    cuerpo: Cuerpo,
}

impl NuevoEnvio {
    /// Valida cada dato; el primero que falla dice qué campo y por qué.
    pub fn validar(d: &DatosEnvio<'_>) -> Result<Self, ErrorDato> {
        Ok(Self {
            clave: Clave::nueva(d.clave)?,
            correo: Correo::nuevo(d.correo)?,
            nombre: NombreDestinatario::nuevo(d.nombre)?,
            asunto: Asunto::nuevo(d.asunto)?,
            cuerpo: Cuerpo::nuevo(d.cuerpo)?,
        })
    }

    /// La clave de idempotencia: el mismo hecho arma siempre la misma.
    pub fn clave(&self) -> &Clave {
        &self.clave
    }

    /// El correo del destinatario.
    pub fn correo(&self) -> &Correo {
        &self.correo
    }

    /// El nombre del destinatario.
    pub fn nombre(&self) -> &NombreDestinatario {
        &self.nombre
    }

    /// El asunto.
    pub fn asunto(&self) -> &Asunto {
        &self.asunto
    }

    /// El cuerpo.
    pub fn cuerpo(&self) -> &Cuerpo {
        &self.cuerpo
    }
}

/// Un envío que un trabajador tomó de la cola para intentarlo. `intentos` ya cuenta este intento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envio {
    id: EnvioId,
    empresa: EmpresaId,
    intentos: u32,
    contenido: NuevoEnvio,
}

impl Envio {
    /// Reconstruye el envío con lo que guarda la cola (que ya se validó al encolar) y vuelve a validarlo: un dato roto
    /// en la base se rechaza en vez de mandarse.
    pub fn cargar(
        id: EnvioId,
        empresa: EmpresaId,
        intentos: u32,
        d: &DatosEnvio<'_>,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            id,
            empresa,
            intentos,
            contenido: NuevoEnvio::validar(d)?,
        })
    }

    /// El id del envío.
    pub fn id(&self) -> EnvioId {
        self.id
    }

    /// La empresa a la que pertenece.
    pub fn empresa(&self) -> EmpresaId {
        self.empresa
    }

    /// Cuántas veces se tomó para enviarse, contando la actual. Sirve de candado al registrar el resultado.
    pub fn intentos(&self) -> u32 {
        self.intentos
    }

    /// Lo que se va a mandar.
    pub fn contenido(&self) -> &NuevoEnvio {
        &self.contenido
    }

    /// Decide qué sigue tras este intento, según la política: enviado; fallido si el fallo es permanente o ya no quedan
    /// intentos; o reintentar con la espera que toca. Es pura: no toca la base ni la hora.
    pub fn decidir(&self, resultado: Result<(), FalloEnvio>, politica: &PoliticaReintentos) -> Decision {
        match resultado {
            Ok(()) => Decision::Enviado,
            Err(FalloEnvio::Permanente(motivo)) => Decision::Fallido { motivo },
            Err(FalloEnvio::Transitorio(motivo)) if self.intentos >= politica.tope_intentos() => {
                Decision::Fallido {
                    motivo: Motivo::nuevo(&format!("se agotaron los intentos: {}", motivo.como_texto())),
                }
            }
            Err(FalloEnvio::Transitorio(motivo)) => Decision::Reintentar {
                espera: politica.espera_tras(self.intentos),
                motivo,
            },
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;

    fn datos() -> DatosEnvio<'static> {
        DatosEnvio {
            clave: "persona-agregada:e1:u1",
            correo: "Rosa@Renaser.pe",
            nombre: "Rosa Quispe",
            asunto: "Te agregaron",
            cuerpo: "Hola Rosa",
        }
    }

    fn envio(intentos: u32) -> Envio {
        Envio::cargar(
            EnvioId::desde(Uuid::from_u128(1)),
            EmpresaId::desde(Uuid::from_u128(2)),
            intentos,
            &datos(),
        )
        .unwrap()
    }

    fn politica() -> PoliticaReintentos {
        PoliticaReintentos::nueva(3, Duration::from_secs(10), Duration::from_secs(60))
    }

    #[test]
    fn un_envio_valido_se_normaliza() {
        let n = NuevoEnvio::validar(&datos()).unwrap();
        assert_eq!(n.correo().como_texto(), "rosa@renaser.pe");
    }

    #[test]
    fn cada_dato_invalido_dice_su_campo() {
        for (campo, cambio) in [
            (
                "clave",
                DatosEnvio {
                    clave: "con espacio",
                    ..datos()
                },
            ),
            (
                "correo",
                DatosEnvio {
                    correo: "rosa",
                    ..datos()
                },
            ),
            (
                "nombre",
                DatosEnvio {
                    nombre: "",
                    ..datos()
                },
            ),
            (
                "asunto",
                DatosEnvio {
                    asunto: "a\nb",
                    ..datos()
                },
            ),
            (
                "cuerpo",
                DatosEnvio {
                    cuerpo: " ",
                    ..datos()
                },
            ),
        ] {
            assert_eq!(NuevoEnvio::validar(&cambio).unwrap_err().campo, campo);
        }
    }

    #[test]
    fn el_estado_se_guarda_y_se_lee_igual() {
        for e in [EstadoEnvio::Pendiente, EstadoEnvio::Enviado, EstadoEnvio::Fallido] {
            assert_eq!(EstadoEnvio::desde_texto(e.como_texto()), Some(e));
        }
        assert_eq!(EstadoEnvio::desde_texto("borrado"), None);
    }

    #[test]
    fn enviado_es_enviado() {
        assert_eq!(envio(1).decidir(Ok(()), &politica()), Decision::Enviado);
    }

    // Aceptación: 010-R5
    #[test]
    fn un_fallo_permanente_no_se_reintenta_aunque_queden_intentos() {
        let d = envio(1).decidir(
            Err(FalloEnvio::Permanente(Motivo::nuevo("smtp 550"))),
            &politica(),
        );
        assert_eq!(
            d,
            Decision::Fallido {
                motivo: Motivo::nuevo("smtp 550")
            }
        );
    }

    // Aceptación: 010-R5
    #[test]
    fn un_fallo_transitorio_reintenta_con_espera_creciente() {
        let t = || Err(FalloEnvio::Transitorio(Motivo::nuevo("smtp 451")));
        assert_eq!(
            envio(1).decidir(t(), &politica()),
            Decision::Reintentar {
                espera: Duration::from_secs(10),
                motivo: Motivo::nuevo("smtp 451")
            }
        );
        assert_eq!(
            envio(2).decidir(t(), &politica()),
            Decision::Reintentar {
                espera: Duration::from_secs(20),
                motivo: Motivo::nuevo("smtp 451")
            }
        );
    }

    // Aceptación: 010-R5
    #[test]
    fn al_llegar_al_tope_de_intentos_el_transitorio_pasa_a_fallido() {
        let d = envio(3).decidir(
            Err(FalloEnvio::Transitorio(Motivo::nuevo("smtp 451"))),
            &politica(),
        );
        assert_eq!(
            d,
            Decision::Fallido {
                motivo: Motivo::nuevo("se agotaron los intentos: smtp 451")
            }
        );
    }
}
