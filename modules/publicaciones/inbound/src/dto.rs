//! Lo que entra y sale por HTTP en las rutas de publicaciones, separado de los tipos del caso de uso (ARCH-03). Los
//! nombres de los campos JSON son el contrato con el frontend. El cursor de las listas viaja como un texto opaco
//! `<creado_en>_<id>` que este archivo arma y lee ([`cursor_a_texto`] y [`cursor_de_texto`]).

use kernel::{Limite, MarcaId, Pagina};
use publicaciones_application::ports::inbound::DatosPedido;
use publicaciones_application::ports::outbound::{
    AvisoDePublicacion, CursorPublicaciones, LaminaVista, MotivoFallo, PedidoVista, PublicacionId,
    PublicacionVista, ResumenPublicacion,
};
use publicaciones_application::use_cases::DatosEvento;
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

/// Los datos de un evento del flyer, tal como los escribe el equipo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventoDto {
    titulo: String,
    fecha: Option<String>,
    hora: Option<String>,
    lugar: Option<String>,
    precio: Option<String>,
    ponente: Option<String>,
    inscripcion: Option<String>,
    tipo: Option<String>,
    descripcion: Option<String>,
}

impl From<EventoDto> for DatosEvento {
    fn from(d: EventoDto) -> Self {
        Self {
            titulo: d.titulo,
            fecha: d.fecha,
            hora: d.hora,
            lugar: d.lugar,
            precio: d.precio,
            ponente: d.ponente,
            inscripcion: d.inscripcion,
            tipo: d.tipo,
            descripcion: d.descripcion,
        }
    }
}

/// Cuerpo de `POST /v1/empresas/{empresa_id}/publicaciones/pedidos`. El id del pedido no va aquí: viene de la cabecera
/// `x-request-id` (ver [`crate::comandos`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoDto {
    marca: Uuid,
    formato: String,
    plataforma: Option<String>,
    /// En el flyer puede faltar: se usa el título del evento.
    #[serde(default)]
    tema: String,
    brief: Option<String>,
    laminas: Option<u8>,
    evento: Option<EventoDto>,
}

impl PedidoDto {
    /// El pedido del caso de uso, con el id que identifica el pedido (la cabecera de idempotencia).
    pub fn a_datos(self, id_pedido: String) -> DatosPedido {
        DatosPedido {
            marca: MarcaId::desde(self.marca),
            formato: self.formato,
            plataforma: self.plataforma,
            tema: self.tema,
            brief: self.brief,
            laminas: self.laminas,
            evento: self.evento.map(Into::into),
            id_pedido,
        }
    }
}

/// La respuesta de aceptar un pedido: el id del trabajo que producirá la publicación.
#[derive(Serialize)]
pub struct PedidoAceptadoDto {
    pub trabajo: Uuid,
}

/// Cómo va un pedido, en la respuesta de `GET …/publicaciones/pedidos/{trabajo_id}`. Cada dato viene solo en el estado que le
/// toca: `vuelve_en` esperando cupo, `publicacion` terminado y `motivo` fallido.
#[derive(Serialize)]
pub struct PedidoEstadoDto {
    trabajo: Uuid,
    estado: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    vuelve_en: Option<OffsetDateTime>,
    publicacion: Option<Uuid>,
    motivo: Option<&'static str>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

/// El código del motivo, igual al que guarda la cola de IA.
const fn motivo_a_texto(m: MotivoFallo) -> &'static str {
    match m {
        MotivoFallo::SinSesion => "sin_sesion",
        MotivoFallo::SesionVencida => "sesion_vencida",
        MotivoFallo::LimitePlan => "limite_plan",
        MotivoFallo::ModeloNoDisponible => "modelo_no_disponible",
        MotivoFallo::Tiempo => "tiempo",
        MotivoFallo::Otro => "otro",
    }
}

impl From<PedidoVista> for PedidoEstadoDto {
    fn from(p: PedidoVista) -> Self {
        Self {
            trabajo: p.trabajo,
            estado: p.estado.como_texto(),
            vuelve_en: p.vuelve_en,
            publicacion: p.publicacion,
            motivo: p.motivo.map(motivo_a_texto),
            creado_en: p.creado_en,
        }
    }
}

/// Parámetros de `GET …/publicaciones`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroPublicacionesDto {
    estado: Option<String>,
    despues: Option<String>,
    limite: Option<u16>,
}

impl FiltroPublicacionesDto {
    /// El estado pedido, tal como vino (lo valida el caso de uso).
    pub fn estado(&self) -> Option<&str> {
        self.estado.as_deref()
    }

    /// El cursor de la página anterior; `None` si no vino. Un cursor mal escrito devuelve `Err` con el motivo.
    pub fn despues(&self) -> Result<Option<CursorPublicaciones>, String> {
        self.despues.as_deref().map(cursor_de_texto).transpose()
    }

