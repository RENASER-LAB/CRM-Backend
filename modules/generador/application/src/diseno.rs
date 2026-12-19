//! El diseñador propone archivos. La revisión es del generador y no puede darla por válida quien propone el diseño.
use crate::{
    Error,
    revision::{Candidata, Fuentes},
};
use std::future::Future;
use time::OffsetDateTime;

pub enum Propuesta {
    Escrita(Fuentes),
    Corte(Fuentes),
    SinCupo(OffsetDateTime),
}

/// Cuenta escrituras y revisiones por trabajo. El simulador no puede enviar comandos ni elegir otra conexión.
pub async fn disenar<F, Fut>(
    propuestas: impl IntoIterator<Item = Propuesta>,
    medir: F,
    avisos: &mut Vec<String>,
) -> Result<Candidata, Error>
where
    F: Fn(Fuentes) -> Fut,
    Fut: Future<Output = Result<Candidata, Error>>,
{
    let mut pasos = 0;
    let mut error = Error::Dato("diseno", "No hay una propuesta válida para entregar.");
    for propuesta in propuestas.into_iter().take(4) {
        let (fuentes, corte) = match propuesta {
            Propuesta::Escrita(f) => (f, false),
            Propuesta::Corte(f) => (f, true),
            Propuesta::SinCupo(hasta) => return Err(Error::SinCupo(hasta)),
        };
        pasos += fuentes.len();
        if pasos > 120 {
            break;
        }
        generador_domain::validar_fuentes(&fuentes)?;
        match medir(fuentes).await {
            Ok(c) if c.controles.bloqueo().is_none() => {
                if corte {
                    avisos.push(
                        "El diseño se interrumpió. Se entregó la página ya escrita y comprobada.".into(),
                    );
                }
                return Ok(c);
            }
            Ok(_) => {}
            Err(e @ Error::Dato("diseno" | "revision", _)) => error = e,
            Err(e) => return Err(e),
        }
        if corte {
            break;
        }
    }
    Err(error)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::{Cambio, Informe, finalizar};
    /// Un corte entrega solo si la revisión de los archivos ya escritos da un sitio válido.
    #[tokio::test]
    async fn corte_cupo_y_tope() {
        // Aceptación: 033-R10
        // Seguridad: un nombre de archivo ajeno al kit impide llamar al navegador.
        let archivos = Fuentes::from([("landing/index.html".into(), "{{ Registro() }}".into())]);
        let mut avisos = Vec::new();
        let hora = OffsetDateTime::UNIX_EPOCH;
        let mut resultado = Informe::default();
        let espera = disenar(
            [Propuesta::SinCupo(hora)],
            |_| async { Err(Error::Conflicto) },
            &mut avisos,
        )
        .await;
        assert!(matches!(finalizar(&mut resultado,espera.map(|_|())),Cambio::Espera(h) if h==hora));
        assert_eq!(resultado.etapa, "espera_cupo");
        assert_eq!(resultado.avisos.len(), 1);
        let llamadas = std::cell::Cell::new(0);
        let falla = |_| {
            llamadas.set(llamadas.get() + 1);
            async { Err(Error::Dato("revision", "No se pudo medir.")) }
        };
        let privado = Fuentes::from([("base.html".into(), "".into())]);
        assert!(
            disenar([Propuesta::Escrita(privado)], falla, &mut avisos)
                .await
                .is_err()
        );
        assert_eq!(llamadas.get(), 0);
        assert!(
            disenar(
                (0..8).map(|_| Propuesta::Escrita(archivos.clone())),
                falla,
                &mut avisos
            )
            .await
            .is_err()
        );
        assert_eq!(llamadas.get(), 4);
        assert!(
            disenar([Propuesta::Corte(archivos.clone())], falla, &mut avisos)
                .await
                .is_err()
        );
        assert!(avisos.is_empty());
        let medida = |fuentes| async move {
            Ok(Candidata {
                fuentes,
                sitio: Default::default(),
                capturas: Default::default(),
                controles: Default::default(),
                ronda: "2".into(),
                ficha: Default::default(),
            })
        };
        assert!(
            disenar([Propuesta::Corte(archivos)], medida, &mut avisos)
                .await
                .is_ok()
        );
        assert_eq!(avisos.len(), 1);
    }
}
