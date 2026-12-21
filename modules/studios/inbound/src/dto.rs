//! Lo que entra por HTTP en las rutas de Studios, separado de los tipos del caso de uso (ARCH-03). Los nombres de los campos
//! JSON son el contrato con el frontend. También los parámetros de las listas y el cursor opaco `<creado_en>_<id>`. Lo usan
//! `comandos` y `consultas`; lo que sale está en `vistas`.

use kernel::{Limite, MarcaId};
use serde::Deserialize;
use studios_application::ports::inbound::{DatosMaterialNuevo, DatosPedido, DatosPerfil};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

/// Cuerpo de `POST …/studios/producciones`. La clave idempotente no va aquí: viene de la cabecera (ver [`crate::comandos`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PedidoDto {
    marca_id: Uuid,
    modo: String,
    formato: String,
    orden: String,
    duracion_ms: u32,
    presupuesto_tokens: Option<u64>,
    material_ids: Vec<Uuid>,
}

impl PedidoDto {
    /// El pedido del caso de uso, con la clave que lo hace idempotente.
    pub fn a_datos(self, clave: String) -> DatosPedido {
        DatosPedido {
            marca: MarcaId::desde(self.marca_id),
            modo: self.modo,
            formato: self.formato,
            orden: self.orden,
            duracion_ms: self.duracion_ms,
            presupuesto_tokens: self.presupuesto_tokens,
            materiales: self.material_ids,
            clave,
        }
    }
}

/// Cuerpo de `POST …/aprobar`: la versión que la persona vio.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AprobarDto {
    pub version: i32,
}

/// Cuerpo de `POST …/devolver`: la versión que vio y la nota de lo que hay que corregir.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevolverDto {
    pub version: i32,
    pub nota: String,
}

/// Cuerpo de `POST …/studios/materiales`: la ruta es relativa a la carpeta de entrada.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialDto {
    marca_id: Uuid,
    ruta: String,
    con_permiso_uso: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    permiso_vence_en: Option<OffsetDateTime>,
}

impl From<MaterialDto> for DatosMaterialNuevo {
    fn from(d: MaterialDto) -> Self {
        Self {
            marca: MarcaId::desde(d.marca_id),
            ruta: d.ruta,
            con_permiso_uso: d.con_permiso_uso,
            permiso_vence_en: d.permiso_vence_en,
        }
    }
}

/// Cuerpo de `PUT …/marcas/{marca_id}/perfil`: los seis campos y la versión leída (0 si la marca no tenía perfil).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerfilDto {
    #[serde(default)]
    publico: String,
    #[serde(default)]
    voz: String,
    #[serde(default)]
    paleta: String,
    #[serde(default)]
    tipografia: String,
    #[serde(default)]
    ofertas: String,
    #[serde(default)]
    referencias: String,
    #[serde(default)]
    version: i32,
}

impl From<PerfilDto> for DatosPerfil {
    fn from(d: PerfilDto) -> Self {
        Self {
            publico: d.publico,
            voz: d.voz,
            paleta: d.paleta,
            tipografia: d.tipografia,
            ofertas: d.ofertas,
            referencias: d.referencias,
            version: d.version,
        }
    }
}

/// Parámetros de `GET …/producciones` y `GET …/materiales`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FiltroDto {
    estado: Option<String>,
    despues: Option<String>,
    limite: Option<u16>,
}

impl FiltroDto {
    /// El estado pedido, tal como vino (lo valida el caso de uso).
    pub fn estado(&self) -> Option<&str> {
        self.estado.as_deref()
    }

    /// El cursor de la página anterior como hora e id; `None` si no vino. Mal escrito devuelve `Err` con el motivo.
    pub fn despues(&self) -> Result<Option<(OffsetDateTime, Uuid)>, String> {
        self.despues.as_deref().map(cursor_de_texto).transpose()
    }

    /// El tamaño de página, acotado por [`Limite`].
    pub fn limite(&self) -> Limite {
        Limite::desde(self.limite)
    }
}

/// El cursor como texto: la hora (RFC 3339, en UTC) y el id, unidos con `_`.
pub fn cursor_a_texto(creado_en: OffsetDateTime, id: Uuid) -> String {
    let hora = creado_en
        .to_offset(UtcOffset::UTC)
        .format(&Rfc3339)
        .unwrap_or_default();
    format!("{hora}_{id}")
}

/// Lee un cursor de [`cursor_a_texto`]; cualquier otra forma es un error con el motivo en español.
pub fn cursor_de_texto(texto: &str) -> Result<(OffsetDateTime, Uuid), String> {
    let malo = || "no es un cursor válido: usa el `siguiente` de la respuesta anterior".to_owned();
    let (hora, id) = texto.rsplit_once('_').ok_or_else(malo)?;
    let creado_en = OffsetDateTime::parse(hora, &Rfc3339).map_err(|_| malo())?;
    Ok((creado_en, Uuid::parse_str(id).map_err(|_| malo())?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    #[test]
    fn el_cursor_va_y_vuelve_igual() {
        let (t, id) = (OffsetDateTime::UNIX_EPOCH, Uuid::from_u128(7));
        assert_eq!(cursor_de_texto(&cursor_a_texto(t, id)).unwrap(), (t, id));
    }

    #[test]
    fn un_cursor_mal_escrito_se_rechaza() {
        for malo in [
            "",
            "x",
            "2026-01-01T00:00:00Z",
            "no-hora_no-id",
            "2026-01-01T00:00:00Z_123",
        ] {
            assert!(cursor_de_texto(malo).is_err(), "{malo:?}");
        }
    }
}
