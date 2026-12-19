use super::Revision;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Deserialize)]
pub struct Visuales {
    imagenes: Vec<Imagen>,
    casillas: Vec<Casilla>,
    texto_cortado: Vec<String>,
    secciones_vacias: Option<Vec<String>>,
    superposiciones: Option<Vec<String>>,
    animaciones_rotas: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Imagen {
    clave: String,
    fondo: bool,
    copia: bool,
    w: f64,
    h: f64,
    nw: f64,
    nh: f64,
    ajuste: String,
    pos_y: Posicion,
    corte_px: f64,
}
#[derive(Deserialize)]
struct Posicion {
    valor: f64,
    px: bool,
}
#[derive(Deserialize)]
struct Casilla {
    dy: f64,
    alto: f64,
}

impl Imagen {
    /// Reproduce los límites visuales de la 024 para el recorte, la proporción y el contenedor.
    fn pierde_contenido(&self) -> bool {
        if self.fondo || self.copia || self.h < 120. || self.w <= 0. || self.nw <= 0. || self.nh <= 0. {
            return false;
        }
        if self.corte_px / self.h > 0.06 {
            return true;
        }
        let alto = match self.ajuste.as_str() {
            "fill" => return ((self.w / self.h) / (self.nw / self.nh) - 1.).abs() > 0.08,
            "cover" => self.nh * (self.w / self.nw).max(self.h / self.nh),
            "none" => self.nh,
            _ => return false,
        };
        let y = if self.pos_y.px {
            self.pos_y.valor
        } else {
            (self.h - alto) * self.pos_y.valor
        };
        alto > self.h && -y / alto > 0.06
    }
}

impl Visuales {
    /// Las copias de un carrusel animado no cuentan como repeticiones de su imagen original.
    pub(super) fn revisar(&self, r: &mut Revision, pagina: &str) {
        for (id, lista, aviso) in [
            (
                "secciones_vacias",
                &self.secciones_vacias,
                "Una sección visible no tiene contenido.",
            ),
            (
                "superposiciones",
                &self.superposiciones,
                "Un bloque oculta a otro.",
            ),
            (
                "animaciones_rotas",
                &self.animaciones_rotas,
                "Una animación no se pudo reproducir.",
            ),
        ] {
            match lista {
                Some(elementos) => r.observar(id, pagina, elementos.is_empty(), aviso),
                None => r.observar("medicion", pagina, false, "Falta una medición visual."),
            }
        }
        let mut vistas = HashSet::new();
        let unicas = self
            .imagenes
            .iter()
            .filter(|i| !i.copia && !i.clave.is_empty())
            .all(|i| vistas.insert(&i.clave));
        r.observar(
            "imagenes_repetidas",
            pagina,
            unicas,
            "Una imagen aparece más de una vez.",
        );
        r.observar(
            "fotos_recortadas",
            pagina,
            !self.imagenes.iter().any(Imagen::pierde_contenido),
            "Una foto está cortada o deformada.",
        );
        r.observar(
            "casillas",
            pagina,
            self.casillas
                .iter()
                .all(|c| c.dy.abs() <= 4_f64.max(c.alto * 0.25)),
            "Una casilla está desalineada.",
        );
        r.observar(
            "texto_cortado",
            pagina,
            self.texto_cortado.is_empty(),
            "Hay texto cortado.",
        );
    }
}

/// Compara el estilo, sin descargar el texto ni los recursos de terceros.
pub fn comparar_molde(molde: &Value, propia: &Value) -> bool {
    let fuente = |f: &Value| {
        f["familias"][0]
            .as_str()
            .map(|s| s.trim_matches([' ', '"', '\'']).to_lowercase())
    };
    let colores = |f: &Value| serde_json::from_value::<Vec<[u8; 3]>>(f["colores_fondo"].clone()).ok();
    let (Some(a), Some(b), Some(sa), Some(sb)) = (
        colores(molde),
        colores(propia),
        molde["secciones"].as_array(),
        propia["secciones"].as_array(),
    ) else {
        return false;
    };
    let comunes = a
        .iter()
        .take(3)
        .filter(|color| {
            b.iter().take(6).any(|otro| {
                color
                    .iter()
                    .zip(otro)
                    .map(|(x, y)| (i32::from(*x) - i32::from(*y)).pow(2))
                    .sum::<i32>()
                    < 3600
            })
        })
        .count();
    fuente(molde).is_some_and(|f| !f.is_empty() && Some(f) == fuente(propia))
        && !a.is_empty()
        && comunes >= a.len().min(2)
        && sa.len().abs_diff(sb.len()) <= 2
}

/// Solo hay repetición si coinciden el color de acento y la familia de títulos del evento anterior.
pub fn parecido(anterior: &str, actual: &str) -> bool {
    ["--rn-acento", "--rn-fuente-titulos"].iter().all(|nombre| {
        let valor = |css: &str| {
            css.split_once(nombre)
                .and_then(|(_, t)| t.trim_start().strip_prefix(':'))
                .and_then(|v| v.split_once(';'))
                .map(|(v, _)| v.trim().to_lowercase())
        };
        valor(anterior).is_some_and(|v| !v.is_empty() && Some(v) == valor(actual))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    /// Dos secciones de diferencia se admiten. Un fondo a distancia 60 deja de coincidir.
    #[test]
    fn distingue_el_molde_del_ultimo_evento() {
        // Aceptación: 033-R7
        let m = json!({"familias":["Unbounded"],"colores_fondo":[[0,0,0]],"secciones":[{},{}]});
        let mut p = m.clone();
        p["colores_fondo"][0][0] = 59.into();
        assert!(comparar_molde(&m, &p));
        p["colores_fondo"][0][0] = 60.into();
        assert!(!comparar_molde(&m, &p));
        let css = "--rn-acento: blue; --rn-fuente-titulos: Unbounded;";
        assert!(parecido(css, css));
        assert!(!parecido(css, &css.replace("blue", "red")));
        assert!(!parecido("", css));
    }
}
