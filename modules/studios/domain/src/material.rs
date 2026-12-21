//! El material de video que ya está en la carpeta de entrada: su ruta relativa, su huella y su permiso de uso (041-R4, 041-R5).
//! La hora llega de fuera (ARCH-05). Lo usan el registro de material y el procesador del trabajador.

use crate::produccion::ErrorProduccion;
use kernel::{EmpresaId, MarcaId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Largo máximo de una ruta relativa.
pub const MAX_RUTA: usize = 400;

/// Una ruta dentro de la carpeta de entrada: relativa, sin `..` ni partes vacías, sin controles. Un enlace simbólico que salga
/// de la carpeta lo detecta el adaptador que toca el disco; aquí solo lo que se ve en el texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RutaRelativa(String);

impl RutaRelativa {
    /// Valida el texto: rechaza rutas absolutas, `..`, `\`, partes vacías y caracteres de control.
    pub fn nueva(texto: &str) -> Result<Self, ErrorProduccion> {
        let t = texto.trim();
        let mala = t.is_empty()
            || t.chars().count() > MAX_RUTA
            || t.starts_with('/')
            || t.contains('\\')
            || t.contains(':')
            || t.chars().any(char::is_control)
            || t.split('/').any(|p| p.is_empty() || p == ".." || p == ".");
        if mala {
            return Err(ErrorProduccion::Dato {
                campo: "ruta",
                motivo: "debe ser relativa a la carpeta de entrada y no salir de ella".into(),
            });
        }
        Ok(Self(t.to_owned()))
    }

    /// El texto de la ruta, con `/` entre partes.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Un material registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    id: Uuid,
    empresa: EmpresaId,
    marca: MarcaId,
    ruta: RutaRelativa,
    huella: String,
    duracion_ms: u32,
    con_permiso_uso: bool,
    permiso_vence_en: Option<OffsetDateTime>,
    registrado_por: Uuid,
}

/// Lo necesario para registrar un material o restaurarlo desde la base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosMaterial {
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub ruta: RutaRelativa,
    /// SHA-256 en hexadecimal, 64 caracteres.
    pub huella: String,
    pub duracion_ms: u32,
    pub con_permiso_uso: bool,
    pub permiso_vence_en: Option<OffsetDateTime>,
    pub registrado_por: Uuid,
}

