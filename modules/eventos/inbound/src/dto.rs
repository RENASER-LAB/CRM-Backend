//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Los montos viajan en céntimos con su moneda
//! («PEN» o «USD»); las fechas, en RFC 3339; las personas y marcas, como ids. Las formas son las de `docs/api/openapi.json`.

use eventos_api::FechaEventoId;
use eventos_application::{
    CambioEvento, CobroVista, ContactoVista, Cupos, DatosDeEvento, DatosDeInscripcion,
    DevolucionPorAprobarVista, ErrorEventos, EsperaVista, EventoResumidoVista, EventoVista, ExcepcionVista,
    FechaVista, InscripcionCargada, InscripcionHecha, InscritoVista, Modalidad, Moneda, NuevaFecha,
    OfertaHecha, PagoDeInscripcionVista, Periodo, RecordatorioVista, ResumenVista,
};
use kernel::{ContactoId, MarcaId};
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Distingue «el campo no vino» (`None`) de «vino `null`» (`Some(None)`): vaciar un dato es un cambio.
fn presente<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

/// La moneda del cuerpo; otra que no sea `PEN` o `USD` es un dato inválido.
fn moneda(texto: &str) -> Result<Moneda, ErrorEventos> {
    match texto {
        "PEN" => Ok(Moneda::Pen),
        "USD" => Ok(Moneda::Usd),
        _ => Err(ErrorEventos::Dato {
            campo: "moneda",
            motivo: "debe ser PEN o USD".into(),
        }),
    }
}

/// La moneda como viaja.
fn moneda_texto(m: Moneda) -> &'static str {
    match m {
        Moneda::Pen => "PEN",
        Moneda::Usd => "USD",
    }
}

/// Un porcentaje de 0 a 100.
fn porcentaje(valor: i64) -> Result<u8, ErrorEventos> {
    u8::try_from(valor)
        .ok()
        .filter(|p| *p <= 100)
        .ok_or(ErrorEventos::Dato {
            campo: "porcentaje_separacion",
            motivo: "va de 0 a 100".into(),
        })
}

/// `?periodo=proximos|realizados&limite=N` de `GET …/eventos`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroEventos {
    periodo: Option<String>,
    limite: Option<u16>,
}

impl FiltroEventos {
    /// El periodo pedido (por defecto, los próximos); otro texto es un dato inválido.
    pub fn periodo(&self) -> Result<Periodo, ErrorEventos> {
        match self.periodo.as_deref() {
            None | Some("proximos") => Ok(Periodo::Proximos),
            Some("realizados") => Ok(Periodo::Realizados),
            Some(_) => Err(ErrorEventos::Dato {
                campo: "periodo",
                motivo: "debe ser proximos o realizados".into(),
            }),
        }
    }

    /// El límite acotado con [`kernel::Limite::desde`].
    pub fn limite(&self) -> kernel::Limite {
        kernel::Limite::desde(self.limite)
    }
}

/// `?limite=N` de las listas.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroLimite {
    limite: Option<u16>,
}

impl FiltroLimite {
    /// El límite acotado con [`kernel::Limite::desde`].
    pub fn limite(&self) -> kernel::Limite {
        kernel::Limite::desde(self.limite)
    }
}

/// `?buscar=…&limite=N` de la puerta.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroPuerta {
    buscar: Option<String>,
    limite: Option<u16>,
}

impl FiltroPuerta {
    /// El texto buscado (vacío = todos) y el límite. Un texto de más de 100 caracteres es un dato inválido.
    pub fn partes(&self) -> Result<(String, kernel::Limite), ErrorEventos> {
        let texto = self.buscar.clone().unwrap_or_default();
        if texto.chars().count() > 100 {
            return Err(ErrorEventos::Dato {
                campo: "buscar",
                motivo: "hasta 100 caracteres".into(),
            });
        }
        Ok((texto, kernel::Limite::desde(self.limite)))
    }
}

/// `?etapa=…&limite=N` de la cobranza.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroCobranza {
    etapa: Option<String>,
    limite: Option<u16>,
}

