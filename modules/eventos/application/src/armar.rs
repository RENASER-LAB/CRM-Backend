//! Arma las vistas de las consultas: une lo leído de eventos con el producto, el contacto y el cobro que traen los otros
//! módulos, y calcula el porcentaje de asistencia. Son funciones puras; las usan las consultas de eventos.

use crate::ports::outbound::{CobroLeido, ContactoLeido, EventoLeido, InscritoLeido, Moneda, ProductoLeido};
use crate::vista::{
    CobroVista, ContactoVista, EmbudoVista, EventoVista, FechaVista, InscritoVista, RecordatorioVista,
};

/// Une un evento leído con su producto.
pub(crate) fn evento_vista(e: EventoLeido, p: &ProductoLeido, compraron: u32) -> EventoVista {
    EventoVista {
        producto: e.producto,
        marca: p.marca,
        nombre: p.nombre.clone(),
        precio_centavos: p.precio_centavos,
        moneda: p.moneda,
        estado: p.estado.clone(),
        dirige: e.dirige,
        porcentaje_separacion: e.porcentaje_separacion,
        enlace_grupo: e.enlace_grupo,
        fechas: e
            .fechas
            .into_iter()
            .map(|f| FechaVista {
                id: f.id,
                inicia_en: f.inicia_en,
                termina_en: f.termina_en,
                modalidad: f.modalidad,
                lugar: f.lugar,
                enlace: f.enlace,
                cupos: f.cupos,
            })
            .collect(),
        embudo: EmbudoVista {
            registrados: e.embudo.registrados,
            confirmados: e.embudo.confirmados,
            asistieron: e.embudo.asistieron,
            compraron,
        },
        recordatorios: e
            .recordatorios
            .into_iter()
            .map(|r| RecordatorioVista {
                id: r.id,
                fecha: r.fecha,
                momento: r.momento,
                programado_para: r.programado_para,
                estado: r.estado,
                sin_plantilla: r.sin_plantilla,
                alcance: r.alcance,
            })
            .collect(),
    }
}

/// Lo de contactos como vista.
pub(crate) fn contacto_vista(c: &ContactoLeido) -> ContactoVista {
    ContactoVista {
        id: c.id,
        nombre: c.nombre.clone(),
        dni: c.dni.clone(),
        telefono: c.telefono.clone(),
    }
}

/// Lo de ventas como vista.
pub(crate) fn cobro_vista(c: &CobroLeido) -> CobroVista {
    CobroVista {
        pedido: c.pedido,
        moneda: codigo_de_moneda(c.moneda),
        total_centavos: c.total_centavos,
        pagado_centavos: c.pagado_centavos,
        saldo_centavos: c.saldo_centavos,
        estado: c.estado.clone(),
        etapa: c.etapa.clone(),
        enlace_enviado: c.enlace_enviado,
    }
}

/// El porcentaje de asistencia (de 0 a 100, redondeado) de los asistentes sobre los registrados; sin registrados, 0.
pub(crate) fn porcentaje(asistieron: u32, registrados: u32) -> u8 {
    let base = u64::from(registrados.max(1));
    let redondeado = (u64::from(asistieron) * 200 + base) / (base * 2);
    u8::try_from(redondeado.min(100)).unwrap_or(100)
}

/// Arma la vista de una inscripción con su persona y su cobro (los que ya se pidieron en un solo viaje cada uno).
pub(crate) fn inscrito_vista(
    f: InscritoLeido,
    contacto: Option<ContactoVista>,
    cobro: Option<CobroVista>,
) -> InscritoVista {
    InscritoVista {
        id: f.id,
        fecha: f.fecha,
        codigo: f.codigo,
        estado: f.estado,
        acompanantes: f.acompanantes,
        limite_pago: f.limite_pago,
        registrada_en: f.registrada_en,
        llegada_en: f.llegada_en,
        en_grupo_en: f.en_grupo_en,
        contacto,
        cobro,
    }
}

/// Un monto en céntimos como texto con su moneda (`280.00 PEN`).
pub(crate) fn monto_texto(centavos: i64, moneda: Moneda) -> String {
    let signo = if centavos < 0 { "-" } else { "" };
    let abs = centavos.unsigned_abs();
    format!(
        "{signo}{}.{:02} {}",
        abs / 100,
        abs % 100,
        codigo_de_moneda(moneda)
    )
}

/// El código de una moneda (`PEN` o `USD`), como lo muestran las vistas. Lo usan [`monto_texto`] y [`cobro_vista`].
pub(crate) const fn codigo_de_moneda(moneda: Moneda) -> &'static str {
    match moneda {
        Moneda::Pen => "PEN",
        Moneda::Usd => "USD",
    }
}