    /// El tamaño de página, acotado por [`Limite`].
    pub fn limite(&self) -> Limite {
        Limite::desde(self.limite)
    }
}

/// El cursor como texto: la hora (RFC 3339, en UTC) y el id, unidos con `_`.
pub fn cursor_a_texto(c: CursorPublicaciones) -> String {
    let hora = c
        .creado_en
        .to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .unwrap_or_default();
    format!("{hora}_{}", c.id.valor())
}

/// Lee un cursor de [`cursor_a_texto`]; cualquier otra forma es un error con el motivo en español.
pub fn cursor_de_texto(texto: &str) -> Result<CursorPublicaciones, String> {
    let malo = || "no es un cursor válido: usa el `siguiente` de la respuesta anterior".to_owned();
    let (hora, id) = texto.rsplit_once('_').ok_or_else(malo)?;
    let creado_en = OffsetDateTime::parse(hora, &Rfc3339).map_err(|_| malo())?;
    let id = Uuid::parse_str(id).map_err(|_| malo())?;
    Ok(CursorPublicaciones {
        creado_en,
        id: PublicacionId::desde(id),
    })
}

/// Una lámina en la respuesta.
#[derive(Serialize)]
pub struct LaminaDto {
    orden: u16,
    titulo: Option<String>,
    archivo: Option<Uuid>,
}

impl From<LaminaVista> for LaminaDto {
    fn from(l: LaminaVista) -> Self {
        Self {
            orden: l.orden,
            titulo: l.titulo,
            archivo: l.archivo,
        }
    }
}

/// Un aviso para quien aprueba.
#[derive(Serialize)]
pub struct AvisoDto {
    codigo: String,
    mensaje: String,
    lamina: Option<u16>,
}

impl From<AvisoDePublicacion> for AvisoDto {
    fn from(a: AvisoDePublicacion) -> Self {
        Self {
            codigo: a.codigo,
            mensaje: a.mensaje,
            lamina: a.lamina,
        }
    }
}

/// Una publicación completa en la respuesta.
#[derive(Serialize)]
pub struct PublicacionDto {
    id: Uuid,
    marca: Uuid,
    autor: Uuid,
    campana: Option<Uuid>,
    formato: String,
    origen: String,
    proporcion: &'static str,
    titulo: String,
    texto: String,
    estado: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
    laminas: Vec<LaminaDto>,
    hashtags: Vec<String>,
    avisos: Vec<AvisoDto>,
}

impl From<PublicacionVista> for PublicacionDto {
    fn from(v: PublicacionVista) -> Self {
        Self {
            id: v.id.valor(),
            marca: v.marca.valor(),
            autor: v.autor,
            campana: v.campana,
            formato: v.formato,
            origen: v.origen,
            proporcion: v.proporcion.como_texto(),
            titulo: v.titulo,
            texto: v.texto,
            estado: v.estado.como_texto(),
            creado_en: v.creado_en,
            laminas: v.laminas.into_iter().map(Into::into).collect(),
            hashtags: v.hashtags,
            avisos: v.avisos.into_iter().map(Into::into).collect(),
        }
    }
}

/// Una fila de la lista.
#[derive(Serialize)]
pub struct ResumenDto {
    id: Uuid,
    marca: Uuid,
    formato: String,
    titulo: String,
    estado: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
    laminas: u16,
    portada: Option<Uuid>,
}

impl From<ResumenPublicacion> for ResumenDto {
    fn from(r: ResumenPublicacion) -> Self {
        Self {
            id: r.id.valor(),
            marca: r.marca.valor(),
            formato: r.formato,
            titulo: r.titulo,
            estado: r.estado.como_texto(),
            creado_en: r.creado_en,
            laminas: r.laminas,
            portada: r.portada,
        }
    }
}

/// Una página de la lista y el cursor de la siguiente.
#[derive(Serialize)]
pub struct PaginaDto {
    datos: Vec<ResumenDto>,
    siguiente: Option<String>,
}

