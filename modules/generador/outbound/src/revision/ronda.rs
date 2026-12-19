//! Una vuelta concreta del generador, desde las plantillas hasta las comprobaciones del receptor simulado.
use super::{Render, SIN_MEDIDAS, Sitio, html, registro};
use campanas_api::generacion::ParaGenerar;
use generador_application::{
    Destino, Error,
    revision::{Candidata, Fuentes, Hallazgo},
};
use generador_domain::{
    revision::{Revision, evaluar},
    validar_fuentes,
};
use serde_json::Value;
use time::OffsetDateTime;

pub(crate) struct Ensayo<'a, C> {
    pub render: &'a Render,
    pub servidor: &'a C,
    pub destino: Destino,
    pub contexto: &'a Value,
    pub medios: &'a Sitio,
}

/// Cada vista debe identificar una vez cada página. El informe usa ids del kit y evita texto del navegador.
fn controles(c: &Value, sitio: &Sitio, sondeo: &Value, r: &mut Revision) -> Result<Sitio, Error> {
    let mut capturas = Sitio::new();
    let paginas = sitio
        .keys()
        .filter(|ruta| ruta.ends_with(".html"))
        .map(|ruta| ruta.split_once('/').map_or("landing", |(p, _)| p))
        .collect::<Vec<_>>();
    for vista in sondeo["vistas"].as_array().ok_or(SIN_MEDIDAS)? {
        let ancho = vista["ancho"].as_u64().ok_or(SIN_MEDIDAS)? as u32;
        let imagen = hex::decode(vista["png_hex"].as_str().ok_or(SIN_MEDIDAS)?).map_err(|_| SIN_MEDIDAS)?;
        capturas.insert(format!("pagina-{ancho}.png"), imagen);
        let medidas = vista["medidas"].as_array().ok_or(SIN_MEDIDAS)?;
        if medidas.len() != paginas.len() {
            return Err(SIN_MEDIDAS);
        }
        for p in &paginas {
            let m = medidas.iter().find(|m| m["pagina"] == *p).ok_or(SIN_MEDIDAS)?;
            let medida = serde_json::from_value(m.clone()).map_err(|_| SIN_MEDIDAS)?;
            evaluar(r, &medida, ancho, c);
        }
    }
    Ok(capturas)
}

impl<C: ParaGenerar> Ensayo<'_, C> {
    /// La revisión del navegador usa exactamente los mismos bytes que se entregan si termina bien.
    pub async fn medir(&self, fuentes: Fuentes) -> Result<Candidata, Error> {
        validar_fuentes(&fuentes)?;
        let c = self.contexto.clone();
        let (mut sitio, mut revision, fuentes) = tokio::task::spawn_blocking(move || {
            let sitio = crate::kit::renderizar(&c, &fuentes)
                .map_err(|_| Error::Dato("diseno", "La propuesta no respeta el kit."))?;
            let mut revision = Revision::default();
            html::revisar(&c, &sitio, &mut revision);
            if let Some(m) = revision.bloqueo() {
                return Err(Error::Dato("revision", m));
            }
            Ok((sitio, revision, fuentes))
        })
        .await
        .map_err(|_| SIN_MEDIDAS)??;
        sitio.extend(self.medios.clone());
        let ahora = crate::hora(OffsetDateTime::now_utc())?;
        let casos = registro::casos(self.contexto, self.destino, self.servidor, &ahora).await?;
        let base = self.contexto["base"].as_str().ok_or(SIN_MEDIDAS)?;
        let sondeo = self.render.sondear(base, &sitio, &casos, &ahora).await?;
        let capturas = controles(self.contexto, &sitio, &sondeo, &mut revision)?;
        registro::comprobar(
            &mut revision,
            self.contexto,
            &sondeo["casos"],
            self.destino,
            self.servidor,
        )
        .await?;
        if let Some(m) = revision.bloqueo() {
            return Err(Error::Dato("revision", m));
        }
        let ronda = sondeo["ronda"].as_str().ok_or(SIN_MEDIDAS)?.to_owned();
        let ficha = sondeo["vistas"]
            .as_array()
            .and_then(|v| v.iter().find(|p| p["ancho"] == 1440))
            .ok_or(SIN_MEDIDAS)?["ficha"]
            .clone();
        Ok(Candidata {
            sitio,
            fuentes,
            controles: revision,
            capturas,
            ronda,
            ficha,
        })
    }
}

/// Juez de ensayo sin proveedor real. Se apoya en ambos PNG validados y las medidas de la misma ronda.
pub(super) fn juez(c: &Candidata) -> Option<Vec<Hallazgo>> {
    for ancho in [390, 1440] {
        c.capturas.get(&format!("pagina-{ancho}.png"))?;
    }
    Some(
        c.controles
            .0
            .iter()
            .filter(|m| !m.ok && !m.bloquea)
            .filter(|m| {
                matches!(
                    m.id,
                    "fotos_recortadas"
                        | "imagenes_repetidas"
                        | "contraste"
                        | "texto_cortado"
                        | "casillas"
                        | "escritorio_scroll"
                )
            })
            .take(12)
            .filter_map(|m| {
                let (pagina, vista) = m.pagina.split_once('@')?;
                let (lugar, arreglo) = match m.id {
                    "fotos_recortadas" => ("Foto", "Revisa la proporción y el recorte."),
                    "imagenes_repetidas" => ("Galería", "Elimina la repetición de la fotografía."),
                    "contraste" => ("Texto y fondo", "Aumenta el contraste del acento."),
                    "texto_cortado" => ("Texto", "Ajusta el tamaño de letra y el alto del bloque."),
                    "casillas" => ("Formulario", "Alinea la casilla con la primera línea del texto."),
                    _ => ("Página", "Revisa el ancho de los elementos que sobresalen."),
                };
                Some(Hallazgo {
                    lugar,
                    arreglo,
                    pagina: pagina.into(),
                    vista: vista.into(),
                    gravedad: match m.id {
                        "imagenes_repetidas" | "contraste" => "media",
                        _ => "baja",
                    },
                    tipo: m.id,
                    detalle: m.detalle,
                })
            })
            .collect(),
    )
}
