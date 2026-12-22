//! Lo que eventos pide a otros módulos por su API pública (ARCH-04), sin leer sus tablas: productos, cobros y compras (ventas),
//! contactos (contactos), las marcas que ve una persona (usuarios) y la plantilla de cada recordatorio (conversaciones, todavía
//! sin asignación: el recordatorio se guarda sin plantilla, aclarado 18 de la spec 020).

use contactos_api::{
    ConsultaContactos, ContactoResumen, ErrorBuscarContactos, ErrorResumenes, MAX_BUSQUEDA, MAX_RESUMENES,
};
use eventos_api::{PagoId, PedidoId, PedidoItemId, ProductoId, ReembolsoId};
use eventos_application::{
    CobroLeido, CompraPosterior, ContactoLeido, DevolucionLeida, ExcepcionLeida, LeerCobros, LeerCompras,
    LeerContactos, LeerDevoluciones, LeerMarcasVisibles, LeerProductos, Moneda, PagoLeido, PreguntaDeCobro,
    ProductoLeido, ResolverPlantillas,
};
use eventos_domain::MomentoRecordatorio;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, PlantillaId, UsuarioId};
use time::OffsetDateTime;
use usuarios_api::ConsultaPersonas;
use ventas_api::{ConsultaVentas, ErrorVentasApi};

/// El tipo de producto de un evento en ventas.
const TIPO_EVENTO: &str = "evento";

/// Un error de la API de ventas en una lectura: la base caída sigue siendo eso; lo demás no debería pasar al leer.
fn de_ventas(e: ErrorVentasApi) -> ErrorAlmacen {
    match e {
        ErrorVentasApi::Almacen(a) => a,
        otro => ErrorAlmacen::Interno(format!("ventas respondió {otro}")),
    }
}

/// `PEN` o `USD` de ventas a la moneda de eventos; otra cosa no la admite la base.
fn moneda(texto: &str) -> Result<Moneda, ErrorAlmacen> {
    match texto {
        "PEN" => Ok(Moneda::Pen),
        "USD" => Ok(Moneda::Usd),
        otra => Err(ErrorAlmacen::Interno(format!("moneda desconocida: {otra}"))),
    }
}

/// Las marcas que se ven, como se las pide a ventas: `None` son todas. Es [`MarcasVisibles::como_filtro`] con ids tipados.
fn marcas_de(visibles: &MarcasVisibles) -> Option<Vec<MarcaId>> {
    visibles
        .como_filtro()
        .map(|ids| ids.into_iter().map(MarcaId::desde).collect())
}

/// Un producto de ventas como lo muestra eventos.
fn producto(p: ventas_api::ProductoLeido) -> Result<ProductoLeido, ErrorAlmacen> {
    Ok(ProductoLeido {
        id: ProductoId::desde(p.id.valor()),
        marca: p.marca,
        nombre: p.nombre,
        precio_centavos: p.precio_centimos,
        moneda: moneda(&p.moneda)?,
        estado: p.estado,
    })
}

/// Productos, cobros y compras de eventos con la API de ventas ([`ConsultaVentas`]).
#[derive(Clone)]
pub struct VentasPorApi<V>(pub V);

impl<V: ConsultaVentas> LeerProductos for VentasPorApi<V> {
    /// Llama a [`ConsultaVentas::productos_de_ids`]; los que no son eventos no vienen.
    async fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> Result<Vec<ProductoLeido>, ErrorAlmacen> {
        let ids: Vec<ventas_api::ProductoId> = ids
            .iter()
            .map(|p| ventas_api::ProductoId::desde(p.valor()))
            .collect();
        let leidos = self.0.productos_de_ids(empresa, &ids).await.map_err(de_ventas)?;
        leidos
            .into_iter()
            .filter(|p| p.tipo == TIPO_EVENTO)
            .map(producto)
            .collect()
    }

    /// Llama a [`ConsultaVentas::productos_por_marcas`] con el filtro de [`marcas_de`].
    async fn de_eventos_visibles(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
    ) -> Result<Vec<ProductoLeido>, ErrorAlmacen> {
        let leidos = self
            .0
            .productos_por_marcas(empresa, TIPO_EVENTO, marcas_de(marcas).as_deref())
            .await
            .map_err(de_ventas)?;
        leidos.into_iter().map(producto).collect()
    }
}

