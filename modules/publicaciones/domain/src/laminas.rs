//! Láminas de una publicación: orden 1..N sin huecos ni repetidos y cantidad según la regla del formato.
//! La cantidad permitida (mínimo-máximo) llega como [`ReglaLaminas`]; n8n la tenía fija en 3-10 en el parseo de
//! WF-07C (`build_workflows.py:2384`, `:2491`) y la tomaba de la config de la cuenta (`carousel_slides_<marca>`).

use crate::aviso::Aviso;
use crate::error::ErrorPublicacion;

/// Una lámina (imagen o video) con su orden. El id del archivo lo guarda el adaptador de salida; el dominio solo
/// necesita saber si la imagen ya existe (`publicacion_laminas.archivo_id` vacío mientras la IA la genera).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lamina {
    orden: u16,
    titulo: Option<String>,
    archivo_listo: bool,
}

impl Lamina {
    /// Crea una lámina sin imagen todavía. El orden empieza en 1; un título en blanco cuenta como sin título.
    pub fn nueva(orden: u16, titulo: Option<&str>) -> Result<Self, ErrorPublicacion> {
        if orden == 0 {
            return Err(ErrorPublicacion::dato("orden", "empieza en 1"));
        }
        let titulo = titulo.map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
        Ok(Self {
            orden,
            titulo,
            archivo_listo: false,
        })
    }

    /// Marca que la imagen de esta lámina ya se generó y se guardó. Cambia de estado por intención, sin setters.
    pub fn con_archivo(mut self) -> Self {
        self.archivo_listo = true;
        self
    }

    pub fn orden(&self) -> u16 {
        self.orden
    }
    pub fn titulo(&self) -> Option<&str> {
        self.titulo.as_deref()
    }
    pub fn tiene_archivo(&self) -> bool {
        self.archivo_listo
    }
}

/// Las láminas de una publicación, ya ordenadas y numeradas 1..N. Si existe, la numeración es correcta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laminas(Vec<Lamina>);

impl Laminas {
    /// Ordena por `orden` y comprueba que sean exactamente 1..N: sin huecos ni repetidos. Sin láminas, falla.
    pub fn nuevas(mut laminas: Vec<Lamina>) -> Result<Self, ErrorPublicacion> {
        if laminas.is_empty() {
            return Err(ErrorPublicacion::dato("laminas", "necesita al menos una lámina"));
        }
        laminas.sort_by_key(Lamina::orden);
        let total = laminas.len();
        let sin_huecos = laminas
            .iter()
            .zip(1u32..)
            .all(|(l, esperado)| u32::from(l.orden) == esperado);
        if !sin_huecos {
            return Err(ErrorPublicacion::OrdenDeLaminas { total });
        }
        Ok(Self(laminas))
    }

    /// Comprueba que la cantidad entre en la regla del formato. La usa [`crate::Publicacion::nueva_borrador`].
    pub fn cumple(&self, regla: &ReglaLaminas) -> Result<(), ErrorPublicacion> {
        regla.comprobar(self.0.len())
    }

    /// El orden de la primera lámina que aún no tiene imagen, si hay alguna.
    pub fn primera_sin_archivo(&self) -> Option<u16> {
        self.0.iter().find(|l| !l.archivo_listo).map(Lamina::orden)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Lamina> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Rango de láminas que admite un formato, de `minimo` a `maximo` (ambos incluidos). Lo da la configuración de la
/// marca; el dominio no fija números.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReglaLaminas {
    minimo: usize,
    maximo: usize,
}

/// Cómo se pidió la cantidad de láminas, como en el parseo del carrusel (`:2383`, `:2491`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoCantidad {
    /// Una sola lámina (imagen individual).
    Individual,
    /// El modelo decide: 1 lámina (frase individual) o un carrusel dentro del rango.
    Automatico,
    /// Un carrusel dentro del rango.
    Carrusel,
}

impl ReglaLaminas {
    /// Valida el rango: mínimo desde 1 y máximo no menor que el mínimo.
    pub fn nueva(minimo: usize, maximo: usize) -> Result<Self, ErrorPublicacion> {
        if minimo == 0 || maximo < minimo {
            return Err(ErrorPublicacion::dato(
                "rango_laminas",
                "el mínimo empieza en 1 y el máximo no puede ser menor",
            ));
        }
        Ok(Self { minimo, maximo })
    }

