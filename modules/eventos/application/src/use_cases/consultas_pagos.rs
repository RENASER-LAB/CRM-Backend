//! Las tres vistas de pagos de los eventos (plan §4): excepciones (duplicado, monto distinto y anulado con dinero), pagos
//! confirmados y cobranza, leídas por lotes. Eventos
//! sirve estas vistas porque conoce la separación, el límite de pago y la persona; los pagos, los enlaces y la excepción los calcula
//! ventas y llegan con el cobro, en un solo viaje para todas las inscripciones. Solo leen. Basta `pagos:validar` o `eventos:manejar`.

use super::consultas::ConsultasDeEventos;
use super::error::ErrorDeEventos;
use crate::armar::{cobro_vista, codigo_de_moneda, contacto_vista, inscrito_vista, monto_texto};
use crate::ports::outbound::{
    CobroLeido, ConsultaEmpresa, ExcepcionLeida, LeerCobros, LeerCompras, LeerContactos, LeerEspera,
    LeerEventos, LeerInscritos, LeerMarcasVisibles, LeerProductos, PreguntaDeCobro, Reloj,
};
use crate::vista::{
    CobranzaVista, EventoResumidoVista, ExcepcionVista, InscritoVista, PagoDeInscripcionVista,
};
use eventos_api::{InscripcionId, ProductoId};
use kernel::{Actor, ContactoId, EmpresaId, Limite, Permiso};
use std::collections::HashMap;
use time::OffsetDateTime;

/// Cuántas inscripciones de pago se leen por lote (ARCH-07). Las vistas recorren los lotes que hagan falta, así que ninguna
/// excepción queda fuera por el tamaño del lote.
pub const TOPE_DE_INSCRIPCIONES_REVISADAS: u32 = 500;

/// Quién puede ver estas vistas: quien valida pagos (Atención al cliente) o quien maneja eventos (Gerencia).
const PERMISOS_DE_PAGOS: [Permiso; 2] = [Permiso::PagosValidar, Permiso::EventosManejar];

/// Una inscripción de pago con su vista, su evento y el cobro que calculó ventas.
struct FilaDePago {
    vista: InscritoVista,
    evento: EventoResumidoVista,
    cobro: Option<CobroLeido>,
}

/// Lo que sirve para todos los lotes: los eventos visibles, sus nombres y su separación.
struct ContextoDePago {
    ids: Vec<ProductoId>,
    nombres: HashMap<ProductoId, String>,
    separaciones: HashMap<ProductoId, u8>,
}

/// Dónde sigue el lote siguiente: la hora de registro y el id de la última inscripción leída.
type Cursor = Option<(OffsetDateTime, InscripcionId)>;

