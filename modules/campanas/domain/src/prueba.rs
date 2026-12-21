//! La marca de prueba del paso 6 (R9 y R10): opaca, ligada a una campaña y de 24 horas, firmada con HMAC-SHA-256 (`hmac`,
//! `sha2`; nada de criptografía a mano) y comparada en tiempo constante (`Mac::verify_slice`). No se guarda: se calcula. La clave
//! y la hora llegan como datos (ARCH-05).

use hmac::{Hmac, KeyInit, Mac};
use kernel::{CampanaId, EmpresaId, UsuarioId};
use sha2::Sha256;
use uuid::Uuid;

/// Cuánto vive una marca, en segundos.
pub const VIDA_SEGUNDOS: i64 = 24 * 60 * 60;
const LARGO_DATOS: usize = 16 + 16 + 16 + 8;
const LARGO_FIRMA: usize = 32;

/// Por qué una marca no vale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarcaInvalida {
    /// No tiene la forma (largo o hexadecimal) o la firma no coincide.
    Firma,
    /// Pasaron sus 24 horas.
    Vencida,
}

/// HMAC-SHA-256 de `datos` con `clave`. `None` no ocurre en la práctica: HMAC acepta claves de cualquier largo
/// (`hmac::block_api::HmacCore::new_from_slice`).
fn mac(clave: &[u8], datos: &[u8]) -> Option<Hmac<Sha256>> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(clave).ok()?;
    m.update(datos);
    Some(m)
}

/// Firma una marca para la campaña que vence en `vence_unix` (segundos): hexadecimal de empresa, campaña, solicitante, vencimiento y firma.
pub fn firmar_marca(
    clave: &[u8],
    empresa: EmpresaId,
    campana: CampanaId,
    solicitante: UsuarioId,
    vence_unix: i64,
) -> Option<String> {
    let mut datos = Vec::with_capacity(LARGO_DATOS);
    datos.extend_from_slice(empresa.valor().as_bytes());
    datos.extend_from_slice(campana.valor().as_bytes());
    datos.extend_from_slice(solicitante.valor().as_bytes());
    datos.extend_from_slice(&vence_unix.to_be_bytes());
    let firma = mac(clave, &datos)?.finalize().into_bytes();
    datos.extend_from_slice(&firma);
    Some(hex::encode(datos))
}

/// Verifica la marca: forma, firma (en tiempo constante) y vigencia a la hora `ahora_unix`. Identifica la campaña y a quien la solicitó.
pub fn verificar_marca(
    clave: &[u8],
    marca: &str,
    ahora_unix: i64,
) -> Result<(EmpresaId, CampanaId, UsuarioId), MarcaInvalida> {
    validar(clave, marca, ahora_unix).map(|(e, c, u, _)| (e, c, u))
}

/// También devuelve el vencimiento para no prolongar la marca al autorizar archivos dependientes.
fn validar(
    clave: &[u8],
    marca: &str,
    ahora_unix: i64,
) -> Result<(EmpresaId, CampanaId, UsuarioId, i64), MarcaInvalida> {
    if marca.len() != (LARGO_DATOS + LARGO_FIRMA) * 2 {
        return Err(MarcaInvalida::Firma);
    }
    let bytes = hex::decode(marca).map_err(|_| MarcaInvalida::Firma)?;
    let (datos, firma) = bytes.split_at(LARGO_DATOS);
    mac(clave, datos)
        .ok_or(MarcaInvalida::Firma)?
        .verify_slice(firma)
        .map_err(|_| MarcaInvalida::Firma)?;
    let uuid = |r: &[u8]| Uuid::from_slice(r).map_err(|_| MarcaInvalida::Firma);
    let empresa = EmpresaId::desde(uuid(&datos[..16])?);
    let campana = CampanaId::desde(uuid(&datos[16..32])?);
    let solicitante = UsuarioId::desde(uuid(&datos[32..48])?);
    let mut vence = [0u8; 8];
    vence.copy_from_slice(&datos[48..56]);
    if i64::from_be_bytes(vence) < ahora_unix {
        return Err(MarcaInvalida::Vencida);
    }
    Ok((empresa, campana, solicitante, i64::from_be_bytes(vence)))
}