    pub fn minimo(&self) -> usize {
        self.minimo
    }
    pub fn maximo(&self) -> usize {
        self.maximo
    }

    /// Falla con [`ErrorPublicacion::CantidadDeLaminas`] si `cantidad` queda fuera del rango.
    pub fn comprobar(&self, cantidad: usize) -> Result<(), ErrorPublicacion> {
        if (self.minimo..=self.maximo).contains(&cantidad) {
            Ok(())
        } else {
            Err(ErrorPublicacion::CantidadDeLaminas {
                minimo: self.minimo,
                maximo: self.maximo,
                llegaron: cantidad,
            })
        }
    }

    /// Cuántas láminas se conservan de las que dio el modelo (`:2491`: `total === 1 || (auto && got === 1) ? 1 :
    /// min(10, max(3, got))`, con el rango recibido en lugar de 3 y 10).
    pub fn cantidad_objetivo(&self, modo: ModoCantidad, llegaron: usize) -> usize {
        match modo {
            ModoCantidad::Individual => 1,
            ModoCantidad::Automatico if llegaron == 1 => 1,
            _ => llegaron.clamp(self.minimo, self.maximo),
        }
    }

    /// Aviso si llegaron menos láminas que las esperadas (`:2495-2497`). Si llegan de más, n8n las recorta sin avisar.
    pub fn aviso_de_cantidad(&self, modo: ModoCantidad, llegaron: usize) -> Option<Aviso> {
        let objetivo = self.cantidad_objetivo(modo, llegaron);
        if llegaron >= objetivo {
            None
        } else if objetivo == 1 {
            Some(Aviso::LaminaUnicaEsperada { llegaron })
        } else {
            Some(Aviso::CarruselCorto {
                minimo: objetivo,
                llegaron,
            })
        }
    }