/// Las etapas de cobranza que se pueden pedir.
const ETAPAS: [&str; 5] = ["por_enviar", "enlace_enviado", "parcial", "vencido", "cobrado"];

impl FiltroCobranza {
    /// La etapa pedida (si vino, una de [`ETAPAS`]) y el límite.
    pub fn partes(&self) -> Result<(Option<&str>, kernel::Limite), ErrorEventos> {
        if let Some(e) = self.etapa.as_deref()
            && !ETAPAS.contains(&e)
        {
            return Err(ErrorEventos::Dato {
                campo: "etapa",
                motivo: "no es una etapa de cobranza".into(),
            });
        }
        Ok((self.etapa.as_deref(), kernel::Limite::desde(self.limite)))
    }
}

/// Una fecha de evento en el cuerpo (al crear el evento, agregar una fecha o cambiarla).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FechaDto {
    #[serde(with = "time::serde::rfc3339")]
    inicia_en: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    termina_en: Option<OffsetDateTime>,
    modalidad: String,
    lugar: Option<String>,
    enlace: Option<String>,
    cupos: Option<i64>,
}

impl FechaDto {
    /// La fecha para el caso de uso: la modalidad y los cupos se validan aquí; que termine después de empezar, en el dominio.
    pub fn a_nueva(self) -> Result<NuevaFecha, ErrorEventos> {
        let cupos = match self.cupos {
            None => Cupos::ILIMITADOS,
            Some(c) => Cupos::limitados(i32::try_from(c).map_err(|_| ErrorEventos::Dato {
                campo: "cupos",
                motivo: "fuera de rango".into(),
            })?)?,
        };
        Ok(NuevaFecha {
            inicia_en: self.inicia_en,
            termina_en: self.termina_en,
            modalidad: Modalidad::desde_texto(&self.modalidad)?,
            lugar: self.lugar,
            enlace: self.enlace,
            cupos,
        })
    }
}

/// Cuerpo de `POST …/eventos`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearEventoDto {
    marca_id: Uuid,
    nombre: String,
    precio_centimos: i64,
    moneda: String,
    dirige: Option<String>,
    porcentaje_separacion: i64,
    enlace_grupo: Option<String>,
    fecha: FechaDto,
}

impl CrearEventoDto {
    /// La orden del caso de uso, que valida el resto.
    pub fn a_datos(self) -> Result<DatosDeEvento, ErrorEventos> {
        Ok(DatosDeEvento {
            marca: MarcaId::desde(self.marca_id),
            nombre: self.nombre,
            precio_centavos: self.precio_centimos,
            moneda: moneda(&self.moneda)?,
            dirige: self.dirige,
            porcentaje_separacion: porcentaje(self.porcentaje_separacion)?,
            enlace_grupo: self.enlace_grupo,
            fecha: self.fecha.a_nueva()?,
        })
    }
}

/// Cuerpo de `PATCH …/eventos/{p}`: lo que no viene no cambia; `null` vacía lo que admite vacío.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditarEventoDto {
    nombre: Option<String>,
    precio_centimos: Option<i64>,
    #[serde(default, deserialize_with = "presente")]
    dirige: Option<Option<String>>,
    porcentaje_separacion: Option<i64>,
    #[serde(default, deserialize_with = "presente")]
    enlace_grupo: Option<Option<String>>,
}

impl EditarEventoDto {
    /// El cambio para el caso de uso; sin ningún campo es un dato inválido.
    pub fn a_cambio(self) -> Result<CambioEvento, ErrorEventos> {
        let cambio = CambioEvento {
            nombre: self.nombre,
            precio_centavos: self.precio_centimos,
            dirige: self.dirige,
            porcentaje_separacion: self.porcentaje_separacion.map(porcentaje).transpose()?,
            enlace_grupo: self.enlace_grupo,
        };
        if cambio == CambioEvento::default() {
            return Err(ErrorEventos::Dato {
                campo: "cuerpo",
                motivo: "envía al menos un campo para cambiar".into(),
            });
        }
        Ok(cambio)
    }
}

/// Cuerpo de `POST …/eventos/{p}/lista-espera`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnotarDto {
    pub fecha_id: Uuid,
    pub contacto_id: Uuid,
}

