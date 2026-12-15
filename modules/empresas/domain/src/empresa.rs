//! La empresa y sus estados. Cambia solo por métodos con intención, nunca por setters (ARCH-08).

use crate::valores::{ErrorDato, Nombre, Ruc, Slug, ZonaHoraria};
use kernel::{EmpresaId, Version};
use time::OffsetDateTime;

/// Estado de una empresa. Suspender no borra nada: los datos quedan y se puede reactivar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

impl EstadoEmpresa {
    /// Nombre del estado tal como se guarda y se muestra.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Activa => "activa",
            Self::Suspendida => "suspendida",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "activa" => Ok(Self::Activa),
            "suspendida" => Ok(Self::Suspendida),
            _ => Err(ErrorDato {
                campo: "estado",
                motivo: "usa activa o suspendida".into(),
            }),
        }
    }
}

/// Lo necesario para crear una empresa, ya validado. Nace activa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaEmpresa {
    pub nombre: Nombre,
    pub slug: Slug,
    pub ruc: Option<Ruc>,
    pub zona_horaria: ZonaHoraria,
}

impl NuevaEmpresa {
    /// Valida todos los datos con sus tipos y devuelve el primer error; sin zona horaria usa la de Lima.
    pub fn validar(
        nombre: &str,
        slug: &str,
        ruc: Option<&str>,
        zona_horaria: Option<&str>,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            nombre: Nombre::nuevo(nombre)?,
            slug: Slug::nuevo(slug)?,
            ruc: ruc.map(Ruc::nuevo).transpose()?,
            zona_horaria: zona_horaria
                .map(ZonaHoraria::nueva)
                .transpose()?
                .unwrap_or_else(ZonaHoraria::por_defecto),
        })
    }
}

/// Lo que se puede editar de una empresa. El slug no está: es parte de la dirección y no cambia.
/// `ruc: Some(None)` quita el RUC; `None` lo deja como está.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CambiosEmpresa {
    pub nombre: Option<Nombre>,
    pub ruc: Option<Option<Ruc>>,
    pub zona_horaria: Option<ZonaHoraria>,
}

impl CambiosEmpresa {
    /// Valida solo lo que llega. Si no llega nada, es un error: un cambio vacío no tiene sentido.
    pub fn validar(
        nombre: Option<&str>,
        ruc: Option<Option<&str>>,
        zona_horaria: Option<&str>,
    ) -> Result<Self, ErrorDato> {
        let cambios = Self {
            nombre: nombre.map(Nombre::nuevo).transpose()?,
            ruc: ruc.map(|r| r.map(Ruc::nuevo).transpose()).transpose()?,
            zona_horaria: zona_horaria.map(ZonaHoraria::nueva).transpose()?,
        };
        if cambios == Self::default() {
            return Err(ErrorDato {
                campo: "cambios",
                motivo: "envía al menos nombre, ruc o zona_horaria".into(),
            });
        }
        Ok(cambios)
    }
}

/// Una empresa guardada. Solo se arma desde el almacén con [`Empresa::reconstruir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Empresa {
    id: EmpresaId,
    nombre: Nombre,
    slug: Slug,
    ruc: Option<Ruc>,
    zona_horaria: ZonaHoraria,
    estado: EstadoEmpresa,
    version: Version,
    creado_en: OffsetDateTime,
}

impl Empresa {
    /// Arma una empresa con datos que ya vienen validados del almacén.
    #[allow(clippy::too_many_arguments)]
    pub fn reconstruir(
        id: EmpresaId,
        nombre: Nombre,
        slug: Slug,
        ruc: Option<Ruc>,
        zona_horaria: ZonaHoraria,
        estado: EstadoEmpresa,
        version: Version,
        creado_en: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            nombre,
            slug,
            ruc,
            zona_horaria,
            estado,
            version,
            creado_en,
        }
    }

    /// El estado al que pasa si se pide `objetivo`, o `None` si ya está ahí: así suspender dos veces no hace nada.
    pub fn transicion_a(&self, objetivo: EstadoEmpresa) -> Option<EstadoEmpresa> {
        (self.estado != objetivo).then_some(objetivo)
    }

    pub fn id(&self) -> EmpresaId {
        self.id
    }
    pub fn nombre(&self) -> &Nombre {
        &self.nombre
    }
    pub fn slug(&self) -> &Slug {
        &self.slug
    }
    pub fn ruc(&self) -> Option<&Ruc> {
        self.ruc.as_ref()
    }
    pub fn zona_horaria(&self) -> &ZonaHoraria {
        &self.zona_horaria
    }
    pub fn estado(&self) -> EstadoEmpresa {
        self.estado
    }
    pub fn version(&self) -> Version {
        self.version
    }
    pub fn creado_en(&self) -> OffsetDateTime {
        self.creado_en
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nueva_empresa_sin_zona_horaria_usa_lima() {
        let n = NuevaEmpresa::validar("Renaser", "renaser", None, None).unwrap();
        assert_eq!(n.zona_horaria.como_texto(), "America/Lima");
        assert!(n.ruc.is_none());
    }

    #[test]
    fn nueva_empresa_devuelve_el_campo_que_falla() {
        assert_eq!(
            NuevaEmpresa::validar("Renaser", "Mal Slug", None, None)
                .unwrap_err()
                .campo,
            "slug"
        );
        assert_eq!(
            NuevaEmpresa::validar("Renaser", "renaser", Some("123"), None)
                .unwrap_err()
                .campo,
            "ruc"
        );
    }

    #[test]
    fn cambios_vacios_se_rechazan_y_ruc_nulo_lo_quita() {
        assert_eq!(
            CambiosEmpresa::validar(None, None, None).unwrap_err().campo,
            "cambios"
        );
        assert_eq!(
            CambiosEmpresa::validar(None, Some(None), None).unwrap().ruc,
            Some(None)
        );
    }

    #[test]
    fn suspender_una_suspendida_no_cambia_nada() {
        let e = Empresa::reconstruir(
            EmpresaId::desde(uuid::Uuid::nil()),
            Nombre::nuevo("Renaser").unwrap(),
            Slug::nuevo("renaser").unwrap(),
            None,
            ZonaHoraria::por_defecto(),
            EstadoEmpresa::Suspendida,
            Version(1),
            OffsetDateTime::UNIX_EPOCH,
        );
        assert_eq!(e.transicion_a(EstadoEmpresa::Suspendida), None);
        assert_eq!(e.transicion_a(EstadoEmpresa::Activa), Some(EstadoEmpresa::Activa));
    }

    #[test]
    fn estado_desconocido_es_dato_invalido() {
        assert!(EstadoEmpresa::desde_texto("borrada").is_err());
        assert_eq!(
            EstadoEmpresa::desde_texto("activa").unwrap(),
            EstadoEmpresa::Activa
        );
    }
}
