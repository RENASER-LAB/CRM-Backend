//! La forma en la base de lo que se guarda entero en `jsonb` (etapas, consentimiento y opciones) y de una pregunta, y su paso a
//! los tipos del dominio. Lo usan la escritura y la lectura.

use campanas_domain::{ConsentimientoDeLanding, Etapa, Opcion, Pregunta, TipoPregunta};
use kernel::{
    CanalConsentimiento, CoberturaConsentimiento, ErrorAlmacen, FinalidadConsentimiento, PreguntaId,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct EtapaJson {
    nombre: String,
    disparador: String,
}

#[derive(Serialize, Deserialize)]
struct CoberturaJson {
    finalidad: String,
    canal: String,
}

#[derive(Serialize, Deserialize)]
struct ConsentimientoJson {
    version: String,
    texto: String,
    cubre: Vec<CoberturaJson>,
}

#[derive(Serialize, Deserialize)]
struct OpcionJson {
    texto: String,
    descalifica: bool,
    puntos: i32,
}

/// Algo guardado que ya no se lee: es una falla interna, no del pedido.
fn interno(que: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("{que} guardado no se lee"))
}

pub(crate) fn etapas_a_json(etapas: &[Etapa]) -> String {
    let v: Vec<EtapaJson> = etapas
        .iter()
        .map(|e| EtapaJson {
            nombre: e.nombre.clone(),
            disparador: e.disparador.clone(),
        })
        .collect();
    serde_json::to_string(&v).unwrap_or_else(|_| "[]".into())
}

pub(crate) fn etapas_de_json(texto: &str) -> Result<Vec<Etapa>, ErrorAlmacen> {
    let v: Vec<EtapaJson> = serde_json::from_str(texto).map_err(|_| interno("las etapas"))?;
    Ok(v.into_iter()
        .map(|e| Etapa {
            nombre: e.nombre,
            disparador: e.disparador,
        })
        .collect())
}

pub(crate) fn consentimiento_a_json(c: &ConsentimientoDeLanding) -> String {
    let v = ConsentimientoJson {
        version: c.version().to_owned(),
        texto: c.texto().to_owned(),
        cubre: c
            .cubre()
            .iter()
            .map(|k| CoberturaJson {
                finalidad: k.finalidad.como_texto().into(),
                canal: k.canal.como_texto().into(),
            })
            .collect(),
    };
    serde_json::to_string(&v).unwrap_or_else(|_| "{}".into())
}

pub(crate) fn consentimiento_de_json(texto: &str) -> Result<ConsentimientoDeLanding, ErrorAlmacen> {
    let v: ConsentimientoJson = serde_json::from_str(texto).map_err(|_| interno("el consentimiento"))?;
    let cubre = v
        .cubre
        .iter()
        .map(|k| {
            Some(CoberturaConsentimiento {
                finalidad: FinalidadConsentimiento::desde_texto(&k.finalidad)?,
                canal: CanalConsentimiento::desde_texto(&k.canal)?,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| interno("la cobertura"))?;
    ConsentimientoDeLanding::nuevo(&v.version, &v.texto, cubre).map_err(|_| interno("el consentimiento"))
}

pub(crate) fn opciones_a_json(opciones: &[Opcion]) -> Option<String> {
    if opciones.is_empty() {
        return None;
    }
    let v: Vec<OpcionJson> = opciones
        .iter()
        .map(|o| OpcionJson {
            texto: o.texto.clone(),
            descalifica: o.descalifica,
            puntos: o.puntos,
        })
        .collect();
    serde_json::to_string(&v).ok()
}

/// Una fila de `formulario_preguntas`.
#[derive(FromRow)]
pub(crate) struct FilaPregunta {
    pub id: Uuid,
    pub paso: i16,
    pub orden: i16,
    pub pregunta: String,
    pub tipo: String,
    pub obligatoria: bool,
    pub ayuda: Option<String>,
    pub palabra: Option<String>,
    pub opciones: Option<String>,
    pub retirada_en: Option<OffsetDateTime>,
}

/// Las columnas de [`FilaPregunta`], con `opciones` como texto (macro para armar SQL fijo con `concat!`).
macro_rules! columnas_pregunta {
    () => {
        "id, paso, orden, pregunta, tipo, obligatoria, ayuda, palabra, opciones::text AS opciones, retirada_en"
    };
}
pub(crate) use columnas_pregunta;

impl FilaPregunta {
    pub(crate) fn a_pregunta(self) -> Result<Pregunta, ErrorAlmacen> {
        let opciones = match self.opciones {
            None => Vec::new(),
            Some(t) => serde_json::from_str::<Vec<OpcionJson>>(&t)
                .map_err(|_| interno("las opciones"))?
                .into_iter()
                .map(|o| Opcion {
                    texto: o.texto,
                    descalifica: o.descalifica,
                    puntos: o.puntos,
                })
                .collect(),
        };
        Ok(Pregunta {
            id: PreguntaId::desde(self.id),
            paso: self.paso,
            orden: self.orden,
            etiqueta: self.pregunta,
            tipo: TipoPregunta::desde_texto(&self.tipo).ok_or_else(|| interno("el tipo de pregunta"))?,
            obligatoria: self.obligatoria,
            ayuda: self.ayuda,
            palabra: self.palabra,
            opciones,
            retirada: self.retirada_en.is_some(),
        })
    }
}