/// Cuerpo de `POST …/eventos/{p}/lista-espera/ofrecer`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfrecerDto {
    pub fecha_id: Uuid,
}

/// Tope de inscripciones por pedido de `POST …/grupo`.
pub const MAX_GRUPO: usize = 100;

/// Cuerpo de `POST …/eventos/{p}/grupo`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrupoDto {
    pub inscripciones: Vec<Uuid>,
}

/// Cuerpo de `POST …/eventos/{p}/check-in`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckInDto {
    pub codigo: String,
}

/// Cuerpo de `POST …/inscripciones`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InscribirDto {
    fecha_id: Uuid,
    contacto_id: Uuid,
    lead_id: Option<Uuid>,
    acompanantes: i64,
    #[serde(default, with = "time::serde::rfc3339::option")]
    limite_pago: Option<OffsetDateTime>,
}

impl InscribirDto {
    /// La orden del caso de uso; los acompañantes fuera de rango son un dato inválido.
    pub fn a_datos(self) -> Result<DatosDeInscripcion, ErrorEventos> {
        Ok(DatosDeInscripcion {
            fecha: FechaEventoId::desde(self.fecha_id),
            contacto: ContactoId::desde(self.contacto_id),
            lead: self.lead_id.map(eventos_api::LeadId::desde),
            acompanantes: i16::try_from(self.acompanantes).map_err(|_| ErrorEventos::Dato {
                campo: "acompanantes",
                motivo: "fuera de rango".into(),
            })?,
            limite_pago: self.limite_pago,
        })
    }
}

/// Una fecha en la respuesta.
#[derive(Serialize)]
pub struct FechaRespuesta {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    inicia_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    termina_en: Option<OffsetDateTime>,
    modalidad: String,
    lugar: Option<String>,
    enlace: Option<String>,
    cupos: Option<i32>,
}

impl From<FechaVista> for FechaRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(f: FechaVista) -> Self {
        Self {
            id: f.id.valor(),
            inicia_en: f.inicia_en,
            termina_en: f.termina_en,
            modalidad: f.modalidad,
            lugar: f.lugar,
            enlace: f.enlace,
            cupos: f.cupos,
        }
    }
}

/// Un recordatorio en la respuesta.
#[derive(Serialize)]
pub struct RecordatorioRespuesta {
    id: Uuid,
    fecha_id: Uuid,
    momento: String,
    #[serde(with = "time::serde::rfc3339")]
    programado_para: OffsetDateTime,
    estado: String,
    sin_plantilla: bool,
    alcance: u32,
}

impl From<RecordatorioVista> for RecordatorioRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(r: RecordatorioVista) -> Self {
        Self {
            id: r.id.valor(),
            fecha_id: r.fecha.valor(),
            momento: r.momento,
            programado_para: r.programado_para,
            estado: r.estado,
            sin_plantilla: r.sin_plantilla,
            alcance: r.alcance,
        }
    }
}

/// El embudo de un evento.
#[derive(Serialize)]
pub struct EmbudoRespuesta {
    registrados: u32,
    confirmados: u32,
    asistieron: u32,
    compraron: u32,
}

/// Un evento en la respuesta (`Evento` del contrato).
#[derive(Serialize)]
pub struct EventoRespuesta {
    producto_id: Uuid,
    marca_id: Uuid,
    nombre: String,
    precio_centimos: i64,
    moneda: &'static str,
    estado: String,
    dirige: Option<String>,
    porcentaje_separacion: u8,
    enlace_grupo: Option<String>,
    fechas: Vec<FechaRespuesta>,
    embudo: EmbudoRespuesta,
    recordatorios: Vec<RecordatorioRespuesta>,
}

