//! La conexión: la cuenta de IA de una empresa (su suscripción de ChatGPT o una clave de API) y su estado. Los cambios de
//! estado son métodos con intención, no setters, y ninguno lee la hora: `ahora` llega como parámetro (ARCH-05).

use crate::valores::{ConexionId, EstadoConexion, Metodo, Proveedor};
use std::time::Duration;
use time::OffsetDateTime;

/// Cuánto se espera para volver a intentar cuando el proveedor dijo «sin cupo» pero no dijo cuándo vuelve.
pub const ESPERA_SIN_CUPO_POR_DEFECTO: Duration = Duration::from_secs(60 * 60);

/// Por qué una conexión no es válida o no puede cambiar de estado.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConexion {
    /// Con la suscripción solo se entra a OpenAI; DeepSeek es solo con clave de API (CHECK de `conexiones_ia`).
    #[error("el método {metodo} no sirve con el proveedor {proveedor}")]
    MetodoNoSirveConProveedor {
        metodo: &'static str,
        proveedor: &'static str,
    },
    /// Una conexión lista para usarse necesita la referencia a su secreto (nunca el secreto mismo).
    #[error("una conexión {estado} necesita la referencia a su secreto")]
    SinSecreto { estado: &'static str },
    /// El estado actual no permite ese cambio (por ejemplo, vencer una revocada).
    #[error("una conexión {desde} no puede pasar a {hacia}")]
    Transicion {
        desde: &'static str,
        hacia: &'static str,
    },
}

/// Lo que pasa si se intenta usar la conexión ahora, para que la ruta decida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disponibilidad {
    /// Se puede llamar. `recupera_cupo` es `true` si estaba sin cupo y la hora de vuelta ya pasó: si la llamada sale bien,
    /// hay que dejarla activa de nuevo.
    Libre { recupera_cupo: bool },
    /// Sin cupo hasta `vuelve_en`: no se llama (no se gasta ni se pasa a otra conexión de pago).
    SinCupo { vuelve_en: OffsetDateTime },
    /// La sesión venció: la reconecta una persona.
    Vencida,
    /// Por vincular o revocada: no se usa.
    Apagada,
}

/// Los datos de una conexión tal como vienen de la base, todavía sin validar.
#[derive(Debug, Clone)]
pub struct DatosConexion {
    pub id: ConexionId,
    pub proveedor: Proveedor,
    pub metodo: Metodo,
    pub estado: EstadoConexion,
    pub cupo_vuelve_en: Option<OffsetDateTime>,
    pub secreto_ref: Option<String>,
}

/// La cuenta de IA de una empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conexion {
    id: ConexionId,
    proveedor: Proveedor,
    metodo: Metodo,
    estado: EstadoConexion,
    cupo_vuelve_en: Option<OffsetDateTime>,
    secreto_ref: Option<String>,
}

impl Conexion {
    /// Valida lo que viene de la base y arma la conexión: el método tiene que servir con el proveedor y, si está activa o
    /// sin cupo, tiene que tener su referencia de secreto. La usa [`crate::elegir_ruta`] y la leen los adaptadores.
    pub fn cargar(datos: DatosConexion) -> Result<Self, ErrorConexion> {
        if datos.metodo != Metodo::ClaveApi && datos.proveedor != Proveedor::Openai {
            return Err(ErrorConexion::MetodoNoSirveConProveedor {
                metodo: datos.metodo.como_texto(),
                proveedor: datos.proveedor.como_texto(),
            });
        }
        let usable = matches!(datos.estado, EstadoConexion::Activa | EstadoConexion::SinCupo);
        let con_secreto = datos.secreto_ref.as_deref().is_some_and(|s| !s.trim().is_empty());
        if usable && !con_secreto {
            return Err(ErrorConexion::SinSecreto {
                estado: datos.estado.como_texto(),
            });
        }
        Ok(Self {
            id: datos.id,
            proveedor: datos.proveedor,
            metodo: datos.metodo,
            estado: datos.estado,
            cupo_vuelve_en: datos.cupo_vuelve_en,
            secreto_ref: datos.secreto_ref,
        })
    }

    pub const fn id(&self) -> ConexionId {
        self.id
    }

    pub const fn proveedor(&self) -> Proveedor {
        self.proveedor
    }

