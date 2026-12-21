//! Los cuerpos de campañas en JSON: lo que entra (sin campos desconocidos) y la ficha que sale, con la landing, sus preguntas y
//! los seis pasos calculados. Las fechas de la campaña van como `AAAA-MM-DD`.

use campanas_application::{
    CambioDeCampana, Clave, DatosNuevaCampana, EnlaceDePrueba, EstadoPaso, Ficha, PasosVistos,
    PedidoConsentimiento, PedidoLanding, PedidoPregunta, Pregunta, VistaLanding,
};
use plataforma::http::ErrorHttp;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::{Iso8601, Rfc3339};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Lee una fecha `AAAA-MM-DD` opcional.
fn fecha(campo: &'static str, v: Option<&str>) -> Result<Option<Date>, ErrorHttp> {
    v.map(|t| {
        Date::parse(t, &Iso8601::DATE).map_err(|_| ErrorHttp::dato_invalido(campo, "una fecha AAAA-MM-DD"))
    })
    .transpose()
}

fn texto_de_fecha(d: Option<Date>) -> Option<String> {
    d.and_then(|d| d.format(&Iso8601::DATE).ok())
        .map(|t| t.chars().take(10).collect())
}

fn texto_de_hora(t: Option<OffsetDateTime>) -> Option<String> {
    t.and_then(|t| t.format(&Rfc3339).ok())
}

/// `POST …/campanas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CrearCampanaDto {
    producto_id: Uuid,
    #[serde(default)]
    fecha_evento_id: Option<Uuid>,
    #[serde(default)]
    cuenta_anuncios_id: Option<Uuid>,
    nombre: String,
    #[serde(default)]
    frase: Option<String>,
    #[serde(default)]
    inicia_en: Option<String>,
    #[serde(default)]
    termina_en: Option<String>,
    #[serde(default)]
    plantilla_confirmacion: Option<String>,
    id_externo: Option<String>,
}

impl CrearCampanaDto {
    pub(crate) fn a_datos(self) -> Result<DatosNuevaCampana, ErrorHttp> {
        Ok(DatosNuevaCampana {
            producto: self.producto_id,
            fecha_evento: self.fecha_evento_id,
            cuenta: self.cuenta_anuncios_id,
            nombre: self.nombre,
            frase: self.frase,
            inicia_en: fecha("inicia_en", self.inicia_en.as_deref())?,
            termina_en: fecha("termina_en", self.termina_en.as_deref())?,
            plantilla_confirmacion: self.plantilla_confirmacion,
            id_externo: self.id_externo,
        })
    }
}

/// `PATCH …/campanas/{c}`: los mismos datos completos y la `version` leída.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EditarCampanaDto {
    version: i32,
    #[serde(flatten)]
    datos: CrearCampanaFlat,
}

/// Lo mismo que [`CrearCampanaDto`] para usarlo aplanado (serde no admite `deny_unknown_fields` con `flatten`).
#[derive(Deserialize)]
pub(crate) struct CrearCampanaFlat {
    producto_id: Uuid,
    #[serde(default)]
    fecha_evento_id: Option<Uuid>,
    #[serde(default)]
    cuenta_anuncios_id: Option<Uuid>,
    nombre: String,
    #[serde(default)]
    frase: Option<String>,
    #[serde(default)]
    inicia_en: Option<String>,
    #[serde(default)]
    termina_en: Option<String>,
    #[serde(default)]
    plantilla_confirmacion: Option<String>,
    id_externo: Option<String>,
}

