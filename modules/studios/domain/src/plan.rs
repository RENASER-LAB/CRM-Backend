//! El plan de edición: qué cortes van, en qué orden y con qué subtítulos. Lo propone un agente y lo comprueba
//! [`PlanEdicion::comprobar`]; nada se monta sin pasar por ahí (041-R7). Los tiempos van en milisegundos enteros.

use uuid::Uuid;

/// Cuánto puede alejarse la duración del plan de la pedida, en porcentaje.
pub const TOLERANCIA_DURACION: u32 = 15;

/// Para qué es el video; elige el agente y su skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modo {
    Automatico,
    Reels,
    MetaAds,
    Tiktok,
    Trailer,
    Testimonio,
}

impl Modo {
    /// Todos los modos, para validar y documentar.
    pub const TODOS: [Self; 6] = [
        Self::Automatico,
        Self::Reels,
        Self::MetaAds,
        Self::Tiktok,
        Self::Trailer,
        Self::Testimonio,
    ];

    /// El nombre que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Automatico => "automatico",
            Self::Reels => "reels",
            Self::MetaAds => "meta_ads",
            Self::Tiktok => "tiktok",
            Self::Trailer => "trailer",
            Self::Testimonio => "testimonio",
        }
    }

    /// La inversa de [`Modo::como_texto`]; `None` si no existe.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|m| m.como_texto() == texto)
    }
}

/// La forma del video final.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Formato {
    Vertical,
    Retrato,
    Cuadrado,
    Horizontal,
}

impl Formato {
    /// Todos los formatos, para validar y documentar.
    pub const TODOS: [Self; 4] = [Self::Vertical, Self::Retrato, Self::Cuadrado, Self::Horizontal];

    /// El nombre que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Retrato => "retrato",
            Self::Cuadrado => "cuadrado",
            Self::Horizontal => "horizontal",
        }
    }

    /// La inversa de [`Formato::como_texto`]; `None` si no existe.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|f| f.como_texto() == texto)
    }

    /// Ancho y alto en píxeles: 9:16, 4:5, 1:1 y 16:9.
    pub const fn medidas(self) -> (u32, u32) {
        match self {
            Self::Vertical => (1080, 1920),
            Self::Retrato => (1080, 1350),
            Self::Cuadrado => (1080, 1080),
            Self::Horizontal => (1920, 1080),
        }
    }
}

/// Una palabra dicha en un material, con su inicio y su fin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palabra {
    pub texto: String,
    pub inicio_ms: u32,
    pub fin_ms: u32,
}

/// Un tramo de un material que entra en el video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Corte {
    pub material: Uuid,
    pub inicio_ms: u32,
    pub fin_ms: u32,
    /// Si es el gancho: el que abre el video.
    pub es_gancho: bool,
}

/// Lo que el plan necesita saber de un material del pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaterialDelPlan {
    pub id: Uuid,
    pub duracion_ms: u32,
}

/// Lo pedido, contra lo que se comprueba el plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitesPlan<'a> {
    pub duracion_ms: u32,
    pub materiales: &'a [MaterialDelPlan],
}

/// El plan de edición ya comprobado: los campos son privados para que no exista uno inválido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEdicion {
    titulo: String,
    cortes: Vec<Corte>,
    con_subtitulos: bool,
}

/// Por qué un plan no sirve. El texto se le devuelve al agente para que lo corrija.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorPlan {
    #[error("el título debe tener entre 1 y 120 caracteres")]
    Titulo,
    #[error("el plan debe tener entre 1 y 60 cortes")]
    CantidadDeCortes,
    #[error("el corte {0} usa un material que no está en el pedido")]
    MaterialAjeno(usize),
    #[error("el corte {0} dura menos de 300 ms o sale del material")]
    Tiempos(usize),
    #[error("el primer corte, y solo ese, debe ser el gancho")]
    Gancho,
    #[error("el plan dura {real} ms y se pidieron {pedida} ms (tolerancia: 15 %)")]
    Duracion { real: u64, pedida: u32 },
}