    pub const fn metodo(&self) -> Metodo {
        self.metodo
    }

    pub const fn estado(&self) -> EstadoConexion {
        self.estado
    }

    pub const fn cupo_vuelve_en(&self) -> Option<OffsetDateTime> {
        self.cupo_vuelve_en
    }

    /// La referencia al secreto (una carpeta de sesión, el nombre de una llave), nunca el secreto.
    pub fn secreto_ref(&self) -> Option<&str> {
        self.secreto_ref.as_deref()
    }

    /// ¿Se puede llamar ahora? Activa, sí. Sin cupo, solo si la hora de vuelta ya pasó (o no se sabe cuál era). Las demás,
    /// no. La recibe [`crate::elegir_ruta`] para decidir sin llamar.
    pub fn disponibilidad(&self, ahora: OffsetDateTime) -> Disponibilidad {
        match self.estado {
            EstadoConexion::Activa => Disponibilidad::Libre { recupera_cupo: false },
            EstadoConexion::SinCupo => match self.cupo_vuelve_en {
                Some(vuelve_en) if vuelve_en > ahora => Disponibilidad::SinCupo { vuelve_en },
                _ => Disponibilidad::Libre { recupera_cupo: true },
            },
            EstadoConexion::Vencida => Disponibilidad::Vencida,
            EstadoConexion::PorVincular | EstadoConexion::Revocada => Disponibilidad::Apagada,
        }
    }

    /// El proveedor dijo «sin cupo»: queda sin cupo hasta `vuelve_en`. Solo desde activa o sin cupo.
    pub fn quedar_sin_cupo(&mut self, vuelve_en: OffsetDateTime) -> Result<(), ErrorConexion> {
        self.exigir_en_uso(EstadoConexion::SinCupo)?;
        self.estado = EstadoConexion::SinCupo;
        self.cupo_vuelve_en = Some(vuelve_en);
        Ok(())
    }

    /// El proveedor rechazó la sesión: queda vencida, sin hora de vuelta. Solo desde activa o sin cupo.
    pub fn vencer(&mut self) -> Result<(), ErrorConexion> {
        self.exigir_en_uso(EstadoConexion::Vencida)?;
        self.estado = EstadoConexion::Vencida;
        self.cupo_vuelve_en = None;
        Ok(())
    }

    /// Volvió el cupo y la llamada salió bien: queda activa. Solo desde sin cupo.
    pub fn recuperar_cupo(&mut self) -> Result<(), ErrorConexion> {
        if self.estado != EstadoConexion::SinCupo {
            return Err(self.transicion(EstadoConexion::Activa));
        }
        self.estado = EstadoConexion::Activa;
        self.cupo_vuelve_en = None;
        Ok(())
    }

    /// Solo una conexión en uso (activa o sin cupo) puede pasar a `hacia`.
    fn exigir_en_uso(&self, hacia: EstadoConexion) -> Result<(), ErrorConexion> {
        match self.estado {
            EstadoConexion::Activa | EstadoConexion::SinCupo => Ok(()),
            _ => Err(self.transicion(hacia)),
        }
    }