impl From<Pagina<ResumenPublicacion, CursorPublicaciones>> for PaginaDto {
    fn from(p: Pagina<ResumenPublicacion, CursorPublicaciones>) -> Self {
        Self {
            datos: p.datos.into_iter().map(Into::into).collect(),
            siguiente: p.siguiente.map(cursor_a_texto),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    #[test]
    fn el_cursor_va_y_vuelve_igual() {
        let c = CursorPublicaciones {
            creado_en: OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_123_456_000).unwrap(),
            id: PublicacionId::desde(Uuid::from_u128(7)),
        };
        assert_eq!(cursor_de_texto(&cursor_a_texto(c)).unwrap(), c);
    }

    #[test]
    fn un_cursor_con_otra_hora_se_normaliza_a_utc() {
        let c = CursorPublicaciones {
            creado_en: OffsetDateTime::UNIX_EPOCH.to_offset(UtcOffset::from_hms(-5, 0, 0).unwrap()),
            id: PublicacionId::desde(Uuid::from_u128(7)),
        };
        let texto = cursor_a_texto(c);
        assert!(texto.starts_with("1970-01-01T00:00:00Z_"), "{texto}");
        assert_eq!(cursor_de_texto(&texto).unwrap().creado_en, c.creado_en);
    }

    #[test]
    fn un_cursor_mal_escrito_se_rechaza() {
        for malo in [
            "",
            "x",
            "_",
            "2026-12-15T10:00:00Z",
            "no-hora_00000000-0000-0000-0000-000000000007",
            "2026-12-15T10:00:00Z_no-uuid",
        ] {
            assert!(cursor_de_texto(malo).is_err(), "{malo:?}");
        }
    }

    #[test]
    fn el_estado_de_un_pedido_sale_con_cada_dato_en_su_estado() {
        use publicaciones_application::ports::outbound::EstadoDePedido;
        let base = |estado, vuelve_en, publicacion, motivo| PedidoVista {
            trabajo: Uuid::from_u128(5),
            marca: kernel::MarcaId::desde(Uuid::from_u128(7)),
            estado,
            vuelve_en,
            publicacion,
            motivo,
            creado_en: OffsetDateTime::UNIX_EPOCH,
        };
        let espera = serde_json::to_value(PedidoEstadoDto::from(base(
            EstadoDePedido::EsperaCupo,
            Some(OffsetDateTime::UNIX_EPOCH + time::Duration::hours(2)),
            None,
            None,
        )))
        .unwrap();
        assert_eq!(espera["estado"], "espera_cupo");
        assert_eq!(espera["vuelve_en"], "1970-01-01T02:00:00Z");
        assert!(espera["publicacion"].is_null() && espera["motivo"].is_null());
        let hecho = serde_json::to_value(PedidoEstadoDto::from(base(
            EstadoDePedido::Terminado,
            None,
            Some(Uuid::from_u128(9)),
            None,
        )))
        .unwrap();
        assert_eq!(hecho["publicacion"], "00000000-0000-0000-0000-000000000009");
        assert!(hecho["vuelve_en"].is_null());
        let roto = serde_json::to_value(PedidoEstadoDto::from(base(
            EstadoDePedido::Fallido,
            None,
            None,
            Some(MotivoFallo::LimitePlan),
        )))
        .unwrap();
        assert_eq!(
            (roto["estado"].as_str(), roto["motivo"].as_str()),
            (Some("fallido"), Some("limite_plan"))
        );
    }

    // Seguridad (019): la respuesta de un pedido nunca lleva la entrada del trabajo ni la marca que salió de ella.
    // Aceptación: 019-R2
    #[test]
    fn la_respuesta_de_un_pedido_no_lleva_ni_la_entrada_ni_la_marca() {
        use publicaciones_application::ports::outbound::EstadoDePedido;
        let v = serde_json::to_value(PedidoEstadoDto::from(PedidoVista {
            trabajo: Uuid::from_u128(5),
            marca: kernel::MarcaId::desde(Uuid::from_u128(7)),
            estado: EstadoDePedido::EnCola,
            vuelve_en: None,
            publicacion: None,
            motivo: None,
            creado_en: OffsetDateTime::UNIX_EPOCH,
        }))
        .unwrap();
        let mut claves: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        claves.sort_unstable();
        assert_eq!(
            claves,
            [
                "creado_en",
                "estado",
                "motivo",
                "publicacion",
                "trabajo",
                "vuelve_en"
            ]
        );
        assert!(!v.to_string().contains("00000000-0000-0000-0000-000000000007"));
    }

    #[test]
    fn el_pedido_no_acepta_campos_desconocidos_y_el_tema_es_opcional() {
        let ok: PedidoDto = serde_json::from_str(
            r#"{"marca":"00000000-0000-0000-0000-000000000001","formato":"flyer","evento":{"titulo":"Taller"}}"#,
        )
        .unwrap();
        let datos = ok.a_datos("id-1".into());
        assert_eq!(
            (datos.tema.as_str(), datos.plataforma, datos.id_pedido.as_str()),
            ("", None, "id-1")
        );
        for malo in [
            r#"{"marca":"00000000-0000-0000-0000-000000000001","formato":"post","tema":"x","extra":1}"#,
            r#"{"marca":"00000000-0000-0000-0000-000000000001","formato":"flyer","evento":{"titulo":"x","raro":1}}"#,
            r#"{"formato":"post","tema":"x"}"#,
        ] {
            assert!(serde_json::from_str::<PedidoDto>(malo).is_err(), "{malo}");
        }
    }
}
