//! Consultas a otros módulos por su API pública, nunca por sus tablas (ARCH-04): empresas (estado), usuarios (marcas que ve una
//! persona), ventas (la marca de cada producto), anuncios (cuenta y Pixel) y archivos (guardar y leer la página).

use anuncios_api::{ConsultaAnuncios, CuentaAnunciosId, RecursoId};
use archivos_api::{ArchivoId, ErrorGuardarArchivo, GuardarArchivo, LeerArchivo};
use campanas_application::{
    ArchivosDePagina, ConsultaEmpresa, CuentaDeCampana, ErrorArchivo, EstadoEmpresa, LeerAnuncios,
    LeerMarcasVisibles, LeerProductos, PixelDeCampana,
};
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;
use uuid::Uuid;
use ventas_api::{ConsultaVentas, ErrorVentasApi, ProductoId};

/// El estado de la empresa con [`ConsultaEmpresas::estado`].
pub struct EmpresasPorApi<C>(pub Arc<C>);

impl<C: ConsultaEmpresas> ConsultaEmpresa for EmpresasPorApi<C> {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.estado(empresa).await?.map(|e| match e {
            EstadoEmpresaPublico::Activa => EstadoEmpresa::Activa,
            EstadoEmpresaPublico::Suspendida => EstadoEmpresa::Suspendida,
        }))
    }
}

/// Las marcas de una persona con [`ConsultaPersonas::marcas_visibles`].
pub struct MarcasVisiblesDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesDeUsuarios<P> {
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }
}

/// La marca de cada producto con [`ConsultaVentas::productos_de_ids`] (un viaje).
pub struct ProductosPorApi<V, S>(pub Arc<V>, pub S);

impl<V: ConsultaVentas, S: eventos_api::LeerSesiones> LeerProductos for ProductosPorApi<V, S> {
    /// Conserva los identificadores de la agenda y convierte el día de presentación a la hora peruana.
    async fn agendas(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> Result<campanas_application::systeme::Agendas, ErrorAlmacen> {
        let lima = time::UtcOffset::from_hms(-5, 0, 0).map_err(|_| ErrorAlmacen::NoDisponible)?;
        let mut agendas = campanas_application::systeme::Agendas::new();
        for (producto, id, t) in self.1.agendas(empresa, productos).await? {
            agendas.entry(producto).or_default().push((id, t.to_offset(lima)));
        }
        Ok(agendas)
    }

    async fn marcas_de(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> Result<Vec<(Uuid, MarcaId)>, ErrorAlmacen> {
        let ids: Vec<ProductoId> = productos.iter().copied().map(ProductoId::desde).collect();
        let leidos = self
            .0
            .productos_de_ids(empresa, &ids)
            .await
            .map_err(|e| match e {
                ErrorVentasApi::Almacen(a) => a,
                otro => ErrorAlmacen::Interno(format!("ventas: {otro}")),
            })?;
        Ok(leidos.into_iter().map(|p| (p.id.valor(), p.marca)).collect())
    }
}

/// La cuenta y el Pixel con [`ConsultaAnuncios`].
pub struct AnunciosPorApi<A>(pub Arc<A>);

impl<A: ConsultaAnuncios> LeerAnuncios for AnunciosPorApi<A> {
    /// Usa la consulta agrupada de anuncios para todas las campañas de la página.
    async fn cuentas_con_pixel(&self, empresa: EmpresaId) -> Result<Vec<Uuid>, ErrorAlmacen> {
        Ok(self
            .0
            .cuentas_con_pixel(empresa)
            .await?
            .into_iter()
            .map(CuentaAnunciosId::valor)
            .collect())
    }

    async fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: Uuid,
    ) -> Result<Option<CuentaDeCampana>, ErrorAlmacen> {
        Ok(self
            .0
            .cuenta(empresa, CuentaAnunciosId::desde(cuenta))
            .await?
            .map(|c| CuentaDeCampana {
                conectada: c.conectada,
                pixel: c.pixel.map(RecursoId::valor),
            }))
    }

    /// Consulta ambas referencias en anuncios y conserva la marca para autorizar el Pixel del registro.
    async fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: Uuid,
        seleccion: Option<Uuid>,
    ) -> Result<Option<(Uuid, Option<MarcaId>)>, ErrorAlmacen> {
        Ok(self
            .0
            .pixel_de_registro(
                empresa,
                CuentaAnunciosId::desde(cuenta),
                seleccion.map(RecursoId::desde),
            )
            .await?
            .map(|(id, marca)| (id.valor(), marca)))
    }