/// El estado del cobro como texto de las vistas.
fn estado(e: ventas_api::EstadoDeCobro) -> &'static str {
    match e {
        ventas_api::EstadoDeCobro::Pendiente => "pendiente",
        ventas_api::EstadoDeCobro::Parcial => "parcial",
        ventas_api::EstadoDeCobro::Vencido => "vencido",
        ventas_api::EstadoDeCobro::Pagado => "pagado",
    }
}

/// La etapa de cobranza como texto de las vistas.
fn etapa(e: ventas_api::EtapaDeCobranza) -> &'static str {
    match e {
        ventas_api::EtapaDeCobranza::PorEnviar => "por_enviar",
        ventas_api::EtapaDeCobranza::EnlaceEnviado => "enlace_enviado",
        ventas_api::EtapaDeCobranza::Parcial => "parcial",
        ventas_api::EtapaDeCobranza::Vencido => "vencido",
        ventas_api::EtapaDeCobranza::Cobrado => "cobrado",
    }
}

/// El cobro de ventas como lo usan las vistas de eventos.
fn cobro(c: ventas_api::CobroLeido) -> Result<CobroLeido, ErrorAlmacen> {
    let excepcion = c.excepcion.map(|e| match e {
        ventas_api::ExcepcionLeida::Duplicado { pago, monto_centimos } => ExcepcionLeida::Duplicado {
            pago: PagoId::desde(pago.valor()),
            monto_centavos: monto_centimos,
        },
        ventas_api::ExcepcionLeida::MontoDistinto {
            pagado_centimos,
            total_centimos,
        } => ExcepcionLeida::MontoDistinto {
            pagado_centavos: pagado_centimos,
            total_centavos: total_centimos,
        },
        ventas_api::ExcepcionLeida::PedidoAnulado { pagado_centimos } => ExcepcionLeida::PedidoAnulado {
            pagado_centavos: pagado_centimos,
        },
    });
    Ok(CobroLeido {
        item: PedidoItemId::desde(c.item.valor()),
        pedido: PedidoId::desde(c.pedido.valor()),
        moneda: moneda(&c.moneda)?,
        total_centavos: c.total_centimos,
        pagado_centavos: c.pagado_centimos,
        saldo_centavos: c.saldo_centimos,
        estado: estado(c.estado).to_owned(),
        etapa: etapa(c.etapa).to_owned(),
        enlace_enviado: c.enlace_enviado,
        excepcion,
        pagos: c
            .pagos
            .into_iter()
            .map(|p| PagoLeido {
                id: PagoId::desde(p.id.valor()),
                via: p.via,
                monto_centavos: p.monto_centimos,
                estado: p.estado,
                recibido_en: p.recibido_en,
            })
            .collect(),
    })
}

impl<V: ConsultaVentas> LeerCobros for VentasPorApi<V> {
    /// Llama a [`ConsultaVentas::cobros_de_items`]: un viaje para todas las inscripciones.
    async fn de_items(
        &self,
        empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        ahora: OffsetDateTime,
    ) -> Result<Vec<CobroLeido>, ErrorAlmacen> {
        let preguntas: Vec<ventas_api::PreguntaDeCobro> = preguntas
            .iter()
            .map(|p| ventas_api::PreguntaDeCobro {
                item: ventas_api::ItemPedidoId::desde(p.item.valor()),
                porcentaje_separacion: p.porcentaje_separacion,
                limite_pago: p.limite_pago,
            })
            .collect();
        let cobros = self
            .0
            .cobros_de_items(empresa, &preguntas, ahora)
            .await
            .map_err(de_ventas)?;
        cobros.into_iter().map(cobro).collect()
    }
}

impl<V: ConsultaVentas> LeerCompras for VentasPorApi<V> {
    /// Llama a [`ConsultaVentas::compraron_despues`] y devuelve las preguntas que se cumplen.
    async fn compraron_despues(
        &self,
        empresa: EmpresaId,
        preguntas: &[CompraPosterior],
    ) -> Result<Vec<CompraPosterior>, ErrorAlmacen> {
        let a_ventas: Vec<ventas_api::CompraPosterior> = preguntas
            .iter()
            .map(|p| ventas_api::CompraPosterior {
                evento: ventas_api::ProductoId::desde(p.evento.valor()),
                contacto: p.contacto,
                despues_de: p.despues_de,
            })
            .collect();
        let cumplidas = self
            .0
            .compraron_despues(empresa, &a_ventas)
            .await
            .map_err(de_ventas)?;
        Ok(cumplidas
            .into_iter()
            .map(|c| CompraPosterior {
                evento: ProductoId::desde(c.evento.valor()),
                contacto: c.contacto,
                despues_de: c.despues_de,
            })
            .collect())
    }
}