    /// El error de una transición que el estado actual no permite.
    fn transicion(&self, hacia: EstadoConexion) -> ErrorConexion {
        ErrorConexion::Transicion {
            desde: self.estado.como_texto(),
            hacia: hacia.como_texto(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    const AHORA: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn datos(estado: EstadoConexion) -> DatosConexion {
        DatosConexion {
            id: ConexionId::desde(Uuid::from_u128(1)),
            proveedor: Proveedor::Openai,
            metodo: Metodo::Siwc,
            estado,
            cupo_vuelve_en: None,
            secreto_ref: Some("sesiones/renaser".into()),
        }
    }

    fn en(segundos: i64) -> OffsetDateTime {
        AHORA + time::Duration::seconds(segundos)
    }

    #[test]
    fn deepseek_solo_se_acepta_con_clave_de_api() {
        let mut d = datos(EstadoConexion::Activa);
        d.proveedor = Proveedor::Deepseek;
        assert!(matches!(
            Conexion::cargar(d.clone()),
            Err(ErrorConexion::MetodoNoSirveConProveedor { .. })
        ));
        d.metodo = Metodo::ClaveApi;
        assert!(Conexion::cargar(d).is_ok());
    }

    #[test]
    fn activa_o_sin_cupo_sin_secreto_no_se_acepta_pero_por_vincular_si() {
        for estado in [EstadoConexion::Activa, EstadoConexion::SinCupo] {
            for secreto in [None, Some("  ".to_owned())] {
                let mut d = datos(estado);
                d.secreto_ref = secreto;
                assert!(matches!(
                    Conexion::cargar(d),
                    Err(ErrorConexion::SinSecreto { .. })
                ));
            }
        }
        let mut d = datos(EstadoConexion::PorVincular);
        d.secreto_ref = None;
        assert!(Conexion::cargar(d).is_ok());
    }

    #[test]
    fn la_disponibilidad_depende_del_estado_y_de_la_hora() {
        let c = |e| Conexion::cargar(datos(e)).unwrap();
        assert_eq!(
            c(EstadoConexion::Activa).disponibilidad(AHORA),
            Disponibilidad::Libre { recupera_cupo: false }
        );
        assert_eq!(
            c(EstadoConexion::Vencida).disponibilidad(AHORA),
            Disponibilidad::Vencida
        );
        assert_eq!(
            c(EstadoConexion::Revocada).disponibilidad(AHORA),
            Disponibilidad::Apagada
        );
        assert_eq!(
            c(EstadoConexion::PorVincular).disponibilidad(AHORA),
            Disponibilidad::Apagada
        );

        let mut sin = datos(EstadoConexion::SinCupo);
        sin.cupo_vuelve_en = Some(en(60));
        let sin = Conexion::cargar(sin).unwrap();
        assert_eq!(
            sin.disponibilidad(AHORA),
            Disponibilidad::SinCupo { vuelve_en: en(60) }
        );
        // A la hora justa, o después, ya se puede intentar.
        assert_eq!(
            sin.disponibilidad(en(60)),
            Disponibilidad::Libre { recupera_cupo: true }
        );
        assert_eq!(
            sin.disponibilidad(en(61)),
            Disponibilidad::Libre { recupera_cupo: true }
        );
        // Sin hora conocida, se intenta.
        let sin_hora = Conexion::cargar(datos(EstadoConexion::SinCupo)).unwrap();
        assert_eq!(
            sin_hora.disponibilidad(AHORA),
            Disponibilidad::Libre { recupera_cupo: true }
        );
    }

    #[test]
    fn quedar_sin_cupo_guarda_la_hora_y_recuperar_la_borra() {
        let mut c = Conexion::cargar(datos(EstadoConexion::Activa)).unwrap();
        c.quedar_sin_cupo(en(30)).unwrap();
        assert_eq!(
            (c.estado(), c.cupo_vuelve_en()),
            (EstadoConexion::SinCupo, Some(en(30)))
        );
        c.recuperar_cupo().unwrap();
        assert_eq!((c.estado(), c.cupo_vuelve_en()), (EstadoConexion::Activa, None));
    }

    #[test]
    fn vencer_borra_la_hora_y_una_vencida_no_vuelve_sola() {
        let mut c = Conexion::cargar(datos(EstadoConexion::SinCupo)).unwrap();
        c.vencer().unwrap();
        assert_eq!((c.estado(), c.cupo_vuelve_en()), (EstadoConexion::Vencida, None));
        // Camino que falla: una vencida no pasa a sin cupo, ni a activa por recuperar cupo.
        assert!(matches!(
            c.quedar_sin_cupo(en(5)),
            Err(ErrorConexion::Transicion { .. })
        ));
        assert!(matches!(
            c.recuperar_cupo(),
            Err(ErrorConexion::Transicion { .. })
        ));
        assert_eq!(c.estado(), EstadoConexion::Vencida);
    }

    #[test]
    fn una_revocada_o_por_vincular_no_cambia_de_estado() {
        for e in [EstadoConexion::Revocada, EstadoConexion::PorVincular] {
            let mut c = Conexion::cargar(datos(e)).unwrap();
            assert!(c.vencer().is_err());
            assert!(c.quedar_sin_cupo(en(1)).is_err());
            assert!(c.recuperar_cupo().is_err());
            assert_eq!(c.estado(), e);
        }
    }
}
