//! Los topes de un trabajo de IA: cuántos pasos, cuánto tiempo y cuántas imágenes puede gastar antes de detenerse y
//! quedar en error con su motivo (spec 012, requisito 6). El arnés del agente (`publicaciones-application`) los cumple y
//! `ConfigCola` de `ia-application` los usa para que el arriendo de la cola cubra el tiempo total.

use std::num::NonZeroU16;
use std::time::Duration;

/// Por qué unos topes no sirven.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorTopes {
    /// El tiempo total no puede ser cero.
    #[error("el tiempo máximo de un trabajo no puede ser cero")]
    SinTiempo,
}

/// Cuál tope se pasó.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TopeSuperado {
    #[error("el trabajo pasó su tope de pasos")]
    Pasos,
    #[error("el trabajo pasó su tope de tiempo")]
    Tiempo,
    #[error("el trabajo pasó su tope de imágenes")]
    Imagenes,
}

/// Lo que un trabajo lleva gastado hasta ahora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Consumido {
    pub pasos: u16,
    pub imagenes: u16,
    /// Cuánto lleva corriendo, medido por quien lo ejecuta con su propio reloj (el dominio no lee la hora).
    pub transcurrido: Duration,
}

/// Máximos de un trabajo: pasos, tiempo y imágenes. Los pasos y el tiempo no pueden ser cero; las imágenes sí (un post
/// de solo texto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topes {
    pasos: NonZeroU16,
    tiempo: Duration,
    imagenes: u16,
}

impl Topes {
    /// Valida y arma los topes. Los pasos ya son distintos de cero por su tipo; el tiempo se comprueba aquí.
    pub fn nuevos(pasos: NonZeroU16, tiempo: Duration, imagenes: u16) -> Result<Self, ErrorTopes> {
        if tiempo.is_zero() {
            return Err(ErrorTopes::SinTiempo);
        }
        Ok(Self {
            pasos,
            tiempo,
            imagenes,
        })
    }

    pub const fn pasos(&self) -> u16 {
        self.pasos.get()
    }

    /// El tiempo total que puede correr un trabajo.
    pub const fn tiempo(&self) -> Duration {
        self.tiempo
    }

    pub const fn imagenes(&self) -> u16 {
        self.imagenes
    }

    /// Dice si lo gastado ya pasó algún tope. Un trabajo que **llega** al máximo todavía no lo pasó: se detiene cuando
    /// quiere dar un paso (o una imagen, o un segundo) de más. Se comprueba en el orden pasos, imágenes, tiempo.
    pub fn revisar(&self, gastado: &Consumido) -> Result<(), TopeSuperado> {
        if gastado.pasos > self.pasos.get() {
            Err(TopeSuperado::Pasos)
        } else if gastado.imagenes > self.imagenes {
            Err(TopeSuperado::Imagenes)
        } else if gastado.transcurrido > self.tiempo {
            Err(TopeSuperado::Tiempo)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn topes() -> Topes {
        Topes::nuevos(NonZeroU16::new(8).unwrap(), Duration::from_secs(600), 3).unwrap()
    }

    #[test]
    fn el_tiempo_cero_no_se_acepta() {
        assert_eq!(
            Topes::nuevos(NonZeroU16::new(1).unwrap(), Duration::ZERO, 0),
            Err(ErrorTopes::SinTiempo)
        );
    }

    #[test]
    fn llegar_al_maximo_no_lo_pasa_y_un_paso_mas_si() {
        let t = topes();
        let justo = Consumido {
            pasos: 8,
            imagenes: 3,
            transcurrido: Duration::from_secs(600),
        };
        assert_eq!(t.revisar(&justo), Ok(()));
        assert_eq!(
            t.revisar(&Consumido { pasos: 9, ..justo }),
            Err(TopeSuperado::Pasos)
        );
        assert_eq!(
            t.revisar(&Consumido { imagenes: 4, ..justo }),
            Err(TopeSuperado::Imagenes)
        );
        assert_eq!(
            t.revisar(&Consumido {
                transcurrido: Duration::from_millis(600_001),
                ..justo
            }),
            Err(TopeSuperado::Tiempo)
        );
    }

    #[test]
    fn un_trabajo_de_solo_texto_con_cero_imagenes_pasa_el_tope_al_pedir_una() {
        let t = Topes::nuevos(NonZeroU16::new(2).unwrap(), Duration::from_secs(60), 0).unwrap();
        assert_eq!(t.revisar(&Consumido::default()), Ok(()));
        assert_eq!(
            t.revisar(&Consumido {
                imagenes: 1,
                ..Consumido::default()
            }),
            Err(TopeSuperado::Imagenes)
        );
    }
}
