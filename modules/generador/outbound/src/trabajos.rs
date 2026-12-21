//! La cola interpreta estados. El generador interpreta el informe de cada intento.
use generador_application::{Cambio, Destino, Informe, Trabajo};
use ia_api::landings::{self, ColaPaginas};
use kernel::{ErrorAlmacen, UsuarioId};

/// No se exponen la entrada ni los datos de la campaña en los errores.
pub(crate) fn formato(_: serde_json::Error) -> ErrorAlmacen {
    ErrorAlmacen::Interno("Formato de generación inválido".into())
}

/// Las reservas que caducaron pueden no tener un informe.
pub(crate) fn trabajo(t: landings::Trabajo) -> Result<Trabajo, ErrorAlmacen> {
    let informe = match t.resultado {
        Some(datos) => serde_json::from_str(&datos).map_err(formato)?,
        None => Informe {
            etapa: match t.estado.as_str() {
                "cancelado" => "cancelado",
                "fallido" => "fallo",
                _ => "validando",
            }
            .into(),
            ..Informe::default()
        },
    };
    let seleccion: generador_application::Seleccion = serde_json::from_str(&t.entrada).map_err(formato)?;
    if t.imagen != seleccion.cantidad_fotos_ia.is_some() {
        return Err(ErrorAlmacen::Interno("Tipo de trabajo incompatible".into()));
    }
    Ok(Trabajo {
        id: t.id,
        destino: Destino {
            empresa: t.empresa,
            campana: t.campana,
        },
        usuario: UsuarioId::desde(t.usuario),
        seleccion,
        intento: t.intento,
        abandonos: t.abandonos,
        estado: t.estado,
        informe,
    })
}

/// No se reescribe la entrada al comunicar avance.
pub(crate) async fn registrar(cola: &impl ColaPaginas, t: &Trabajo, c: Cambio) -> Result<bool, ErrorAlmacen> {
    let cambio = match c {
        Cambio::Avance => landings::Cambio::Avance,
        Cambio::Terminado => landings::Cambio::Terminado,
        Cambio::Fallido => landings::Cambio::Fallido,
        Cambio::Espera(h) => landings::Cambio::Espera(h),
    };
    let reserva = landings::Trabajo {
        imagen: t.seleccion.cantidad_fotos_ia.is_some(),
        id: t.id,
        empresa: t.destino.empresa,
        campana: t.destino.campana,
        usuario: t.usuario.valor(),
        intento: t.intento,
        abandonos: t.abandonos,
        entrada: String::new(),
        estado: t.estado.clone(),
        resultado: None,
    };
    cola.registrar(
        &reserva,
        cambio,
        serde_json::to_string(&t.informe).map_err(formato)?,
    )
    .await
}