    /// Aviso del modo plantillas (`:2449-2450`): una lámina individual debe ser exactamente 1; si no, la cantidad
    /// debe estar dentro del rango.
    pub fn aviso_rango_plantillas(&self, individual: bool, llegaron: usize) -> Option<Aviso> {
        let fuera = if individual {
            llegaron != 1
        } else {
            llegaron < self.minimo || llegaron > self.maximo
        };
        fuera.then_some(Aviso::LaminasFueraDeRango { llegaron })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn lam(orden: u16) -> Lamina {
        Lamina::nueva(orden, Some("Cómo bajar tus costos")).unwrap()
    }

    #[test]
    fn laminas_en_desorden_se_ordenan_de_1_a_n() {
        let l = Laminas::nuevas(vec![lam(3), lam(1), lam(2)]).unwrap();
        let ordenes: Vec<u16> = l.iter().map(Lamina::orden).collect();
        assert_eq!(ordenes, vec![1, 2, 3]);
    }

    #[test]
    fn un_hueco_en_el_orden_se_rechaza() {
        assert_eq!(
            Laminas::nuevas(vec![lam(1), lam(3)]).unwrap_err(),
            ErrorPublicacion::OrdenDeLaminas { total: 2 }
        );
    }

    #[test]
    fn un_orden_repetido_se_rechaza() {
        assert!(Laminas::nuevas(vec![lam(1), lam(2), lam(2)]).is_err());
    }

    #[test]
    fn debe_empezar_en_1_y_no_se_admite_el_cero() {
        assert!(Laminas::nuevas(vec![lam(2), lam(3)]).is_err());
        assert!(Lamina::nueva(0, None).is_err());
    }

    #[test]
    fn sin_laminas_no_hay_publicacion() {
        assert!(Laminas::nuevas(vec![]).is_err());
    }

    #[test]
    fn titulo_en_blanco_cuenta_como_sin_titulo() {
        assert_eq!(Lamina::nueva(1, Some("   ")).unwrap().titulo(), None);
        assert_eq!(
            Lamina::nueva(1, Some(" Portada ")).unwrap().titulo(),
            Some("Portada")
        );
    }

    #[test]
    fn la_primera_sin_archivo_se_detecta_hasta_que_todas_lo_tienen() {
        let l = Laminas::nuevas(vec![lam(1).con_archivo(), lam(2)]).unwrap();
        assert_eq!(l.primera_sin_archivo(), Some(2));
        let l = Laminas::nuevas(vec![lam(1).con_archivo(), lam(2).con_archivo()]).unwrap();
        assert_eq!(l.primera_sin_archivo(), None);
    }

    #[test]
    fn la_regla_se_recibe_y_no_es_fija() {
        assert!(ReglaLaminas::nueva(0, 5).is_err());
        assert!(ReglaLaminas::nueva(6, 4).is_err());
        let carrusel_escuela = ReglaLaminas::nueva(6, 8).unwrap();
        assert!(carrusel_escuela.comprobar(7).is_ok());
        assert_eq!(
            carrusel_escuela.comprobar(9).unwrap_err(),
            ErrorPublicacion::CantidadDeLaminas {
                minimo: 6,
                maximo: 8,
                llegaron: 9
            }
        );
        assert!(carrusel_escuela.comprobar(5).is_err());
    }

    #[test]
    fn las_laminas_cumplen_o_no_la_regla_del_formato() {
        let tres = Laminas::nuevas(vec![lam(1), lam(2), lam(3)]).unwrap();
        assert!(tres.cumple(&ReglaLaminas::nueva(3, 10).unwrap()).is_ok());
        assert!(tres.cumple(&ReglaLaminas::nueva(4, 10).unwrap()).is_err());
    }

    #[test]
    fn cantidad_objetivo_como_n8n_con_rango_3_a_10() {
        let r = ReglaLaminas::nueva(3, 10).unwrap();
        assert_eq!(r.cantidad_objetivo(ModoCantidad::Individual, 5), 1);
        assert_eq!(r.cantidad_objetivo(ModoCantidad::Automatico, 1), 1);
        assert_eq!(r.cantidad_objetivo(ModoCantidad::Automatico, 6), 6);
        assert_eq!(r.cantidad_objetivo(ModoCantidad::Carrusel, 1), 3);
        assert_eq!(r.cantidad_objetivo(ModoCantidad::Carrusel, 14), 10);
    }

    #[test]
    fn avisa_cuando_llegan_menos_laminas_que_las_esperadas() {
        let r = ReglaLaminas::nueva(3, 10).unwrap();
        assert_eq!(
            r.aviso_de_cantidad(ModoCantidad::Carrusel, 2),
            Some(Aviso::CarruselCorto {
                minimo: 3,
                llegaron: 2
            })
        );
        assert_eq!(
            r.aviso_de_cantidad(ModoCantidad::Individual, 0),
            Some(Aviso::LaminaUnicaEsperada { llegaron: 0 })
        );
        assert_eq!(
            r.aviso_de_cantidad(ModoCantidad::Automatico, 0),
            Some(Aviso::CarruselCorto {
                minimo: 3,
                llegaron: 0
            })
        );
    }

    #[test]
    fn no_avisa_si_llegan_las_esperadas_o_de_mas() {
        let r = ReglaLaminas::nueva(3, 10).unwrap();
        assert_eq!(r.aviso_de_cantidad(ModoCantidad::Carrusel, 3), None);
        assert_eq!(r.aviso_de_cantidad(ModoCantidad::Carrusel, 12), None);
        assert_eq!(r.aviso_de_cantidad(ModoCantidad::Individual, 3), None);
        assert_eq!(r.aviso_de_cantidad(ModoCantidad::Automatico, 1), None);
    }

    #[test]
    fn modo_plantillas_individual_exige_exactamente_una() {
        let r = ReglaLaminas::nueva(3, 10).unwrap();
        assert_eq!(r.aviso_rango_plantillas(true, 1), None);
        assert_eq!(
            r.aviso_rango_plantillas(true, 2),
            Some(Aviso::LaminasFueraDeRango { llegaron: 2 })
        );
    }

    #[test]
    fn modo_plantillas_carrusel_exige_el_rango() {
        let r = ReglaLaminas::nueva(3, 10).unwrap();
        assert_eq!(r.aviso_rango_plantillas(false, 6), None);
        assert!(r.aviso_rango_plantillas(false, 2).is_some());
        assert!(r.aviso_rango_plantillas(false, 11).is_some());
    }
}