impl From<EventoVista> for EventoRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(e: EventoVista) -> Self {
        Self {
            producto_id: e.producto.valor(),
            marca_id: e.marca.valor(),
            nombre: e.nombre,
            precio_centimos: e.precio_centavos,
            moneda: moneda_texto(e.moneda),
            estado: e.estado,
            dirige: e.dirige,
            porcentaje_separacion: e.porcentaje_separacion,
            enlace_grupo: e.enlace_grupo,
            fechas: e.fechas.into_iter().map(Into::into).collect(),
            embudo: EmbudoRespuesta {
                registrados: e.embudo.registrados,
                confirmados: e.embudo.confirmados,
                asistieron: e.embudo.asistieron,
                compraron: e.embudo.compraron,
            },
            recordatorios: e.recordatorios.into_iter().map(Into::into).collect(),
        }
    }
}

/// `{ eventos: [...] }`.
#[derive(Serialize)]
pub struct ListaEventos {
    pub eventos: Vec<EventoRespuesta>,
}

/// Los totales de la pantalla de eventos.
#[derive(Serialize)]
pub struct ResumenRespuesta {
    registrados_proximos: u32,
    porcentaje_asistencia: u8,
    compraron_despues: u32,
}

impl From<ResumenVista> for ResumenRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(r: ResumenVista) -> Self {
        Self {
            registrados_proximos: r.registrados_proximos,
            porcentaje_asistencia: r.porcentaje_asistencia,
            compraron_despues: r.compraron_despues,
        }
    }
}

/// La persona de una inscripción o de la lista de espera.
#[derive(Serialize)]
pub struct PersonaRespuesta {
    id: Uuid,
    nombre: String,
    dni: Option<String>,
    telefono: Option<String>,
}

impl From<ContactoVista> for PersonaRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(c: ContactoVista) -> Self {
        Self {
            id: c.id.valor(),
            nombre: c.nombre,
            dni: c.dni,
            telefono: c.telefono,
        }
    }
}

/// El cobro de una inscripción.
#[derive(Serialize)]
pub struct CobroRespuesta {
    moneda: &'static str,
    total_centimos: i64,
    pagado_centimos: i64,
    saldo_centimos: i64,
    estado: String,
    etapa: String,
    enlace_enviado: bool,
}

impl From<CobroVista> for CobroRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(c: CobroVista) -> Self {
        Self {
            moneda: c.moneda,
            total_centimos: c.total_centavos,
            pagado_centimos: c.pagado_centavos,
            saldo_centimos: c.saldo_centavos,
            estado: c.estado,
            etapa: c.etapa,
            enlace_enviado: c.enlace_enviado,
        }
    }
}

/// Una inscripción en la respuesta (`InscritoDeEvento` del contrato).
#[derive(Serialize)]
pub struct InscritoRespuesta {
    id: Uuid,
    fecha_id: Uuid,
    codigo: String,
    estado: String,
    acompanantes: u16,
    #[serde(with = "time::serde::rfc3339::option")]
    limite_pago: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    registrada_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    llegada_en: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    en_grupo_en: Option<OffsetDateTime>,
    contacto: Option<PersonaRespuesta>,
    /// El pedido de ventas (para sus enlaces y pagos); `null` si es gratis.
    pedido_id: Option<Uuid>,
    cobro: Option<CobroRespuesta>,
}

impl From<InscritoVista> for InscritoRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(i: InscritoVista) -> Self {
        Self {
            id: i.id.valor(),
            fecha_id: i.fecha.valor(),
            codigo: i.codigo,
            estado: i.estado,
            acompanantes: i.acompanantes,
            limite_pago: i.limite_pago,
            registrada_en: i.registrada_en,
            llegada_en: i.llegada_en,
            en_grupo_en: i.en_grupo_en,
            contacto: i.contacto.map(Into::into),
            pedido_id: i.cobro.as_ref().map(|c| c.pedido.valor()),
            cobro: i.cobro.map(Into::into),
        }
    }
}

impl From<&InscripcionCargada> for InscritoRespuesta {
    /// La inscripción que acaba de cambiar en la puerta, sin persona ni cobro (la pantalla ya los tiene).
    fn from(c: &InscripcionCargada) -> Self {
        let i = &c.inscripcion;
        Self {
            id: c.id.valor(),
            fecha_id: c.fecha.valor(),
            codigo: i.codigo().to_string(),
            estado: i.estado().como_texto().to_owned(),
            acompanantes: i.acompanantes().cuantos(),
            limite_pago: i.limite_pago(),
            registrada_en: i.registrada_en(),
            llegada_en: i.llegada_en(),
            en_grupo_en: i.en_grupo_en(),
            contacto: None,
            pedido_id: None,
            cobro: None,
        }
    }
}

