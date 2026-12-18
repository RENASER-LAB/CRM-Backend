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
    Ok((empresa, campana, solicitante))
}

#[cfg(test)]
mod pruebas {
    use super::*;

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
