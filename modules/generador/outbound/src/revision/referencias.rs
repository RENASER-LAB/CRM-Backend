//! Fichas del catálogo de ensayo y comparación del tema del último evento autorizado.
use super::{Ensayo, SIN_MEDIDAS, ronda::juez};
use campanas_api::generacion::ParaGenerar;
use generador_application::{
    Error,
    diseno::{Propuesta, disenar},
    revision::{Fuentes, revisar},
};
use generador_domain::revision::{comparar_molde, parecido};
use kernel::{Actor, CampanaId};
use serde_json::{Value, json};
use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

/// El tema de la 031 permite cambiar el acento. La tipografía predeterminada está en el kit fijo.
fn tema(css: &str) -> String {
    let fuente = include_str!("../../kit/tema.css")
        .lines()
        .find(|s| s.trim_start().starts_with("--rn-fuente-titulos:"))
        .unwrap_or_default();
    format!("{css}\n{fuente}")
}

/// La comparación abre únicamente la hoja privada con límite de lectura y sin extraer archivos al disco.
fn anterior(bytes: Vec<u8>) -> Option<String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let css = zip.by_name("_fuentes/tema.css").ok()?;
    let limite = 500 * 1024;
    if css.compression() != CompressionMethod::Stored || css.size() > limite {
        return None;
    }
    let mut contenido = String::new();
    css.take(limite + 1).read_to_string(&mut contenido).ok()?;
    (contenido.len() <= limite as usize).then(|| tema(&contenido))
}

impl<C: ParaGenerar> Ensayo<'_, C> {
    /// Obtiene las referencias en orden, sin seguir URL ni usar texto o archivos de terceros como instrucciones.
    async fn referencias(&self, avisos: &mut Vec<String>) -> Result<(Option<Value>, Vec<Value>), Error> {
        let catalogo = self.contexto["catalogo"].as_array().ok_or(SIN_MEDIDAS)?;
        let mut claves = catalogo
            .iter()
            .take(3)
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if claves.len() < 3 {
            avisos.push(format!(
                "Se encontraron {} de 3 referencias autorizadas de la marca.",
                claves.len()
            ));
        }
        let mut molde = None;
        for r in self.contexto["referencias"].as_array().into_iter().flatten() {
            let clave = r["referencia"].as_str().ok_or(SIN_MEDIDAS)?;
            if !claves.contains(&clave) {
                claves.push(clave);
            }
            if r["modo"] == "modelo" {
                molde = Some(clave);
            }
        }
        let mut modelo = None;
        let mut fichas = Vec::new();
        for clave in claves {
            match self.render.capturar(clave).await {
                Ok(captura) => {
                    let vistas = captura["vistas"]
                        .as_array()
                        .ok_or(SIN_MEDIDAS)?
                        .iter()
                        .map(|v| json!({"ancho":v["ancho"],"alto":v["alto"],"ficha":v["ficha"]}))
                        .collect::<Vec<_>>();
                    fichas.push(json!({"referencia":clave,"molde":molde==Some(clave),"vistas":vistas}));
                    if molde == Some(clave) {
                        modelo = Some(captura);
                    }
                }
                Err(_) if molde == Some(clave) => {
                    avisos.push("No se pudo capturar el molde autorizado. Se omitió la comparación.".into());
                }
                Err(_) => avisos.push("No se pudo capturar una referencia de la marca.".into()),
            }
        }
        Ok((modelo, fichas))
    }

    /// El juez trabaja sobre rondas aisladas y el informe queda ligado al paquete que realmente se entrega.
    pub async fn revisar(
        &self,
        actor: &Actor,
        fuentes: Fuentes,
        avisos: &mut Vec<String>,
    ) -> Result<Vec<u8>, Error> {
        // Se reserva tiempo para ambas correcciones y el ZIP incluso si el navegador deja de responder.
        let (molde, fichas, primera) =
            tokio::time::timeout(std::time::Duration::from_secs(100), async {
                let (molde, fichas) =
                    match tokio::time::timeout(std::time::Duration::from_secs(35), self.referencias(avisos))
                        .await
                    {
                        Ok(datos) => datos?,
                        Err(_) => {
                            avisos.push(
                        "Se agotó el tiempo para capturar referencias. Se omite la comparación con ellas."
                            .into(),
                    );
                            (None, Vec::new())
                        }
                    };
                let primera = disenar([Propuesta::Escrita(fuentes)], |f| self.medir(f), avisos).await?;
                Ok::<_, Error>((molde, fichas, primera))
            })
            .await
            .map_err(|_| SIN_MEDIDAS)??;
        let (mut candidata, visual) = revisar(primera, juez, |f| async move {
            tokio::time::timeout(std::time::Duration::from_secs(25), self.medir(f))
                .await
                .map_err(|_| SIN_MEDIDAS)?
        })
        .await;
        avisos.extend(visual.avisos.iter().map(|m| m.to_string()));
        if let Some(m) = molde {
            for v in m["vistas"].as_array().ok_or(SIN_MEDIDAS)? {
                let ancho = v["ancho"].as_u64().ok_or(SIN_MEDIDAS)?;
                let png = hex::decode(v["png_hex"].as_str().ok_or(SIN_MEDIDAS)?).map_err(|_| SIN_MEDIDAS)?;
                candidata.capturas.insert(format!("molde-{ancho}.png"), png);
                if ancho == 1440 {
                    candidata.controles.observar(
                        "molde",
                        "landing",
                        comparar_molde(&v["ficha"], &candidata.ficha),
                        "El molde y la página difieren en tipografía, paleta o secciones.",
                    );
                }
            }
        } else if self.contexto["referencias"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|r| r["modo"] == "modelo")
        {
            candidata.controles.observar(
                "molde",
                "landing",
                false,
                "No se pudo capturar el molde autorizado. Se omitió la comparación.",
            );
        } else {
            let previo = self
                .servidor
                .ultima_pagina(
                    actor,
                    self.destino.empresa,
                    CampanaId::desde(self.destino.campana),
                )
                .await;
            if let Some(css) = previo.ok().flatten().and_then(anterior) {
                let actual = candidata.fuentes.get("tema.css").map_or("", String::as_str);
                candidata.controles.observar(
                    "parecido",
                    "landing",
                    !parecido(&css, &tema(actual)),
                    "El acento y la fuente de títulos coinciden con el evento anterior.",
                );
            } else {
                avisos.push("No hay diseño anterior disponible para comparar.".into());
            }
        }
        for control in &candidata.controles.0 {
            if !control.ok && !avisos.iter().any(|a| a == control.detalle) {
                avisos.push(control.detalle.to_owned());
            }
        }
        let avisos = avisos.clone();
        let contexto = self.contexto.clone();
        tokio::task::spawn_blocking(move || {
            crate::paquete::armar(candidata, avisos, visual, fichas, &contexto)
        })
        .await
        .map_err(|_| SIN_MEDIDAS)?
    }
}
