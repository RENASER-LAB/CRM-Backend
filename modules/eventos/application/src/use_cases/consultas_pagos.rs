//! Las tres vistas de pagos de los eventos (plan §4): excepciones (duplicado y monto distinto), pagos confirmados y cobranza. Eventos
//! sirve estas vistas porque conoce la separación, el límite de pago y la persona; los pagos, los enlaces y la excepción los calcula
//! ventas y llegan con el cobro, en un solo viaje para todas las inscripciones. Solo leen. Basta `pagos:validar` o `eventos:manejar`.

use super::consultas::ConsultasDeEventos;
use super::error::ErrorDeEventos;
use crate::armar::{cobro_vista, contacto_vista, inscrito_vista, monto_texto};
use crate::ports::outbound::{
    CobroLeido, ConsultaEmpresa, ExcepcionLeida, LeerCobros, LeerCompras, LeerContactos, LeerEspera,
    LeerEventos, LeerInscritos, LeerMarcasVisibles, LeerProductos, PreguntaDeCobro, Reloj,
};
use crate::vista::{CobranzaVista, EventoResumidoVista, ExcepcionVista, InscritoVista, PagoConfirmadoVista};
use eventos_api::ProductoId;
use kernel::{Actor, ContactoId, EmpresaId, Limite, Permiso};
use std::collections::HashMap;

/// Cuántas inscripciones de pago como máximo se revisan en una vista (las más nuevas): acota el trabajo (ARCH-07).
pub const TOPE_DE_INSCRIPCIONES_REVISADAS: u32 = 500;

/// Quién puede ver estas vistas: quien valida pagos (Atención al cliente) o quien maneja eventos (Gerencia).
const PERMISOS_DE_PAGOS: [Permiso; 2] = [Permiso::PagosValidar, Permiso::EventosManejar];

/// Una inscripción de pago con su vista, su evento y el cobro que calculó ventas.
struct FilaDePago {
    vista: InscritoVista,
    evento: EventoResumidoVista,
    cobro: Option<CobroLeido>,
}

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
    /// Las inscripciones de pago de los eventos de las marcas que ve la persona, con su persona y su cobro: cuatro viajes en total
    /// (productos, inscripciones, separaciones y contactos) más uno a ventas para todos los cobros, sin N+1.
    async fn filas_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<FilaDePago>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir_alguno(actor, empresa, &PERMISOS_DE_PAGOS)
            .await?;
        let productos = self.productos.de_eventos_visibles(empresa, &marcas).await?;
        let ids: Vec<ProductoId> = productos.iter().map(|p| p.id).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let filas = self
            .inscritos
            .de_pago_de_eventos(empresa, &ids, TOPE_DE_INSCRIPCIONES_REVISADAS)
            .await?;
        let separaciones: HashMap<ProductoId, u8> = self
            .eventos
            .separaciones(empresa, &ids)
            .await?
            .into_iter()
            .collect();
        let preguntas: Vec<PreguntaDeCobro> = filas
            .iter()
            .filter_map(|f| {
                f.inscrito.pedido_item.map(|item| PreguntaDeCobro {
                    item,
                    porcentaje_separacion: separaciones.get(&f.producto).copied().unwrap_or(0),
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
        let nombres: HashMap<ProductoId, &str> =
            productos.iter().map(|p| (p.id, p.nombre.as_str())).collect();
        Ok(filas
            .into_iter()
            .map(|f| {
                let cobro = f.inscrito.pedido_item.and_then(|i| cobros.get(&i)).cloned();
                let vista = inscrito_vista(
                    f.inscrito.clone(),
                    personas.get(&f.inscrito.contacto).cloned(),
                    cobro.as_ref().map(cobro_vista),
                );
                let nombre = nombres.get(&f.producto).copied().unwrap_or_default().to_owned();
                FilaDePago {
                    vista,
                    evento: EventoResumidoVista {
                        producto: f.producto,
                        nombre,
                    },
                    cobro,
                }
            })
            .collect())
    }

    /// Las excepciones de pago: duplicado (se devuelve el repetido con un reembolso) y monto distinto (se pide la diferencia con
    /// un enlace). Las calcula ventas; aquí se les suma la persona y el evento.
    pub async fn excepciones_de_pago(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<ExcepcionVista>, ErrorDeEventos> {
        let filas = self.filas_de_pago(actor, empresa).await?;
        Ok(filas
            .into_iter()
            .filter_map(|f| {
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
                })
            })
            .take(usize::from(limite.valor()))
            .collect())
    }

    /// Los pagos aprobados de las inscripciones, del más nuevo al más viejo.
    pub async fn pagos_confirmados(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<PagoConfirmadoVista>, ErrorDeEventos> {
        let filas = self.filas_de_pago(actor, empresa).await?;
        let mut pagos: Vec<PagoConfirmadoVista> = filas
            .into_iter()
            .flat_map(|f| {
                let cobro = f.cobro.clone();
                cobro
                    .into_iter()
                    .flat_map(move |c| c.pagos)
                    .filter(|p| p.estado == "aprobado")
                    .map({
                        let (vista, evento) = (f.vista.clone(), f.evento.clone());
                        move |p| PagoConfirmadoVista {
                            pago: p.id,
                            via: p.via,
                            monto_centavos: p.monto_centavos,
                            recibido_en: p.recibido_en,
                            inscripcion: vista.clone(),
                            evento: evento.clone(),
                        }
                    })
            })
            .collect();
        pagos.sort_by_key(|p| std::cmp::Reverse(p.recibido_en));
        pagos.truncate(usize::from(limite.valor()));
        Ok(pagos)
    }

    /// La cobranza: cada inscripción de pago con su etapa, su saldo y su límite; con `etapa` solo las de esa etapa.
    pub async fn cobranza(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        etapa: Option<&str>,
        limite: Limite,
    ) -> Result<Vec<CobranzaVista>, ErrorDeEventos> {
        let filas = self.filas_de_pago(actor, empresa).await?;
        Ok(filas
            .into_iter()
            .filter(|f| match (etapa, &f.vista.cobro) {
                (Some(e), Some(c)) => c.etapa == e,
                (Some(_), None) => false,
                (None, c) => c.is_some(),
            })
            .map(|f| CobranzaVista {
                inscripcion: f.vista,
                evento: f.evento,
            })
            .take(usize::from(limite.valor()))
            .collect())
    }
}