impl PlanEdicion {
    /// Comprueba lo que propuso el agente contra lo pedido y arma el plan. Es la única forma de crearlo.
    pub fn comprobar(
        titulo: &str,
        cortes: Vec<Corte>,
        con_subtitulos: bool,
        limites: LimitesPlan<'_>,
    ) -> Result<Self, ErrorPlan> {
        let titulo = titulo.trim();
        if titulo.chars().any(char::is_control) || !(1..=120).contains(&titulo.chars().count()) {
            return Err(ErrorPlan::Titulo);
        }
        if !(1..=60).contains(&cortes.len()) {
            return Err(ErrorPlan::CantidadDeCortes);
        }
        for (i, c) in cortes.iter().enumerate() {
            let material = limites
                .materiales
                .iter()
                .find(|m| m.id == c.material)
                .ok_or(ErrorPlan::MaterialAjeno(i + 1))?;
            if c.fin_ms > material.duracion_ms || c.fin_ms.saturating_sub(c.inicio_ms) < 300 {
                return Err(ErrorPlan::Tiempos(i + 1));
            }
            if c.es_gancho != (i == 0) {
                return Err(ErrorPlan::Gancho);
            }
        }
        let real = duracion(&cortes);
        let pedida = u64::from(limites.duracion_ms);
        if real.abs_diff(pedida) * 100 > pedida * u64::from(TOLERANCIA_DURACION) {
            return Err(ErrorPlan::Duracion {
                real,
                pedida: limites.duracion_ms,
            });
        }
        Ok(Self {
            titulo: titulo.to_owned(),
            cortes,
            con_subtitulos,
        })
    }

    pub fn titulo(&self) -> &str {
        &self.titulo
    }

    /// Los cortes, en el orden del video.
    pub fn cortes(&self) -> &[Corte] {
        &self.cortes
    }

    pub const fn con_subtitulos(&self) -> bool {
        self.con_subtitulos
    }

    /// Cuánto dura el video que sale de este plan, en milisegundos.
    pub fn duracion_ms(&self) -> u64 {
        duracion(&self.cortes)
    }
}

/// Suma lo que dura cada corte. La usan [`PlanEdicion::comprobar`] y [`PlanEdicion::duracion_ms`].
fn duracion(cortes: &[Corte]) -> u64 {
    cortes
        .iter()
        .map(|c| u64::from(c.fin_ms.saturating_sub(c.inicio_ms)))
        .sum()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    const MATERIAL: Uuid = Uuid::from_u128(1);
    const PEDIDO: LimitesPlan<'static> = LimitesPlan {
        duracion_ms: 10_000,
        materiales: &[MaterialDelPlan {
            id: MATERIAL,
            duracion_ms: 60_000,
        }],
    };

    /// Un corte del material de prueba.
    fn corte(inicio_ms: u32, fin_ms: u32, es_gancho: bool) -> Corte {
        Corte {
            material: MATERIAL,
            inicio_ms,
            fin_ms,
            es_gancho,
        }
    }

    /// Comprueba esos cortes contra el pedido de prueba.
    fn plan(cortes: Vec<Corte>) -> Result<PlanEdicion, ErrorPlan> {
        PlanEdicion::comprobar("Prueba", cortes, true, PEDIDO)
    }

    // Aceptación: 041-R7
    #[test]
    fn un_plan_que_no_cumple_lo_pedido_no_se_crea() {
        assert_eq!(
            plan(vec![corte(0, 4_000, true), corte(9_000, 15_000, false)])
                .unwrap()
                .duracion_ms(),
            10_000
        );
        assert_eq!(plan(vec![]), Err(ErrorPlan::CantidadDeCortes));
        assert_eq!(
            plan(vec![corte(55_000, 65_000, true)]),
            Err(ErrorPlan::Tiempos(1))
        );
        assert_eq!(plan(vec![corte(5_000, 4_000, true)]), Err(ErrorPlan::Tiempos(1)));
        assert_eq!(plan(vec![corte(0, 10_000, false)]), Err(ErrorPlan::Gancho));
        let mut ajeno = corte(0, 10_000, true);
        ajeno.material = Uuid::from_u128(2);
        assert_eq!(plan(vec![ajeno]), Err(ErrorPlan::MaterialAjeno(1)));
    }

    #[test]
    fn la_duracion_acepta_justo_el_quince_por_ciento() {
        assert!(plan(vec![corte(0, 11_500, true)]).is_ok());
        assert!(plan(vec![corte(0, 8_500, true)]).is_ok());
        assert!(matches!(
            plan(vec![corte(0, 11_501, true)]),
            Err(ErrorPlan::Duracion { real: 11_501, .. })
        ));
    }

    #[test]
    fn los_modos_y_formatos_vuelven_de_su_texto() {
        assert!(
            Modo::TODOS
                .iter()
                .all(|m| Modo::desde_texto(m.como_texto()) == Some(*m))
        );
        assert!(
            Formato::TODOS
                .iter()
                .all(|f| Formato::desde_texto(f.como_texto()) == Some(*f))
        );
        assert_eq!(Modo::desde_texto("otro"), None);
    }
}
