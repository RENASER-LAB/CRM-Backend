//! Arma las vistas de las consultas: une lo leído de eventos con el producto, el contacto y el cobro que traen los otros
//! módulos, y calcula el porcentaje de asistencia. Son funciones puras; las usan las consultas de eventos.

use crate::ports::outbound::{CobroLeido, ContactoLeido, EventoLeido, ProductoLeido};
use crate::vista::{CobroVista, ContactoVista, EmbudoVista, EventoVista, FechaVista, RecordatorioVista};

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
        total_centavos: c.total_centavos,
        pagado_centavos: c.pagado_centavos,
        saldo_centavos: c.saldo_centavos,
        estado: c.estado.clone(),
        etapa: c.etapa.clone(),
    }
}

/// El porcentaje de asistencia (de 0 a 100, redondeado) de los asistentes sobre los registrados; sin registrados, 0.
pub(crate) fn porcentaje(asistieron: u32, registrados: u32) -> u8 {
    let base = u64::from(registrados.max(1));
    let redondeado = (u64::from(asistieron) * 200 + base) / (base * 2);
    u8::try_from(redondeado.min(100)).unwrap_or(100)
}