impl<V: ConsultaVentas> LeerDevoluciones for VentasPorApi<V> {
    /// Llama a [`ConsultaVentas::reembolsos_por_aprobar`] con el filtro de [`marcas_de`].
    async fn por_aprobar(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        limite: Limite,
    ) -> Result<Vec<DevolucionLeida>, ErrorAlmacen> {
        let leidas = self
            .0
            .reembolsos_por_aprobar(empresa, marcas_de(marcas).as_deref(), limite)
            .await
            .map_err(de_ventas)?;
        leidas
            .into_iter()
            .map(|r| {
                Ok(DevolucionLeida {
                    id: ReembolsoId::desde(r.id.valor()),
                    pago: PagoId::desde(r.pago.valor()),
                    contacto: r.contacto,
                    producto: ProductoId::desde(r.producto.valor()),
                    evento: r.nombre_producto,
                    monto_centavos: r.monto_centimos,
                    moneda: moneda(&r.moneda)?,
                    motivo: r.motivo,
                    solicitado_por: r.solicitado_por,
                    solicitado_en: r.solicitado_en,
                })
            })
            .collect()
    }
}

/// Un contacto como lo muestra eventos: el documento solo si es un DNI.
fn contacto(r: ContactoResumen) -> ContactoLeido {
    ContactoLeido {
        id: r.id,
        nombre: r.nombre.unwrap_or_default(),
        dni: r.documento.filter(|d| d.tipo == "dni").map(|d| d.numero),
        telefono: r.telefono,
    }
}

/// Los contactos de eventos con la API de contactos ([`ConsultaContactos`]).
#[derive(Clone)]
pub struct ContactosPorApi<C>(pub C);

impl<C: ConsultaContactos> LeerContactos for ContactosPorApi<C> {
    /// Llama a [`ConsultaContactos::resumenes`] por tandas de [`MAX_RESUMENES`]: un viaje por tanda, nunca uno por contacto.
    async fn de_ids(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> Result<Vec<ContactoLeido>, ErrorAlmacen> {
        let mut leidos = Vec::with_capacity(ids.len());
        for tanda in ids.chunks(MAX_RESUMENES) {
            let resumenes = self.0.resumenes(empresa, tanda).await.map_err(|e| match e {
                ErrorResumenes::Almacen(a) => a,
                ErrorResumenes::Demasiados => {
                    ErrorAlmacen::Interno("contactos: tanda demasiado grande".into())
                }
            })?;
            leidos.extend(resumenes.into_iter().map(contacto));
        }
        Ok(leidos)
    }

    /// Llama a [`ConsultaContactos::buscar`] (nombre, DNI o últimos dígitos del teléfono, en una sentencia), con el límite
    /// acotado a [`MAX_BUSQUEDA`]. Un texto que no sirve (más de 100 caracteres o con controles) no encuentra a nadie.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> Result<Vec<ContactoId>, ErrorAlmacen> {
        match self.0.buscar(empresa, texto, limite.min(MAX_BUSQUEDA)).await {
            Ok(encontrados) => Ok(encontrados.into_iter().map(|c| c.id).collect()),
            Err(ErrorBuscarContactos::TextoInvalido) => Ok(Vec::new()),
            Err(ErrorBuscarContactos::Almacen(a)) => Err(a),
        }
    }
}

/// Las marcas que ve una persona con el módulo de usuarios.
#[derive(Clone)]
pub struct MarcasVisiblesDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesDeUsuarios<P> {
    /// Pregunta [`ConsultaPersonas::marcas_visibles`], que ya trae la regla de usuarios.
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }
}

/// La plantilla de cada recordatorio mientras conversaciones no las asigne por momento: ninguna, así que el recordatorio se
/// guarda sin plantilla y la vista dice que falta (aclarado 18 de la spec 020).
#[derive(Clone, Copy, Default)]
pub struct SinPlantillasAsignadas;

impl ResolverPlantillas for SinPlantillasAsignadas {
    /// Siempre `None`.
    async fn de_momento(
        &self,
        _: EmpresaId,
        _: MomentoRecordatorio,
    ) -> Result<Option<PlantillaId>, ErrorAlmacen> {
        Ok(None)
    }
}
