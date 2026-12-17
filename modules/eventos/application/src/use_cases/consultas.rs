//! Consultas de eventos: la lista de próximos y realizados con embudo y recordatorios, el resumen, los inscritos de un evento
//! con su cobro, la lista de espera con posiciones y la búsqueda de la puerta. Solo leen y devuelven vistas (arquitectura §8);
//! las marcas que ve la persona filtran los eventos y lo de una marca ajena es «no existe». Sin N+1: contactos y cobros de
//! varias inscripciones se piden en un solo viaje cada uno.

use super::acceso::{Entorno, producto_visible};
use super::error::ErrorDeEventos;
use crate::armar::{cobro_vista, contacto_vista, evento_vista, porcentaje};
use crate::cola::ordenar_cola;
use crate::ports::outbound::{
    CompraPosterior, ConsultaEmpresa, InscritoLeido, LeerCobros, LeerCompras, LeerContactos, LeerEspera,
    LeerEventos, LeerInscritos, LeerMarcasVisibles, LeerProductos, Periodo, PreguntaDeCobro, ProductoLeido,
    Reloj,
};
use crate::vista::{EsperaVista, EventoVista, InscritoVista, PuertaVista, ResumenVista};
use eventos_api::ProductoId;
use eventos_domain::CodigoEntrada;
use kernel::{Actor, ContactoId, EmpresaId, Limite, Permiso};
use std::collections::HashMap;

/// Cuántos contactos como máximo devuelve la búsqueda de la puerta por nombre, DNI o teléfono.
const MAX_CONTACTOS_BUSCADOS: u16 = 50;