    async fn pixel(&self, empresa: EmpresaId, recurso: Uuid) -> Result<Option<PixelDeCampana>, ErrorAlmacen> {
        Ok(self
            .0
            .pixel(empresa, RecursoId::desde(recurso))
            .await?
            .map(|p| PixelDeCampana {
                marca: p.marca,
                id_meta: p.id_meta,
            }))
    }
}

/// Guarda y lee la página con [`GuardarArchivo`] y [`LeerArchivo`] de `archivos`.
pub struct ArchivosPorApi<G, L> {
    pub guardar: Arc<G>,
    pub leer: Arc<L>,
}

impl<G: GuardarArchivo, L: LeerArchivo> ArchivosDePagina for ArchivosPorApi<G, L> {
    /// Valida antes de delegar el guardado al servicio común de archivos.
    async fn validar_subida(&self, bytes: Vec<u8>, tipo: &'static str) -> Result<Vec<u8>, ErrorArchivo> {
        crate::validar_subida(bytes, tipo).await
    }

    async fn guardar_pagina(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo: &'static str,
        subido_por: Option<UsuarioId>,
    ) -> Result<Uuid, ErrorArchivo> {
        match self
            .guardar
            .guardar(empresa, bytes, tipo, subido_por.map(UsuarioId::valor))
            .await
        {
            Ok(id) => Ok(id.valor()),
            Err(ErrorGuardarArchivo::Invalido(m)) => Err(ErrorArchivo::Invalido(m)),
            Err(ErrorGuardarArchivo::Almacen(a)) => Err(ErrorArchivo::Almacen(a)),
            Err(otro) => Err(ErrorArchivo::Almacen(ErrorAlmacen::Interno(format!(
                "archivos: {otro}"
            )))),
        }
    }

    /// Lee bajo la empresa y verifica fuera del ejecutor asíncrono las huellas y el formulario publicado.
    async fn regla_de_paquete(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
        codigo: String,
        preguntas: &[campanas_domain::Pregunta],
        respondidas: Vec<Uuid>,
    ) -> Option<(bool, Option<i16>)> {
        let (contenido, huella) = self
            .leer
            .leer_con_huella(empresa, ArchivoId::desde(archivo))
            .await
            .ok()??;
        if contenido.tipo_mime != "application/zip" {
            return None;
        }
        let preguntas = preguntas.to_vec();
        tokio::task::spawn_blocking(move || {
            crate::historial::comprobar(contenido.bytes, &huella, &codigo, &preguntas, &respondidas)
        })
        .await
        .ok()?
    }

    /// La lista de páginas permitidas se aplica incluso cuando se ha firmado el enlace.
    fn recurso(&self, bytes: Vec<u8>, tipo: String, ruta: &str) -> Option<(Vec<u8>, String)> {
        crate::recurso_web(bytes, tipo, ruta)
    }

    async fn leer(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
    ) -> Result<Option<(Vec<u8>, String)>, ErrorAlmacen> {
        Ok(self
            .leer
            .leer(empresa, ArchivoId::desde(archivo))
            .await?
            .map(|c| (c.bytes, c.tipo_mime)))
    }
}

/// El total de contactos por campaña lo calcula seguimiento sobre sus leads.
pub struct AtribucionPorApi<S>(pub Arc<S>);

impl<S: seguimiento_api::AtribucionCampana> campanas_application::ports::LeerAtribucion
    for AtribucionPorApi<S>
{
    /// Solicita el total de la campaña y la marca autorizadas.
    async fn contactos_unicos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        campana: kernel::CampanaId,
    ) -> Result<i64, ErrorAlmacen> {
        self.0.contactos_unicos(empresa, marca, campana).await
    }
}