impl<E, M, R, P, L, LI, LE, CT, C, CP> ConsultasDeEventos<E, M, R, P, L, LI, LE, CT, C, CP>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    LI: LeerInscritos,
    LE: LeerEspera,
    CT: LeerContactos,
    C: LeerCobros,
    CP: LeerCompras,
{
    /// Decide el acceso y lee una sola vez los eventos de las marcas que ve la persona con su separación. `None` si no ve ninguno.
    async fn contexto_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Option<ContextoDePago>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir_alguno(actor, empresa, &PERMISOS_DE_PAGOS)
            .await?;
        let productos = self.productos.de_eventos_visibles(empresa, &marcas).await?;
        let ids: Vec<ProductoId> = productos.iter().map(|p| p.id).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let separaciones = self
            .eventos
            .separaciones(empresa, &ids)
            .await?
            .into_iter()
            .collect();
        let nombres = productos.into_iter().map(|p| (p.id, p.nombre)).collect();
        Ok(Some(ContextoDePago {
            ids,
            nombres,
            separaciones,
        }))
    }

    /// Un lote de inscripciones de pago con su persona y su cobro: tres viajes (inscripciones, cobros de ventas y contactos), sin
    /// N+1. Devuelve también el cursor del lote siguiente (`None` si fue el último).
    async fn lote_de_pago(
        &self,
        empresa: EmpresaId,
        ctx: &ContextoDePago,
        despues: Cursor,
    ) -> Result<(Vec<FilaDePago>, Cursor), ErrorDeEventos> {
        let filas = self
            .inscritos
            .de_pago_de_eventos(empresa, &ctx.ids, TOPE_DE_INSCRIPCIONES_REVISADAS, despues)
            .await?;
        let siguiente = (filas.len() >= TOPE_DE_INSCRIPCIONES_REVISADAS as usize)
            .then(|| filas.last().map(|f| (f.inscrito.registrada_en, f.inscrito.id)))
            .flatten();
        let preguntas: Vec<PreguntaDeCobro> = filas
            .iter()
            .filter_map(|f| {
                f.inscrito.pedido_item.map(|item| PreguntaDeCobro {
                    item,
                    porcentaje_separacion: ctx.separaciones.get(&f.producto).copied().unwrap_or(0),
                    limite_pago: f.inscrito.limite_pago,
                })
            })
            .collect();
        let cobros: HashMap<_, _> = if preguntas.is_empty() {
            HashMap::new()
        } else {
            self.cobros
                .de_items(empresa, &preguntas, self.entorno.ahora())
                .await?
                .into_iter()
                .map(|c| (c.item, c))
                .collect()
        };
        let contactos: Vec<ContactoId> = filas.iter().map(|f| f.inscrito.contacto).collect();
        let personas: HashMap<_, _> = if contactos.is_empty() {
            HashMap::new()
        } else {
            self.contactos
                .de_ids(empresa, &contactos)
                .await?
                .iter()
                .map(|c| (c.id, contacto_vista(c)))
                .collect()
        };
        let filas = filas
            .into_iter()
            .map(|f| {
                let cobro = f.inscrito.pedido_item.and_then(|i| cobros.get(&i)).cloned();
                let vista = inscrito_vista(
                    f.inscrito.clone(),
                    personas.get(&f.inscrito.contacto).cloned(),
                    cobro.as_ref().map(cobro_vista),
                );
                FilaDePago {
                    vista,
                    evento: EventoResumidoVista {
                        producto: f.producto,
                        nombre: ctx.nombres.get(&f.producto).cloned().unwrap_or_default(),
                    },
                    cobro,
                }
            })
            .collect();
        Ok((filas, siguiente))
    }

    /// Recorre las inscripciones de pago lote por lote, de la más nueva a la más vieja, y le pasa cada una a `tomar` hasta que
    /// devuelva `false` o no queden más. Lo usan las tres vistas con [`Self::contexto_de_pago`] y [`Self::lote_de_pago`].
    async fn recorrer_pagos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        mut tomar: impl FnMut(FilaDePago) -> bool + Send,
    ) -> Result<(), ErrorDeEventos> {
        let Some(ctx) = self.contexto_de_pago(actor, empresa).await? else {
            return Ok(());
        };
        let mut despues = None;
        loop {
            let (filas, siguiente) = self.lote_de_pago(empresa, &ctx, despues).await?;
            for fila in filas {
                if !tomar(fila) {
                    return Ok(());
                }
            }
            match siguiente {
                Some(cursor) => despues = Some(cursor),
                None => return Ok(()),
            }
        }
    }

    /// Las excepciones de pago: duplicado (se devuelve el repetido con un reembolso), monto distinto (se pide la diferencia con
    /// un enlace) y pedido anulado con dinero cobrado (se devuelve). Las calcula ventas; aquí se les suma la persona y el evento.
    pub async fn excepciones_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<ExcepcionVista>, ErrorDeEventos> {
        let tope = usize::from(limite.valor());
        let mut salida = Vec::new();
        self.recorrer_pagos(actor, empresa, |f| {
            if let Some(e) = excepcion_vista(f) {
                salida.push(e);
            }
            salida.len() < tope
        })
        .await?;
        Ok(salida)
    }

    /// Los pagos aprobados de las inscripciones, del más nuevo al más viejo, con [`Self::pagos_en_estado`].
    pub async fn pagos_confirmados(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<PagoDeInscripcionVista>, ErrorDeEventos> {
        self.pagos_en_estado(actor, empresa, "aprobado", limite).await
    }

    /// Las capturas por revisar de las inscripciones (la cola de Atención al cliente), de la más nueva a la más vieja, con
    /// [`Self::pagos_en_estado`].
    pub async fn pagos_por_revisar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<PagoDeInscripcionVista>, ErrorDeEventos> {
        self.pagos_en_estado(actor, empresa, "por_revisar", limite).await
    }

    /// Los pagos de las inscripciones con ese estado (como lo cuenta ventas), del más nuevo al más viejo, hasta `limite`. Recorre
    /// todos los lotes ([`Self::recorrer_pagos`]): el orden es por la hora del pago, no de la inscripción, así que ninguno queda
    /// fuera por el tamaño del lote. Solo guarda los pagos de ese estado.
    async fn pagos_en_estado(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        estado: &str,
        limite: Limite,
    ) -> Result<Vec<PagoDeInscripcionVista>, ErrorDeEventos> {
        let mut pagos = Vec::new();
        self.recorrer_pagos(actor, empresa, |f| {
            if let Some(cobro) = &f.cobro {
                let moneda = codigo_de_moneda(cobro.moneda);
                pagos.extend(cobro.pagos.iter().filter(|p| p.estado == estado).map(|p| {
                    PagoDeInscripcionVista {
                        pago: p.id,
                        via: p.via.clone(),
                        monto_centavos: p.monto_centavos,
                        moneda,
                        recibido_en: p.recibido_en,
                        inscripcion: f.vista.clone(),
                        evento: f.evento.clone(),
                    }
                }));
            }
            true
        })
        .await?;
        pagos.sort_by_key(|p| std::cmp::Reverse((p.recibido_en, p.pago.valor())));
        pagos.truncate(usize::from(limite.valor()));
        Ok(pagos)
    }

    /// La cobranza: cada inscripción de pago no cancelada con su etapa, su saldo y su límite; con `etapa` solo las de esa etapa.
    /// Lo cobrado de una cancelada no se cobra: sale en las excepciones para devolverlo.
    pub async fn cobranza(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        etapa: Option<&str>,
        limite: Limite,
    ) -> Result<Vec<CobranzaVista>, ErrorDeEventos> {
        let tope = usize::from(limite.valor());
        let mut salida = Vec::new();
        self.recorrer_pagos(actor, empresa, |f| {
            let entra = f.vista.estado != "cancelada"
                && match (etapa, &f.vista.cobro) {
                    (Some(e), Some(c)) => c.etapa == e,
                    (Some(_), None) => false,
                    (None, c) => c.is_some(),
                };
            if entra {
                salida.push(CobranzaVista {
                    inscripcion: f.vista,
                    evento: f.evento,
                });
            }
            salida.len() < tope
        })
        .await?;
        Ok(salida)
    }
}