/// Las consultas de eventos.
pub struct ConsultasDeEventos<E, M, R, P, L, LI, LE, CT, C, CP> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub eventos: L,
    pub inscritos: LI,
    pub espera: LE,
    pub contactos: CT,
    pub cobros: C,
    pub compras: CP,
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
    /// Cuántos asistentes de cada evento compraron algo después de llegar. Dos viajes para todos los eventos: los asistentes de
    /// eventos y las compras posteriores de ventas (sin N+1). Sin asistentes no se le pregunta a ventas.
    async fn compraron_por_evento(
        &self,
        empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> Result<HashMap<ProductoId, u32>, ErrorDeEventos> {
        if productos.is_empty() {
            return Ok(HashMap::new());
        }
        let preguntas: Vec<CompraPosterior> = self
            .inscritos
            .asistentes_de(empresa, productos)
            .await?
            .into_iter()
            .map(|a| CompraPosterior {
                evento: a.producto,
                contacto: a.contacto,
                despues_de: a.llegada_en,
            })
            .collect();
        let mut cuenta: HashMap<ProductoId, u32> = HashMap::new();
        if preguntas.is_empty() {
            return Ok(cuenta);
        }
        for c in self.compras.compraron_despues(empresa, &preguntas).await? {
            let n = cuenta.entry(c.evento).or_insert(0);
            *n = n.saturating_add(1);
        }
        Ok(cuenta)
    }

    /// Los eventos del periodo (próximos o realizados) de las marcas que ve la persona, con embudo y recordatorios.
    pub async fn eventos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        periodo: Periodo,
        limite: Limite,
    ) -> Result<Vec<EventoVista>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosVer, false)
            .await?;
        let productos = self.productos.de_eventos_visibles(empresa, &marcas).await?;
        let ids: Vec<ProductoId> = productos.iter().map(|p| p.id).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let leidos = self
            .eventos
            .de_productos(empresa, &ids, periodo, self.entorno.ahora(), limite)
            .await?;
        let por_id: HashMap<ProductoId, &ProductoLeido> = productos.iter().map(|p| (p.id, p)).collect();
        let leidos_ids: Vec<ProductoId> = leidos.iter().map(|e| e.producto).collect();
        let compraron = self.compraron_por_evento(empresa, &leidos_ids).await?;
        Ok(leidos
            .into_iter()
            .filter_map(|e| {
                let n = compraron.get(&e.producto).copied().unwrap_or(0);
                por_id.get(&e.producto).map(|p| evento_vista(e, p, n))
            })
            .collect())
    }

    /// Un evento por su producto; si es de una marca que la persona no ve, «no existe».
    pub async fn evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<EventoVista, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosVer, false)
            .await?;
        let p = producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let e = self
            .eventos
            .evento(empresa, producto)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        let compraron = self.compraron_por_evento(empresa, &[producto]).await?;
        Ok(evento_vista(
            e,
            &p,
            compraron.get(&producto).copied().unwrap_or(0),
        ))
    }

    /// Los totales de la pantalla: registrados en los próximos y porcentaje de asistencia de los realizados.
    pub async fn resumen(&self, actor: &Actor, empresa: EmpresaId) -> Result<ResumenVista, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosVer, false)
            .await?;
        let ids: Vec<ProductoId> = self
            .productos
            .de_eventos_visibles(empresa, &marcas)
            .await?
            .iter()
            .map(|p| p.id)
            .collect();
        if ids.is_empty() {
            return Ok(ResumenVista {
                registrados_proximos: 0,
                porcentaje_asistencia: 0,
                compraron_despues: 0,
            });
        }
        let r = self.eventos.resumen(empresa, &ids, self.entorno.ahora()).await?;
        Ok(ResumenVista {
            registrados_proximos: r.registrados_proximos,
            porcentaje_asistencia: porcentaje(r.asistieron_realizados, r.registrados_realizados),
            compraron_despues: self.compraron_por_evento(empresa, &ids).await?.values().sum(),
        })
    }

    /// Lo que ventas necesita para calcular el cobro de cada inscripción con pedido: su ítem, la separación del evento (que se
    /// lee una vez) y el límite de pago de la inscripción.
    async fn preguntas_de_cobro(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        filas: &[InscritoLeido],
    ) -> Result<Vec<PreguntaDeCobro>, ErrorDeEventos> {
        if filas.iter().all(|f| f.pedido_item.is_none()) {
            return Ok(Vec::new());
        }
        let separacion = self
            .eventos
            .evento(empresa, producto)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?
            .porcentaje_separacion;
        Ok(filas
            .iter()
            .filter_map(|f| {
                f.pedido_item.map(|item| PreguntaDeCobro {
                    item,
                    porcentaje_separacion: separacion,
                    limite_pago: f.limite_pago,
                })
            })
            .collect())
    }

    /// Une las inscripciones leídas con sus contactos y sus cobros: dos viajes para todas, no uno por inscripción.
    async fn con_contacto_y_cobro(
        &self,
        empresa: EmpresaId,
        producto: ProductoId,
        filas: Vec<InscritoLeido>,
    ) -> Result<Vec<InscritoVista>, ErrorDeEventos> {
        let contactos: Vec<ContactoId> = filas.iter().map(|f| f.contacto).collect();
        let preguntas = self.preguntas_de_cobro(empresa, producto, &filas).await?;
        let personas = if contactos.is_empty() {
            Vec::new()
        } else {
            self.contactos.de_ids(empresa, &contactos).await?
        };
        let cobros = if preguntas.is_empty() {
            Vec::new()
        } else {
            self.cobros
                .de_items(empresa, &preguntas, self.entorno.ahora())
                .await?
        };
        let personas: HashMap<_, _> = personas.iter().map(|c| (c.id, contacto_vista(c))).collect();
        let cobros: HashMap<_, _> = cobros.iter().map(|c| (c.item, cobro_vista(c))).collect();
        Ok(filas
            .into_iter()
            .map(|f| InscritoVista {
                id: f.id,
                fecha: f.fecha,
                codigo: f.codigo,
                estado: f.estado,
                acompanantes: f.acompanantes,
                limite_pago: f.limite_pago,
                registrada_en: f.registrada_en,
                llegada_en: f.llegada_en,
                en_grupo_en: f.en_grupo_en,
                contacto: personas.get(&f.contacto).cloned(),
                cobro: f.pedido_item.and_then(|i| cobros.get(&i).cloned()),
            })
            .collect())
    }

    /// Los inscritos de un evento con su persona, su saldo, su estado y su etapa de cobranza.
    pub async fn inscritos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<InscritoVista>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosVer, false)
            .await?;
        producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let filas = self.inscritos.de_evento(empresa, producto, limite).await?;
        self.con_contacto_y_cobro(empresa, producto, filas).await
    }

    /// La lista de espera de un evento con la posición de cada uno en la cola.
    pub async fn lista_de_espera(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<EsperaVista>, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosVer, false)
            .await?;
        producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let filas = self.espera.de_evento(empresa, producto, limite).await?;
        let mut vistas = ordenar_cola(filas, self.entorno.ahora())?;
        let ids: Vec<ContactoId> = vistas.iter().map(|v| v.contacto_id).collect();
        if !ids.is_empty() {
            let personas: HashMap<_, _> = self
                .contactos
                .de_ids(empresa, &ids)
                .await?
                .iter()
                .map(|c| (c.id, contacto_vista(c)))
                .collect();
            for v in &mut vistas {
                v.contacto = personas.get(&v.contacto_id).cloned();
            }
        }
        Ok(vistas)
    }

    /// La puerta: el contador de todo el evento y lo que coincide con lo escrito. La búsqueda sale por código de entrada
    /// («tal 1»), o por nombre, DNI o últimos dígitos del teléfono (eso lo resuelve contactos). Sin texto, todos.
    pub async fn puerta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        texto: &str,
        limite: Limite,
    ) -> Result<PuertaVista, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::CheckinRegistrar, false)
            .await?;
        producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let contador = self.inscritos.contador(empresa, producto).await?;
        let texto = texto.trim();
        let filas = if texto.is_empty() {
            self.inscritos.de_evento(empresa, producto, limite).await?
        } else {
            let codigo = CodigoEntrada::leer(texto).ok().map(|c| c.to_string());
            let personas = self
                .contactos
                .buscar(empresa, texto, MAX_CONTACTOS_BUSCADOS)
                .await?;
            self.inscritos
                .de_puerta(empresa, producto, codigo.as_deref(), &personas, limite)
                .await?
        };
        let inscritos = self.con_contacto_y_cobro(empresa, producto, filas).await?;
        Ok(PuertaVista {
            llegaron: contador.llegaron,
            esperados: contador.esperados,
            inscritos,
        })
    }
}