/// `{ inscripciones: [...] }`.
#[derive(Serialize)]
pub struct ListaInscritos {
    pub inscripciones: Vec<InscritoRespuesta>,
}

/// Alguien en la lista de espera.
#[derive(Serialize)]
pub struct EsperaRespuesta {
    id: Uuid,
    fecha_id: Uuid,
    contacto: Option<PersonaRespuesta>,
    #[serde(with = "time::serde::rfc3339")]
    desde: OffsetDateTime,
    posicion: Option<u32>,
    #[serde(with = "time::serde::rfc3339::option")]
    oferta_hasta: Option<OffsetDateTime>,
}

impl From<EsperaVista> for EsperaRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(e: EsperaVista) -> Self {
        Self {
            id: e.id.valor(),
            fecha_id: e.fecha.valor(),
            contacto: e.contacto.map(Into::into),
            desde: e.desde,
            posicion: e.posicion,
            oferta_hasta: e.oferta_hasta,
        }
    }
}

/// `{ espera: [...] }`.
#[derive(Serialize)]
pub struct ListaEspera {
    pub espera: Vec<EsperaRespuesta>,
}

/// `{ id }` de lo recién creado.
#[derive(Serialize)]
pub struct Creado {
    pub id: Uuid,
}

/// La oferta de un cupo.
#[derive(Serialize)]
pub struct OfertaRespuesta {
    espera_id: Uuid,
    contacto_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    ofrecida_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    hasta: OffsetDateTime,
}

/// `{ oferta }`: `null` si no había cupo o nadie a quien ofrecer.
#[derive(Serialize)]
pub struct ResultadoOferta {
    oferta: Option<OfertaRespuesta>,
}

impl From<Option<OfertaHecha>> for ResultadoOferta {
    /// Pasa la oferta a la respuesta.
    fn from(o: Option<OfertaHecha>) -> Self {
        Self {
            oferta: o.map(|o| OfertaRespuesta {
                espera_id: o.espera.valor(),
                contacto_id: o.contacto.valor(),
                ofrecida_en: o.oferta.ofrecida_en(),
                hasta: o.oferta.hasta(),
            }),
        }
    }
}

/// `{ agregadas, con_deuda }` de `POST …/grupo`.
#[derive(Serialize)]
pub struct ResultadoGrupo {
    pub agregadas: u32,
    pub con_deuda: Vec<Uuid>,
}

/// `{ resultado, deuda_centimos, inscripcion }` del check-in y de marcar la llegada.
#[derive(Serialize)]
pub struct ResultadoCheckIn {
    pub resultado: &'static str,
    pub deuda_centimos: i64,
    pub inscripcion: InscritoRespuesta,
}

/// `{ llegaron, esperados, inscripciones }` de la puerta.
#[derive(Serialize)]
pub struct PuertaRespuesta {
    pub llegaron: u32,
    pub esperados: u32,
    pub inscripciones: Vec<InscritoRespuesta>,
}

/// La inscripción recién hecha.
#[derive(Serialize)]
pub struct InscripcionCreada {
    id: Uuid,
    codigo: String,
    estado: &'static str,
    pedido_item_id: Option<Uuid>,
}

impl From<InscripcionHecha> for InscripcionCreada {
    /// Pasa la inscripción a la respuesta.
    fn from(h: InscripcionHecha) -> Self {
        Self {
            id: h.id.valor(),
            codigo: h.inscripcion.codigo().to_string(),
            estado: h.inscripcion.estado().como_texto(),
            pedido_item_id: h.pedido_item.map(|i| i.valor()),
        }
    }
}

/// El evento de una fila de pagos.
#[derive(Serialize)]
pub struct EventoResumido {
    producto_id: Uuid,
    nombre: String,
}