impl Material {
    /// Crea el material si la huella es un SHA-256 hexadecimal y la duración es mayor que cero.
    pub fn nuevo(d: DatosMaterial) -> Result<Self, ErrorProduccion> {
        if d.huella.len() != 64 || !d.huella.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ErrorProduccion::Dato {
                campo: "huella",
                motivo: "debe ser un SHA-256 en hexadecimal".into(),
            });
        }
        if d.duracion_ms == 0 {
            return Err(ErrorProduccion::Dato {
                campo: "duracion_ms",
                motivo: "el video no tiene duración".into(),
            });
        }
        Ok(Self::restaurar(DatosMaterial {
            huella: d.huella.to_ascii_lowercase(),
            ..d
        }))
    }

    /// Reconstruye un material guardado, sin revalidar. Solo para repositorios.
    pub fn restaurar(d: DatosMaterial) -> Self {
        Self {
            id: d.id,
            empresa: d.empresa,
            marca: d.marca,
            ruta: d.ruta,
            huella: d.huella,
            duracion_ms: d.duracion_ms,
            con_permiso_uso: d.con_permiso_uso,
            permiso_vence_en: d.permiso_vence_en,
            registrado_por: d.registrado_por,
        }
    }

    /// ¿Se puede usar ahora? Con permiso y sin vencer: nunca antes de enviarlo a la IA ni de montarlo (041-R5).
    pub fn uso_vigente(&self, ahora: OffsetDateTime) -> bool {
        self.con_permiso_uso && self.permiso_vence_en.is_none_or(|v| ahora < v)
    }

    /// El id del material.
    pub fn id(&self) -> Uuid {
        self.id
    }
    /// La empresa dueña del material.
    pub fn empresa(&self) -> EmpresaId {
        self.empresa
    }
    /// La marca a la que pertenece el material: solo se usa en producciones de esa marca.
    pub fn marca(&self) -> MarcaId {
        self.marca
    }
    /// La ruta relativa a la carpeta de entrada de la empresa.
    pub fn ruta(&self) -> &RutaRelativa {
        &self.ruta
    }
    /// La huella SHA-256 del archivo, en minúsculas.
    pub fn huella(&self) -> &str {
        &self.huella
    }
    /// La duración del video, en milisegundos.
    pub fn duracion_ms(&self) -> u32 {
        self.duracion_ms
    }
    /// Si tiene permiso de uso (sin vencer, ver `uso_vigente`).
    pub fn con_permiso_uso(&self) -> bool {
        self.con_permiso_uso
    }
    /// Cuándo vence el permiso de uso, si vence.
    pub fn permiso_vence_en(&self) -> Option<OffsetDateTime> {
        self.permiso_vence_en
    }
    /// La persona que lo registró.
    pub fn registrado_por(&self) -> Uuid {
        self.registrado_por
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un material con permiso y vencimiento a elección.
    fn material(permiso: bool, vence: Option<OffsetDateTime>) -> Material {
        Material::nuevo(DatosMaterial {
            id: Uuid::from_u128(1),
            empresa: EmpresaId::desde(Uuid::from_u128(2)),
            marca: MarcaId::desde(Uuid::from_u128(3)),
            ruta: RutaRelativa::nueva("cursos/uno.mp4").unwrap(),
            huella: "a".repeat(64),
            duracion_ms: 10_000,
            con_permiso_uso: permiso,
            permiso_vence_en: vence,
            registrado_por: Uuid::from_u128(4),
        })
        .unwrap()
    }

    #[test]
    fn las_rutas_que_salen_de_la_carpeta_se_rechazan() {
        for mala in [
            "/etc/passwd",
            "../fuera.mp4",
            "a/../../b.mp4",
            "a//b.mp4",
            "a\\b.mp4",
            "C:/x.mp4",
            "",
            "./a.mp4",
        ] {
            assert!(RutaRelativa::nueva(mala).is_err(), "{mala}");
        }
        assert_eq!(
            RutaRelativa::nueva("cursos/uno.mp4").unwrap().como_texto(),
            "cursos/uno.mp4"
        );
    }

    #[test]
    fn el_permiso_de_uso_exige_permiso_y_que_no_haya_vencido() {
        let ahora = OffsetDateTime::UNIX_EPOCH + time::Duration::days(10);
        assert!(!material(false, None).uso_vigente(ahora));
        assert!(material(true, None).uso_vigente(ahora));
        assert!(material(true, Some(ahora + time::Duration::days(1))).uso_vigente(ahora));
        assert!(
            !material(true, Some(ahora)).uso_vigente(ahora),
            "vence en el instante exacto"
        );
        assert!(!material(true, Some(ahora - time::Duration::days(1))).uso_vigente(ahora));
    }

    #[test]
    fn una_huella_que_no_es_sha256_no_crea_el_material() {
        let mut d = DatosMaterial {
            id: Uuid::from_u128(1),
            empresa: EmpresaId::desde(Uuid::from_u128(2)),
            marca: MarcaId::desde(Uuid::from_u128(3)),
            ruta: RutaRelativa::nueva("a.mp4").unwrap(),
            huella: "xyz".into(),
            duracion_ms: 1,
            con_permiso_uso: true,
            permiso_vence_en: None,
            registrado_por: Uuid::from_u128(4),
        };
        assert!(Material::nuevo(d.clone()).is_err());
        d.huella = "g".repeat(64);
        assert!(Material::nuevo(d).is_err());
    }
}