/// Las dependencias de la página tienen permiso solo para el mismo archivo aprobado y su ubicación.
#[derive(Clone, Copy)]
pub struct AmbitoDePrueba<'a> {
    pub empresa: EmpresaId,
    pub campana: CampanaId,
    pub archivo: Uuid,
    pub dominio: &'a str,
    pub ruta: &'a str,
}

impl<'a> AmbitoDePrueba<'a> {
    /// En la ruta por código no hay asignación por host. El permiso firmado lleva su propio ámbito.
    pub fn por_codigo(&self, clave: &[u8], marca: &str, ahora: i64) -> Option<(String, i64)> {
        let (permiso, vida) = self.autorizar(clave, marca, ahora)?;
        let ubicacion = [
            self.empresa.valor().into_bytes(),
            self.campana.valor().into_bytes(),
            self.archivo.into_bytes(),
        ]
        .concat();
        Some((format!("{}.{}", hex::encode(ubicacion), permiso), vida))
    }

    /// Se comprueba la firma antes de aceptar identificadores del navegador o abrir una transacción.
    pub fn de_codigo(
        clave: &[u8],
        permiso: &str,
        dominio: &'a str,
        ruta: &'a str,
        ahora: i64,
    ) -> Option<Self> {
        let (datos, firma) = permiso.split_once('.')?;
        if datos.len() != 96 {
            return None;
        }
        let ids = hex::decode(datos).ok()?;
        let ambito = Self {
            empresa: EmpresaId::desde(Uuid::from_slice(&ids[..16]).ok()?),
            campana: CampanaId::desde(Uuid::from_slice(&ids[16..32]).ok()?),
            archivo: Uuid::from_slice(&ids[32..]).ok()?,
            dominio,
            ruta,
        };
        ambito.permite(clave, firma, ahora).then_some(ambito)
    }

    /// El prefijo y el contexto distinguen este permiso de la marca de inscripción.
    fn firma(&self, clave: &[u8], vence: i64) -> Option<Hmac<Sha256>> {
        let mut m = mac(clave, b"activos-de-ensayo/")?;
        m.update(self.empresa.valor().as_bytes());
        m.update(self.campana.valor().as_bytes());
        m.update(self.archivo.as_bytes());
        m.update(self.dominio.as_bytes());
        m.update(self.ruta.as_bytes());
        m.update(&vence.to_be_bytes());
        Some(m)
    }

    /// Autoriza las descargas durante cinco minutos como máximo, nunca más que el enlace original.
    pub fn autorizar(&self, clave: &[u8], marca: &str, ahora: i64) -> Option<(String, i64)> {
        let (empresa, campana, _, vence) = validar(clave, marca, ahora).ok()?;
        if empresa != self.empresa || campana != self.campana || vence <= ahora {
            return None;
        }
        let vence = vence.min(ahora.saturating_add(300));
        let firma = self.firma(clave, vence)?.finalize().into_bytes();
        Some((format!("{vence}.{}", hex::encode(firma)), vence - ahora))
    }

