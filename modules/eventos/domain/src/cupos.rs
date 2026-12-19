//! Los cupos libres de una fecha: lo que el frontend calcula en `cuposLibres` (`pagos/reglas.ts`). Cada inscripción ocupa
//! uno más uno por acompañante, las canceladas no ocupan y una oferta vigente de la lista de espera queda reservada. Es
//! aritmética comprobada: un desborde es un error, no un número raro. Usa [`crate::Inscripcion`] y [`crate::EsperaDeCupo`].

use crate::{error::ErrorEventos, espera::EsperaDeCupo, inscripcion::Inscripcion};
use time::OffsetDateTime;

/// Los cupos de una fecha: un número desde 0, o sin límite (`NULL` en la base).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cupos(Option<u32>);

impl Cupos {
    /// Sin límite: nunca se llena y no hay lista de espera.
    pub const ILIMITADOS: Self = Self(None);

    /// Un límite de 0 o más; uno negativo no se construye.
    pub fn limitados(cuantos: i32) -> Result<Self, ErrorEventos> {
        u32::try_from(cuantos)
            .map(|n| Self(Some(n)))
            .map_err(|_| ErrorEventos::dato("cupos", "no puede ser negativo"))
    }

    /// Lee la columna `cupos integer?`: vacío es sin límite.
    pub fn desde_base(valor: Option<i32>) -> Result<Self, ErrorEventos> {
        valor.map_or(Ok(Self::ILIMITADOS), Self::limitados)
    }

    /// El límite, o `None` si no tiene (para guardarlo).
    pub const fn valor(self) -> Option<u32> {
        self.0
    }
}

/// Cupos libres = cupos − Σ(1 + acompañantes) de las no canceladas − ofertas vigentes en `ahora`. `None` si no hay límite;
/// nunca es negativo. Un desborde de la suma es [`ErrorEventos::Desborde`]. Suma lo que ocupa cada inscripción y cuenta las
/// ofertas vigentes; el resto lo resuelve [`cupos_libres_de_cifras`]. La lista de espera que recibe ya excluye a quienes
/// cumplieron su oferta al inscribirse en esa fecha, incluso si después cancelaron (#71).
pub fn cupos_libres(
    cupos: Cupos,
    inscripciones: &[Inscripcion],
    espera: &[EsperaDeCupo],
    ahora: OffsetDateTime,
) -> Result<Option<u32>, ErrorEventos> {
    let de_inscritos = inscripciones
        .iter()
        .try_fold(0u32, |suma, i| suma.checked_add(i.ocupa()))
        .ok_or(ErrorEventos::Desborde)?;
    let ofertas = espera.iter().filter(|e| e.tiene_oferta_vigente(ahora)).count();
    let ofertas = u32::try_from(ofertas).map_err(|_| ErrorEventos::Desborde)?;
    cupos_libres_de_cifras(cupos, de_inscritos, ofertas)
}

/// Lo mismo con las cifras ya contadas: `ocupados` (personas de las inscripciones no canceladas) y `ofertas_vigentes`. Es la que
/// usa el adaptador de PostgreSQL, que suma las personas con `SUM` en la base. Sin límite devuelve `None`.
pub fn cupos_libres_de_cifras(
    cupos: Cupos,
    ocupados: u32,
    ofertas_vigentes: u32,
) -> Result<Option<u32>, ErrorEventos> {
    let Some(total) = cupos.0 else { return Ok(None) };
    let ocupados = ocupados
        .checked_add(ofertas_vigentes)
        .ok_or(ErrorEventos::Desborde)?;
    Ok(Some(total.saturating_sub(ocupados)))
}