impl From<EventoResumidoVista> for EventoResumido {
    /// Pasa la vista a la respuesta.
    fn from(e: EventoResumidoVista) -> Self {
        Self {
            producto_id: e.producto.valor(),
            nombre: e.nombre,
        }
    }
}

/// Una excepción de pago.
#[derive(Serialize)]
pub struct ExcepcionRespuesta {
    tipo: &'static str,
    detalle: String,
    pago_id: Option<Uuid>,
    monto_centimos: Option<i64>,
    pagado_centimos: Option<i64>,
    total_centimos: Option<i64>,
    inscripcion: InscritoRespuesta,
    evento: EventoResumido,
}

impl From<ExcepcionVista> for ExcepcionRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(e: ExcepcionVista) -> Self {
        Self {
            tipo: e.tipo,
            detalle: e.detalle,
            pago_id: e.pago.map(|p| p.valor()),
            monto_centimos: e.monto_centavos,
            pagado_centimos: e.pagado_centavos,
            total_centimos: e.total_centavos,
            inscripcion: e.inscripcion.into(),
            evento: e.evento.into(),
        }
    }
}

/// `{ excepciones: [...] }`.
#[derive(Serialize)]
pub struct ListaExcepciones {
    pub excepciones: Vec<ExcepcionRespuesta>,
}

/// Un pago confirmado.
#[derive(Serialize)]
pub struct PagoDeInscripcionRespuesta {
    pago_id: Uuid,
    via: String,
    monto_centimos: i64,
    moneda: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    recibido_en: OffsetDateTime,
    inscripcion: InscritoRespuesta,
    evento: EventoResumido,
}

impl From<PagoDeInscripcionVista> for PagoDeInscripcionRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(p: PagoDeInscripcionVista) -> Self {
        Self {
            pago_id: p.pago.valor(),
            via: p.via,
            monto_centimos: p.monto_centavos,
            moneda: p.moneda,
            recibido_en: p.recibido_en,
            inscripcion: p.inscripcion.into(),
            evento: p.evento.into(),
        }
    }
}

/// `{ pagos: [...] }`.
#[derive(Serialize)]
pub struct ListaPagos {
    pub pagos: Vec<PagoDeInscripcionRespuesta>,
}

/// Una fila de cobranza.
#[derive(Serialize)]
pub struct FilaCobranza {
    inscripcion: InscritoRespuesta,
    evento: EventoResumido,
}

/// `{ cobranza: [...] }`.
#[derive(Serialize)]
pub struct ListaCobranza {
    pub cobranza: Vec<FilaCobranza>,
}

impl From<eventos_application::CobranzaVista> for FilaCobranza {
    /// Pasa la vista a la respuesta.
    fn from(c: eventos_application::CobranzaVista) -> Self {
        Self {
            inscripcion: c.inscripcion.into(),
            evento: c.evento.into(),
        }
    }
}

/// Una devolución por aprobar, con quién pagó y el evento. `solicitado_por` no puede aprobarla ni rechazarla.
#[derive(Serialize)]
pub struct DevolucionRespuesta {
    id: Uuid,
    pago_id: Uuid,
    monto_centimos: i64,
    moneda: &'static str,
    motivo: String,
    solicitado_por: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    solicitado_en: OffsetDateTime,
    contacto: Option<PersonaRespuesta>,
    evento: EventoResumido,
}

impl From<DevolucionPorAprobarVista> for DevolucionRespuesta {
    /// Pasa la vista a la respuesta.
    fn from(d: DevolucionPorAprobarVista) -> Self {
        Self {
            id: d.id.valor(),
            pago_id: d.pago.valor(),
            monto_centimos: d.monto_centavos,
            moneda: d.moneda,
            motivo: d.motivo,
            solicitado_por: d.solicitado_por.valor(),
            solicitado_en: d.solicitado_en,
            contacto: d.contacto.map(Into::into),
            evento: d.evento.into(),
        }
    }
}

/// `{ reembolsos: [...] }`.
#[derive(Serialize)]
pub struct ListaDevoluciones {
    pub reembolsos: Vec<DevolucionRespuesta>,
}
