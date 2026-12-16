//! La oportunidad: el interés de un contacto en una marca. Aquí se arma lo que se guarda al crearla (con su cadencia) y el
//! cambio de etapa; el resto (versión, historial, filas) lo hace el adaptador de salida en una transacción.

use crate::cadencia::{TareaNueva, cadencia_de};
use crate::valores::{ErrorDato, Etapa, MotivoPerdida, Origen};
use kernel::{ContactoId, MarcaId, OportunidadId, UsuarioId, Version};
use time::OffsetDateTime;

/// Una oportunidad por crear: siempre nace en `nuevo`, sin atender y con sus cuatro tareas de cadencia, que vencen el ingreso
/// más 0, 1, 3 y 7 días (018-R3 y 018-R4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaOportunidad {
    pub contacto: ContactoId,
    pub marca: MarcaId,
    pub asesor: Option<UsuarioId>,
    /// Si se dice de dónde llegó, se guarda su lead; si no, la oportunidad no tiene lead.
    pub origen: Option<Origen>,
    pub ingreso: OffsetDateTime,
    pub tareas: Vec<TareaNueva>,
}

impl NuevaOportunidad {
    /// Arma la oportunidad con la cadencia de [`cadencia_de`] desde `ingreso`. La usa el caso de uso de crear.
    pub fn nueva(
        contacto: ContactoId,
        marca: MarcaId,
        asesor: Option<UsuarioId>,
        origen: Option<Origen>,
        ingreso: OffsetDateTime,
    ) -> Self {
        Self {
            contacto,
            marca,
            asesor,
            origen,
            ingreso,
            tareas: cadencia_de(ingreso),
        }
    }
}

/// Una oportunidad tal como quedó guardada: lo que devuelven los comandos y lee la ficha para su encabezado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oportunidad {
    pub id: OportunidadId,
    pub contacto: ContactoId,
    pub marca: MarcaId,
    pub asesor: Option<UsuarioId>,
    pub etapa: Etapa,
    pub motivo_perdida: Option<String>,
    pub atendido_en: Option<OffsetDateTime>,
    pub version: Version,
    pub creado_en: OffsetDateTime,
}

/// A qué etapa pasa una oportunidad. El movimiento es libre (decisión del dueño, 018-R8): `perdido` pide un motivo; cualquier
/// otra etapa no lleva motivo (y al salir de `perdido` el adaptador lo borra).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioDeEtapa {
    etapa: Etapa,
    motivo: Option<MotivoPerdida>,
}

impl CambioDeEtapa {
    /// Lee la etapa y su motivo. `perdido` sin motivo y un motivo con otra etapa son datos inválidos del campo
    /// `motivo_perdida`; una etapa desconocida, del campo `etapa`. La usa el caso de uso de mover de etapa.
    pub fn nuevo(etapa: &str, motivo: Option<&str>) -> Result<Self, ErrorDato> {
        let etapa = Etapa::desde_texto(etapa)?;
        let motivo = match (etapa, motivo) {
            (Etapa::Perdido, Some(m)) => Some(MotivoPerdida::nuevo(m)?),
            (Etapa::Perdido, None) => {
                return Err(ErrorDato {
                    campo: "motivo_perdida",
                    motivo: "es obligatorio al marcar una oportunidad como perdida".into(),
                });
            }
            (_, Some(_)) => {
                return Err(ErrorDato {
                    campo: "motivo_perdida",
                    motivo: "solo se escribe al marcar una oportunidad como perdida".into(),
                });
            }
            (_, None) => None,
        };
        Ok(Self { etapa, motivo })
    }

    /// La etapa a la que pasa.
    pub const fn etapa(&self) -> Etapa {
        self.etapa
    }

    /// El motivo de pérdida; solo existe si la etapa es `perdido`.
    pub fn motivo(&self) -> Option<&str> {
        self.motivo.as_ref().map(MotivoPerdida::como_texto)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;
    use uuid::Uuid;

    #[test]
    fn una_oportunidad_nueva_trae_su_cadencia_desde_el_ingreso() {
        // Aceptación: 018-A1
        let ingreso = lima(2026, 11, 23, 10, 0);
        let o = NuevaOportunidad::nueva(
            ContactoId::desde(Uuid::from_u128(1)),
            MarcaId::desde(Uuid::from_u128(2)),
            None,
            Some(Origen::Landing),
            ingreso,
        );
        assert_eq!(o.tareas.len(), 4);
        assert_eq!(o.tareas[0].vence_en, ingreso);
        assert_eq!(o.tareas[3].vence_en, lima(2026, 11, 30, 10, 0));
        assert_eq!(o.origen, Some(Origen::Landing));
    }

    #[test]
    fn perdido_exige_motivo_y_lo_guarda_limpio() {
        // Aceptación: 018-A11
        let c = CambioDeEtapa::nuevo("perdido", Some("  No le   interesó ")).unwrap();
        assert_eq!((c.etapa(), c.motivo()), (Etapa::Perdido, Some("No le interesó")));
        let e = CambioDeEtapa::nuevo("perdido", None).unwrap_err();
        assert_eq!(e.campo, "motivo_perdida");
        assert!(CambioDeEtapa::nuevo("perdido", Some("  ")).is_err());
        assert!(CambioDeEtapa::nuevo("perdido", Some(&"x".repeat(MotivoPerdida::MAX + 1))).is_err());
    }

    #[test]
    fn cualquier_otra_etapa_se_acepta_sin_motivo_y_con_motivo_se_rechaza() {
        // Aceptación: 018-A10
        for etapa in Etapa::TODAS.into_iter().filter(|e| *e != Etapa::Perdido) {
            let c = CambioDeEtapa::nuevo(etapa.como_texto(), None).unwrap();
            assert_eq!((c.etapa(), c.motivo()), (etapa, None));
            let e = CambioDeEtapa::nuevo(etapa.como_texto(), Some("por qué")).unwrap_err();
            assert_eq!(e.campo, "motivo_perdida", "{etapa:?}");
        }
    }

    #[test]
    fn una_etapa_desconocida_dice_el_campo_etapa() {
        // Aceptación: 018-A12
        for malo in ["", "ganado", "NUEVO", "nuevo'; DROP TABLE x; --"] {
            assert_eq!(
                CambioDeEtapa::nuevo(malo, None).unwrap_err().campo,
                "etapa",
                "{malo:?}"
            );
        }
    }
}