    /// Solo admite la firma del contexto actual y la compara con el verificador de HMAC.
    pub fn permite(&self, clave: &[u8], permiso: &str, ahora: i64) -> bool {
        let Some((vence, firma)) = permiso.split_once('.') else {
            return false;
        };
        let Ok(vence) = vence.parse::<i64>() else {
            return false;
        };
        if vence <= ahora || firma.len() != 2 * LARGO_FIRMA {
            return false;
        }
        let (Ok(firma), Some(mac)) = (hex::decode(firma), self.firma(clave, vence)) else {
            return false;
        };
        mac.verify_slice(&firma).is_ok()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una cookie copiada a otro host o tras una aprobación pierde todo valor.
    #[test]
    fn permiso_de_activos_limitado_al_sitio_y_su_version() {
        // Seguridad: el permiso de ensayo no sirve para otra versión ni como marca de registro.
        let a = AmbitoDePrueba {
            empresa: EmpresaId::desde(Uuid::now_v7()),
            campana: CampanaId::desde(Uuid::now_v7()),
            archivo: Uuid::now_v7(),
            dominio: "taller.localhost",
            ruta: "/lima/",
        };
        let clave = b"ensayo";
        let u = UsuarioId::desde(Uuid::now_v7());
        let marca = firmar_marca(clave, a.empresa, a.campana, u, 1100).unwrap();
        let (permiso, vida) = a.autorizar(clave, &marca, 1000).unwrap();
        assert_eq!(vida, 100);
        let (codigo, _) = a.por_codigo(clave, &marca, 1000).unwrap();
        let leer = |host, ruta, ahora| AmbitoDePrueba::de_codigo(clave, &codigo, host, ruta, ahora);
        assert_eq!(leer(a.dominio, a.ruta, 1099).unwrap().archivo, a.archivo);
        assert!(leer("otro.localhost", a.ruta, 1099).is_none());
        assert!(leer(a.dominio, "/l/xxxx/", 1099).is_none());
        assert!(leer(a.dominio, a.ruta, 1100).is_none());
        assert!(AmbitoDePrueba::de_codigo(clave, &permiso, a.dominio, a.ruta, 1000).is_none());
        assert!(a.permite(clave, &permiso, 1099));
        assert!(!a.permite(clave, &permiso, 1100));
        assert!(!a.permite(clave, &marca, 1000));
        assert!(verificar_marca(clave, &permiso, 1000).is_err());
        for otro in [
            AmbitoDePrueba {
                dominio: "otro.localhost",
                ..a
            },
            AmbitoDePrueba { ruta: "/", ..a },
            AmbitoDePrueba {
                empresa: EmpresaId::desde(Uuid::now_v7()),
                ..a
            },
            AmbitoDePrueba {
                campana: CampanaId::desde(Uuid::now_v7()),
                ..a
            },
            AmbitoDePrueba {
                archivo: Uuid::now_v7(),
                ..a
            },
        ] {
            assert!(!otro.permite(clave, &permiso, 1000));
        }
    }

    #[test]
    fn la_marca_vale_24_horas_y_solo_con_su_clave() {
        // Aceptación: 024-A6
        // Aceptación: 024-A7
        let (e, c) = (EmpresaId::desde(Uuid::now_v7()), CampanaId::desde(Uuid::now_v7()));
        let u = UsuarioId::desde(Uuid::now_v7());
        let m = firmar_marca(b"clave", e, c, u, 1_000 + VIDA_SEGUNDOS).unwrap();
        assert_eq!(verificar_marca(b"clave", &m, 1_000), Ok((e, c, u)));
        assert_eq!(
            verificar_marca(b"clave", &m, 1_001 + VIDA_SEGUNDOS),
            Err(MarcaInvalida::Vencida)
        );
        assert_eq!(verificar_marca(b"otra", &m, 1_000), Err(MarcaInvalida::Firma));
        let mut cambiada = m.clone().into_bytes();
        cambiada[64] = if cambiada[64] == b'0' { b'1' } else { b'0' };
        assert_eq!(
            verificar_marca(b"clave", &String::from_utf8(cambiada).unwrap(), 1_000),
            Err(MarcaInvalida::Firma)
        );
        for mala in ["", "zz", &"0".repeat(m.len()), &m[..m.len() - 2]] {
            assert_eq!(
                verificar_marca(b"clave", mala, 1_000),
                Err(MarcaInvalida::Firma),
                "{mala}"
            );
        }
    }
}
