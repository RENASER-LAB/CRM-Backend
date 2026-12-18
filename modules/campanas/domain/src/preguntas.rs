//! La regla de editar preguntas (plan §4.8, R7): mientras la campaña está en `borrador`, una pregunta se edita en su sitio; desde
//! que se publica por primera vez, toda edición la retira y crea otra fila, siempre. La decide [`plan_de_preguntas`] con el
//! estado leído BAJO el candado de la campaña (lo toma el adaptador), así publicar y editar no se cruzan.

use crate::campana::EstadoCampana;
use crate::cuestionario::Pregunta;
use crate::error::{ErrorCampanas, dato};
use kernel::PreguntaId;
use std::collections::HashSet;

/// Lo que hay que hacer con cada pregunta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operacion {
    /// Queda como está.
    Igual(PreguntaId),
    /// Se cambia en su sitio (solo en borrador): la pregunta con su id y su definición nueva.
    EnSitio(Pregunta),
    /// Se retira (`retirada_en`): deja de salir y de exigirse; sus respuestas conservan su sentido.
    Retirar(PreguntaId),
    /// Se crea una fila nueva con esta definición (el id lo da la base).
    Crear(Pregunta),
}

/// ¿Misma definición? Compara todo menos el id y si está retirada.
fn misma(a: &Pregunta, b: &Pregunta) -> bool {
    a.paso == b.paso
        && a.orden == b.orden
        && a.etiqueta == b.etiqueta
        && a.tipo == b.tipo
        && a.obligatoria == b.obligatoria
        && a.ayuda == b.ayuda
        && a.palabra == b.palabra
        && a.opciones == b.opciones
}

/// Compara las preguntas activas con las que llegan (`Some(id)` = una que ya existe) y devuelve las operaciones, retiros primero
/// para que el `orden` quede libre. Un id que no es de una activa de esta campaña es un dato inválido.
pub fn plan_de_preguntas(
    estado: EstadoCampana,
    activas: &[Pregunta],
    nuevas: &[(Option<PreguntaId>, Pregunta)],
) -> Result<Vec<Operacion>, ErrorCampanas> {
    let mut retiros = Vec::new();
    let mut resto = Vec::new();
    let mut nombradas = HashSet::new();
    for (id, def) in nuevas {
        let Some(id) = id else {
            resto.push(Operacion::Crear(def.clone()));
            continue;
        };
        if !nombradas.insert(*id) {
            return Err(dato("preguntas.id", "una pregunta aparece dos veces"));
        }
        let vieja = activas
            .iter()
            .find(|q| q.id == *id)
            .ok_or_else(|| dato("preguntas.id", "la pregunta no es de esta campaña o ya se retiró"))?;
        if misma(vieja, def) {
            resto.push(Operacion::Igual(*id));
        } else if estado == EstadoCampana::Borrador {
            resto.push(Operacion::EnSitio(Pregunta {
                id: *id,
                retirada: false,
                ..def.clone()
            }));
        } else {
            retiros.push(Operacion::Retirar(*id));
            resto.push(Operacion::Crear(def.clone()));
        }
    }
    for q in activas.iter().filter(|q| !nombradas.contains(&q.id)) {
        retiros.push(Operacion::Retirar(q.id));
    }
    retiros.extend(resto);
    Ok(retiros)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::cuestionario::TipoPregunta;
    use uuid::Uuid;

    fn q(orden: i16, etiqueta: &str) -> Pregunta {
        Pregunta {
            id: PreguntaId::desde(Uuid::now_v7()),
            paso: 1,
            orden,
            etiqueta: etiqueta.into(),
            tipo: TipoPregunta::TextoCorto,
            obligatoria: true,
            ayuda: None,
            palabra: None,
            opciones: vec![],
            retirada: false,
        }
    }

    #[test]
    fn en_borrador_se_edita_en_su_sitio_y_publicada_se_retira_y_se_crea() {
        // Aceptación: 024-A47
        let a = q(1, "Edad");
        let cambiada = Pregunta {
            etiqueta: "¿Edad?".into(),
            ..a.clone()
        };
        let ops = plan_de_preguntas(
            EstadoCampana::Borrador,
            std::slice::from_ref(&a),
            &[(Some(a.id), cambiada.clone())],
        )
        .unwrap();
        assert_eq!(ops, vec![Operacion::EnSitio(cambiada.clone())]);
        for estado in [EstadoCampana::Publicada, EstadoCampana::Terminada] {
            let ops = plan_de_preguntas(
                estado,
                std::slice::from_ref(&a),
                &[(Some(a.id), cambiada.clone())],
            )
            .unwrap();
            assert_eq!(
                ops,
                vec![Operacion::Retirar(a.id), Operacion::Crear(cambiada.clone())],
                "{estado:?}"
            );
        }
    }

    #[test]
    fn sin_cambios_queda_igual_y_la_que_falta_se_retira() {
        // Aceptación: 024-A48
        let (a, b) = (q(1, "A"), q(2, "B"));
        let ops = plan_de_preguntas(
            EstadoCampana::Publicada,
            &[a.clone(), b.clone()],
            &[(Some(a.id), a.clone())],
        )
        .unwrap();
        assert_eq!(ops, vec![Operacion::Retirar(b.id), Operacion::Igual(a.id)]);
        let nueva = q(2, "C");
        let ops = plan_de_preguntas(EstadoCampana::Borrador, &[], &[(None, nueva.clone())]).unwrap();
        assert_eq!(ops, vec![Operacion::Crear(nueva)]);
    }

    #[test]
    fn un_id_ajeno_o_repetido_no_se_acepta() {
        let a = q(1, "A");
        assert!(plan_de_preguntas(EstadoCampana::Borrador, &[], &[(Some(a.id), a.clone())]).is_err());
        assert!(
            plan_de_preguntas(
                EstadoCampana::Borrador,
                std::slice::from_ref(&a),
                &[(Some(a.id), a.clone()), (Some(a.id), a.clone())]
            )
            .is_err()
        );
    }
}