/// La excepción de una inscripción de pago, si su cobro trae una, con la persona y el evento. La usa
/// [`ConsultasDeEventos::excepciones_de_pago`].
fn excepcion_vista(f: FilaDePago) -> Option<ExcepcionVista> {
    let cobro = f.cobro?;
    let moneda = cobro.moneda;
    Some(match cobro.excepcion? {
        ExcepcionLeida::Duplicado { pago, monto_centavos } => ExcepcionVista {
            tipo: "duplicado",
            detalle: format!("Pagó dos veces {}", monto_texto(monto_centavos, moneda)),
            pago: Some(pago),
            monto_centavos: Some(monto_centavos),
            pagado_centavos: None,
            total_centavos: None,
            inscripcion: f.vista,
            evento: f.evento,
        },
        ExcepcionLeida::MontoDistinto {
            pagado_centavos,
            total_centavos,
        } => ExcepcionVista {
            tipo: "monto",
            detalle: format!(
                "Pagó {} de {}",
                monto_texto(pagado_centavos, moneda),
                monto_texto(total_centavos, moneda)
            ),
            pago: None,
            monto_centavos: None,
            pagado_centavos: Some(pagado_centavos),
            total_centavos: Some(total_centavos),
            inscripcion: f.vista,
            evento: f.evento,
        },
        ExcepcionLeida::PedidoAnulado { pagado_centavos } => ExcepcionVista {
            tipo: "anulado",
            detalle: format!(
                "Se canceló con {} pagado: hay que devolverlo",
                monto_texto(pagado_centavos, moneda)
            ),
            pago: None,
            monto_centavos: None,
            pagado_centavos: Some(pagado_centavos),
            total_centavos: None,
            inscripcion: f.vista,
            evento: f.evento,
        },
    })
}