/// ¿Alcanzan los cupos libres para esta cantidad de personas? Sin límite (`None`) siempre.
pub fn alcanza_para(libres: Option<u32>, personas: u32) -> bool {
    libres.is_none_or(|l| l >= personas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;
    use crate::{Acompanantes, CodigoEntrada, NuevaInscripcion};
    use kernel::ContactoId;
    use uuid::Uuid;

    fn inscrita(acompanantes: i16) -> Inscripcion {
        Inscripcion::registrar(NuevaInscripcion {
            codigo: CodigoEntrada::leer("TAL-0001").unwrap(),
            acompanantes: Acompanantes::nuevo(acompanantes).unwrap(),
            limite_pago: None,
            gratuita: false,
            ahora: lima(2026, 11, 20, 9, 0),
        })
    }

    fn en_espera(n: u128, desde_hora: u8) -> EsperaDeCupo {
        EsperaDeCupo::nueva(
            ContactoId::desde(Uuid::from_u128(n)),
            lima(2026, 11, 22, desde_hora, 0),
        )
    }

    #[test]
    fn cada_inscripcion_ocupa_uno_mas_sus_acompanantes() {
        // Aceptación: 020-E3
        // Frontend: «2 inscripciones + 1 acompañante llenan 3 cupos» y «con 1 inscripción quedan 2».
        let ahora = lima(2026, 11, 23, 9, 0);
        let c = Cupos::limitados(3).unwrap();
        assert_eq!(
            cupos_libres(c, &[inscrita(0), inscrita(1)], &[], ahora),
            Ok(Some(0))
        );
        assert_eq!(cupos_libres(c, &[inscrita(0)], &[], ahora), Ok(Some(2)));
        assert_eq!(cupos_libres(c, &[], &[], ahora), Ok(Some(3)));
    }

    #[test]
    fn una_oferta_vigente_queda_reservada() {
        // Aceptación: 020-E3
        // Frontend: «el cupo ofrecido queda reservado» (cupos 4, 3 ocupados y 1 oferta → 0).
        let ahora = lima(2026, 11, 23, 9, 0);
        let mut ofrecida = en_espera(1, 10);
        ofrecida.ofrecer(ahora).unwrap();
        let sin_oferta = en_espera(2, 11);
        let c = Cupos::limitados(4).unwrap();
        let llenos = [inscrita(0), inscrita(1)];
        assert_eq!(
            cupos_libres(c, &llenos, &[ofrecida.clone(), sin_oferta], ahora),
            Ok(Some(0))
        );
        // Vencida (12 h después) deja de reservar el cupo.
        let despues = lima(2026, 11, 23, 21, 0);
        assert_eq!(cupos_libres(c, &llenos, &[ofrecida], despues), Ok(Some(1)));
    }

    #[test]
    fn las_canceladas_no_ocupan_cupo() {
        // Aceptación: 020-E3
        let mut cancelada = inscrita(2);
        cancelada.confirmar().unwrap();
        cancelada.cancelar().unwrap();
        let c = Cupos::limitados(5).unwrap();
        assert_eq!(
            cupos_libres(c, &[cancelada, inscrita(0)], &[], lima(2026, 11, 23, 9, 0)),
            Ok(Some(4))
        );
    }

    #[test]
    fn sin_cupos_definidos_no_hay_limite() {
        // Aceptación: 020-E3
        let muchas: Vec<_> = (0..50).map(|_| inscrita(3)).collect();
        assert_eq!(
            cupos_libres(Cupos::ILIMITADOS, &muchas, &[], lima(2026, 11, 23, 9, 0)),
            Ok(None)
        );
        assert_eq!(Cupos::desde_base(None), Ok(Cupos::ILIMITADOS));
        assert_eq!(Cupos::desde_base(Some(7)).unwrap().valor(), Some(7));
        assert!(alcanza_para(None, u32::MAX));
    }

    #[test]
    fn los_cupos_libres_nunca_son_negativos() {
        // Aceptación: 020-E3
        let c = Cupos::limitados(1).unwrap();
        assert_eq!(
            cupos_libres(c, &[inscrita(0), inscrita(4)], &[], lima(2026, 11, 23, 9, 0)),
            Ok(Some(0))
        );
        assert_eq!(
            cupos_libres(Cupos::limitados(0).unwrap(), &[], &[], lima(2026, 11, 23, 9, 0)),
            Ok(Some(0))
        );
    }

    #[test]
    fn unos_cupos_negativos_no_se_construyen() {
        // Aceptación: 020-E3
        assert!(Cupos::limitados(-1).is_err());
        assert!(Cupos::desde_base(Some(i32::MIN)).is_err());
    }

    #[test]
    fn una_cuenta_que_se_desborda_es_un_error() {
        // Aceptación: 020-E3
        // 140 000 inscripciones de 32 768 personas suman más que u32::MAX.
        let grandes: Vec<_> = (0..140_000).map(|_| inscrita(i16::MAX)).collect();
        let c = Cupos::limitados(i32::MAX).unwrap();
        assert_eq!(
            cupos_libres(c, &grandes, &[], lima(2026, 11, 23, 9, 0)),
            Err(ErrorEventos::Desborde)
        );
    }

    #[test]
    fn con_las_cifras_ya_contadas_da_lo_mismo() {
        // Aceptación: 020-E3
        let c = Cupos::limitados(10).unwrap();
        assert_eq!(cupos_libres_de_cifras(c, 6, 1), Ok(Some(3)));
        assert_eq!(cupos_libres_de_cifras(c, 10, 5), Ok(Some(0)), "nunca negativo");
        assert_eq!(
            cupos_libres_de_cifras(Cupos::ILIMITADOS, u32::MAX, u32::MAX),
            Ok(None)
        );
        assert_eq!(
            cupos_libres_de_cifras(c, u32::MAX, 1),
            Err(ErrorEventos::Desborde)
        );
    }

    #[test]
    fn alcanza_para_compara_con_los_libres() {
        // Aceptación: 020-E3
        assert!(alcanza_para(Some(3), 3));
        assert!(!alcanza_para(Some(2), 3));
        assert!(!alcanza_para(Some(0), 1));
    }
}