impl EditarCampanaDto {
    pub(crate) fn a_cambio(self) -> Result<CambioDeCampana, ErrorHttp> {
        let d = self.datos;
        Ok(CambioDeCampana {
            version: self.version,
            datos: DatosNuevaCampana {
                producto: d.producto_id,
                fecha_evento: d.fecha_evento_id,
                cuenta: d.cuenta_anuncios_id,
                nombre: d.nombre,
                frase: d.frase,
                inicia_en: fecha("inicia_en", d.inicia_en.as_deref())?,
                termina_en: fecha("termina_en", d.termina_en.as_deref())?,
                plantilla_confirmacion: d.plantilla_confirmacion,
                id_externo: d.id_externo,
            },
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpcionDto {
    texto: String,
    #[serde(default)]
    descalifica: bool,
    #[serde(default)]
    puntos: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreguntaDto {
    #[serde(default)]
    id: Option<Uuid>,
    paso: i16,
    orden: i16,
    etiqueta: String,
    tipo: String,
    #[serde(default = "verdadero")]
    obligatoria: bool,
    #[serde(default)]
    ayuda: Option<String>,
    #[serde(default)]
    palabra: Option<String>,
    #[serde(default)]
    opciones: Vec<OpcionDto>,
}

fn verdadero() -> bool {
    true
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EtapaDto {
    nombre: String,
    disparador: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CoberturaDto {
    finalidad: String,
    canal: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConsentimientoDto {
    version: String,
    texto: String,
    cubre: Vec<CoberturaDto>,
}

/// `PUT …/campanas/{c}/landing`: la landing entera y su cuestionario, con la `version` de la campaña.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LandingDto {
    version: i32,
    titular: String,
    descripcion: String,
    registro: String,
    #[serde(default)]
    link_pago: Option<String>,
    #[serde(default)]
    dominio_url: Option<String>,
    #[serde(default)]
    ruta_url: Option<String>,
    #[serde(default)]
    direccion: Option<String>,
    #[serde(default)]
    prefijo_eventos: Option<String>,
    #[serde(default)]
    etapas: Vec<EtapaDto>,
    #[serde(default)]
    filtro: bool,
    #[serde(default)]
    puntaje_minimo: Option<i16>,
    #[serde(default)]
    consentimiento: Option<ConsentimientoDto>,
    #[serde(default)]
    pixel_recurso_id: Option<Uuid>,
    preguntas: Vec<PreguntaDto>,
}

/// Tope de preguntas por cuestionario.
const MAX_PREGUNTAS: usize = 200;

impl LandingDto {
    pub(crate) fn a_pedido(self) -> Result<PedidoLanding, ErrorHttp> {
        if self.preguntas.len() > MAX_PREGUNTAS || self.etapas.len() > 7 {
            return Err(ErrorHttp::dato_invalido(
                "preguntas",
                "hasta 200 preguntas y 7 etapas",
            ));
        }
        Ok(PedidoLanding {
            version: self.version,
            titular: self.titular,
            descripcion: self.descripcion,
            registro: self.registro,
            link_pago: self.link_pago,
            dominio_url: self.dominio_url,
            ruta_url: self.ruta_url,
            direccion: self.direccion,
            prefijo_eventos: self.prefijo_eventos,
            etapas: self
                .etapas
                .into_iter()
                .map(|e| (e.nombre, e.disparador))
                .collect(),
            filtro: self.filtro,
            puntaje_minimo: self.puntaje_minimo,
            consentimiento: self.consentimiento.map(|c| PedidoConsentimiento {
                version: c.version,
                texto: c.texto,
                cubre: c.cubre.into_iter().map(|k| (k.finalidad, k.canal)).collect(),
            }),
            pixel_recurso_id: self.pixel_recurso_id,
            preguntas: self
                .preguntas
                .into_iter()
                .map(|p| PedidoPregunta {
                    id: p.id,
                    paso: p.paso,
                    orden: p.orden,
                    etiqueta: p.etiqueta,
                    tipo: p.tipo,
                    obligatoria: p.obligatoria,
                    ayuda: p.ayuda,
                    palabra: p.palabra,
                    opciones: p
                        .opciones
                        .into_iter()
                        .map(|o| (o.texto, o.descalifica, o.puntos))
                        .collect(),
                })
                .collect(),
        })
    }
}

#[derive(Serialize)]
pub(crate) struct PreguntaRespuesta {
    id: Uuid,
    paso: i16,
    orden: i16,
    etiqueta: String,
    tipo: &'static str,
    obligatoria: bool,
    ayuda: Option<String>,
    palabra: Option<String>,
    opciones: Vec<OpcionDto>,
}

impl From<&Pregunta> for PreguntaRespuesta {
    fn from(q: &Pregunta) -> Self {
        Self {
            id: q.id.valor(),
            paso: q.paso,
            orden: q.orden,
            etiqueta: q.etiqueta.clone(),
            tipo: q.tipo.como_texto(),
            obligatoria: q.obligatoria,
            ayuda: q.ayuda.clone(),
            palabra: q.palabra.clone(),
            opciones: q
                .opciones
                .iter()
                .map(|o| OpcionDto {
                    texto: o.texto.clone(),
                    descalifica: o.descalifica,
                    puntos: o.puntos,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct LandingRespuesta {
    titular: String,
    descripcion: String,
    registro: &'static str,
    link_pago: Option<String>,
    dominio_url: Option<String>,
    ruta_url: Option<String>,
    direccion: Option<String>,
    prefijo_eventos: Option<String>,
    etapas: Vec<EtapaDto>,
    filtro: bool,
    puntaje_minimo: Option<i16>,
    consentimiento: Option<ConsentimientoDto>,
    pixel_recurso_id: Option<Uuid>,
    origen: Option<String>,
    edicion_id: Option<Uuid>,
    tiene_montaje_aprobado: bool,
    tiene_pagina: bool,
    pagina_aprobada: bool,
    publicada_en: Option<String>,
    revision_estado: Option<String>,
    /// Las preguntas activas (las retiradas no salen en la página ni se exigen).
    preguntas: Vec<PreguntaRespuesta>,
}

impl From<&VistaLanding> for LandingRespuesta {
    /// Expone la edición observada en el historial y la disponibilidad del montaje sin enviar su contenido.
    fn from(l: &VistaLanding) -> Self {
        let d = &l.datos;
        Self {
            titular: d.titular.clone(),
            descripcion: d.descripcion.clone(),
            registro: d.registro.como_texto(),
            link_pago: d.link_pago.clone(),
            dominio_url: d.dominio_url.clone(),
            ruta_url: d.ruta_url.clone(),
            direccion: d.direccion.clone(),
            prefijo_eventos: d.prefijo_eventos.clone(),
            etapas: d
                .etapas
                .iter()
                .map(|e| EtapaDto {
                    nombre: e.nombre.clone(),
                    disparador: e.disparador.clone(),
                })
                .collect(),
            filtro: d.filtro,
            puntaje_minimo: d.puntaje_minimo,
            consentimiento: d.consentimiento.as_ref().map(|c| ConsentimientoDto {
                version: c.version().to_owned(),
                texto: c.texto().to_owned(),
                cubre: c
                    .cubre()
                    .iter()
                    .map(|k| CoberturaDto {
                        finalidad: k.finalidad.como_texto().into(),
                        canal: k.canal.como_texto().into(),
                    })
                    .collect(),
            }),
            pixel_recurso_id: d.pixel,
            origen: l.origen.clone(),
            tiene_pagina: l.archivo.is_some(),
            edicion_id: l.archivo,
            tiene_montaje_aprobado: l.archivo_aprobado.is_some() && l.montaje.is_some(),
            pagina_aprobada: l.pagina_aprobada(),
            publicada_en: texto_de_hora(l.publicada_en),
            revision_estado: l.revision_estado.clone(),
            preguntas: l
                .preguntas
                .iter()
                .filter(|q| !q.retirada)
                .map(Into::into)
                .collect(),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct PasoRespuesta {
    paso: &'static str,
    numero: u8,
    estado: &'static str,
}

#[derive(Serialize)]
pub(crate) struct PasosRespuesta {
    /// «Paso N de 6», «Aprobada · falta comprobar» o «Publicada».
    etiqueta: String,
    /// El primero sin terminar (1 a 6); 7 = todos hechos.
    actual: u8,
    lista: Vec<PasoRespuesta>,
    comprobaciones: ComprobacionesRespuesta,
}

#[derive(Serialize)]
pub(crate) struct ComprobacionesRespuesta {
    abrio: bool,
    meta: bool,
    prueba: bool,
}

impl From<&PasosVistos> for PasosRespuesta {
    fn from(p: &PasosVistos) -> Self {
        let claves = [
            Clave::Pagina,
            Clave::Revision,
            Clave::Medicion,
            Clave::Enlace,
            Clave::Aprobar,
            Clave::Comprobar,
        ];
        Self {
            etiqueta: p.pasos.etiqueta(),
            actual: p.pasos.actual,
            lista: claves
                .iter()
                .zip(p.pasos.estados.iter())
                .map(|(c, e): (&Clave, &EstadoPaso)| PasoRespuesta {
                    paso: c.como_texto(),
                    numero: c.numero(),
                    estado: e.como_texto(),
                })
                .collect(),
            comprobaciones: ComprobacionesRespuesta {
                abrio: p.comprobaciones.abrio,
                meta: p.comprobaciones.meta,
                prueba: p.comprobaciones.prueba,
            },
        }
    }
}

/// Una campaña en la lista.
#[derive(Serialize)]
pub(crate) struct CampanaResumen {
    pasos_hechos: u8,
    accion_pendiente: Option<&'static str>,
    id: Uuid,
    codigo: String,
    nombre: String,
    estado: &'static str,
    marca_id: Uuid,
    producto_id: Uuid,
    version: i32,
    creado_en: Option<String>,
}

impl CampanaResumen {
    /// Conserva el paso pendiente de la ficha y el cursor de la campaña visible.
    pub(crate) fn de(resumen: &campanas_application::ResumenCampana) -> Self {
        let c = &resumen.campana;
        let marca = resumen.marca;
        Self {
            pasos_hechos: resumen.pasos_hechos,
            accion_pendiente: resumen.accion_pendiente,
            id: c.id.valor(),
            codigo: c.codigo.clone(),
            nombre: c.nombre.clone(),
            estado: c.estado.como_texto(),
            marca_id: marca.valor(),
            producto_id: c.producto,
            version: c.version,
            creado_en: texto_de_hora(Some(c.creado_en)),
        }
    }
}

/// La ficha de una campaña.
#[derive(Serialize)]
pub(crate) struct FichaRespuesta {
    #[serde(skip_serializing_if = "Option::is_none")]
    contactos_unicos: Option<i64>,
    id: Uuid,
    codigo: String,
    nombre: String,
    estado: &'static str,
    marca_id: Uuid,
    producto_id: Uuid,
    fecha_evento_id: Option<Uuid>,
    cuenta_anuncios_id: Option<Uuid>,
    frase: Option<String>,
    inicia_en: Option<String>,
    termina_en: Option<String>,
    plantilla_confirmacion: Option<String>,
    id_externo: Option<String>,
    version: i32,
    creado_en: Option<String>,
    landing: Option<LandingRespuesta>,
    pasos: Option<PasosRespuesta>,
}

impl From<&Ficha> for FichaRespuesta {
    fn from(f: &Ficha) -> Self {
        let c = &f.campana;
        Self {
            contactos_unicos: f.contactos_unicos,
            id: c.id.valor(),
            codigo: c.codigo.clone(),
            nombre: c.nombre.clone(),
            estado: c.estado.como_texto(),
            marca_id: f.marca.valor(),
            producto_id: c.producto,
            fecha_evento_id: c.fecha_evento,
            cuenta_anuncios_id: c.cuenta,
            frase: c.frase.clone(),
            inicia_en: texto_de_fecha(c.inicia_en),
            termina_en: texto_de_fecha(c.termina_en),
            plantilla_confirmacion: c.plantilla_confirmacion.clone(),
            id_externo: c.id_externo.clone(),
            version: c.version,
            creado_en: texto_de_hora(Some(c.creado_en)),
            landing: f.landing.as_ref().map(Into::into),
            pasos: f.pasos.as_ref().map(Into::into),
        }
    }
}

/// La ficha de pasos sola (`GET …/pasos`).
pub(crate) fn pasos_de(f: &Ficha) -> Option<PasosRespuesta> {
    f.pasos.as_ref().map(Into::into)
}

/// La revisión vigente (`GET …/landing/revision`).
#[derive(Serialize)]
pub(crate) struct RevisionRespuesta {
    pub(crate) hallazgos: Vec<serde_json::Value>,
    pub(crate) opciones: Vec<String>,
    pub(crate) fechas: Vec<serde_json::Value>,
    pub(crate) estado: Option<String>,
    pub(crate) al_dia: bool,
}

/// El enlace de prueba (`POST …/prueba`).
#[derive(Serialize)]
pub(crate) struct PruebaRespuesta {
    url: String,
    marca_prueba: String,
    vence_en: Option<String>,
}

impl From<EnlaceDePrueba> for PruebaRespuesta {
    fn from(e: EnlaceDePrueba) -> Self {
        Self {
            url: format!("/l/{}/?prueba={}", e.codigo, e.marca),
            marca_prueba: e.marca,
            vence_en: texto_de_hora(Some(e.vence_en)),
        }
    }
}

/// `?estado=…&cursor=…&limite=…` de la lista.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FiltroLista {
    pub(crate) marca_id: Option<Uuid>,
    pub(crate) cuenta_id: Option<Uuid>,
    pub(crate) buscar: Option<String>,
    #[serde(default)]
    pub(crate) estado: Option<String>,
    #[serde(default)]
    pub(crate) cursor: Option<Uuid>,
    #[serde(default)]
    pub(crate) limite: Option<u16>,
}

/// Una página de la lista.
#[derive(Serialize)]
pub(crate) struct ListaRespuesta {
    pub(crate) datos: Vec<CampanaResumen>,
    pub(crate) siguiente: Option<Uuid>,
}
