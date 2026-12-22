//! Los puertos de salida de eventos sobre la base de mentira: empresa, marcas, hora, contactos, ventas, plantillas y todo lo de
//! escritura. Cada método de escritura aplica las reglas del dominio bajo un solo candado, así que es todo o nada.

use super::Memoria;
use eventos_api::ProductoId;
use eventos_application::{
    CobroLeido, CompraPosterior, ConsultaEmpresa, ContactoLeido, DevolucionLeida, EstadoEmpresa, LeerCobros,
    LeerCompras, LeerContactos, LeerDevoluciones, LeerMarcasVisibles, LeerProductos, PreguntaDeCobro,
    ProductoLeido, Reloj, ResolverPlantillas,
};
use eventos_domain::MomentoRecordatorio;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite, MarcasVisibles, PlantillaId, UsuarioId};
use time::OffsetDateTime;

impl ConsultaEmpresa for Memoria {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        let e = self.estado();
        Ok(
            match (e.empresas.contains(&empresa), e.suspendidas.contains(&empresa)) {
                (false, _) => None,
                (true, true) => Some(EstadoEmpresa::Suspendida),
                (true, false) => Some(EstadoEmpresa::Activa),
            },
        )
    }
}

impl LeerMarcasVisibles for Memoria {
    async fn marcas_visibles(
        &self,
        _empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(self
            .estado()
            .marcas
            .get(&usuario)
            .cloned()
            .unwrap_or(MarcasVisibles::Todas))
    }
}

impl Reloj for Memoria {
    fn ahora(&self) -> OffsetDateTime {
        self.estado().ahora.unwrap_or(OffsetDateTime::UNIX_EPOCH)
    }
}

impl LeerContactos for Memoria {
    async fn de_ids(
        &self,
        _empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> Result<Vec<ContactoLeido>, ErrorAlmacen> {
        let mut e = self.estado();
        e.viajes_contactos += 1;
        Ok(e.contactos
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect())
    }

    async fn buscar(
        &self,
        _empresa: EmpresaId,
        texto: &str,
        limite: u16,
    ) -> Result<Vec<ContactoId>, ErrorAlmacen> {
        let e = self.estado();
        let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
        let solo_digitos = !digitos.is_empty() && digitos.len() == texto.trim().len();
        let minusculas = texto.trim().to_lowercase();
        Ok(e.contactos
            .iter()
            .filter(|c| {
                if solo_digitos {
                    c.dni.as_deref().is_some_and(|d| d.contains(&digitos))
                        || c.telefono.as_deref().is_some_and(|t| t.ends_with(&digitos))
                } else {
                    c.nombre.to_lowercase().contains(&minusculas)
                }
            })
            .map(|c| c.id)
            .take(usize::from(limite))
            .collect())
    }
}

impl ResolverPlantillas for Memoria {
    async fn de_momento(
        &self,
        _empresa: EmpresaId,
        momento: MomentoRecordatorio,
    ) -> Result<Option<PlantillaId>, ErrorAlmacen> {
        Ok(self.estado().plantillas.get(momento.como_texto()).copied())
    }
}

impl LeerProductos for Memoria {
    async fn de_ids(
        &self,
        _empresa: EmpresaId,
        ids: &[ProductoId],
    ) -> Result<Vec<ProductoLeido>, ErrorAlmacen> {
        Ok(self
            .estado()
            .productos
            .iter()
            .filter(|p| ids.contains(&p.id))
            .cloned()
            .collect())
    }

    async fn de_eventos_visibles(
        &self,
        _empresa: EmpresaId,
        marcas: &MarcasVisibles,
    ) -> Result<Vec<ProductoLeido>, ErrorAlmacen> {
        Ok(self
            .estado()
            .productos
            .iter()
            .filter(|p| marcas.permite(p.marca))
            .cloned()
            .collect())
    }
}

impl LeerCobros for Memoria {
    async fn de_items(
        &self,
        _empresa: EmpresaId,
        preguntas: &[PreguntaDeCobro],
        _ahora: OffsetDateTime,
    ) -> Result<Vec<CobroLeido>, ErrorAlmacen> {
        let mut e = self.estado();
        e.viajes_cobros += 1;
        Ok(preguntas
            .iter()
            .filter_map(|p| e.cobros.get(&p.item).cloned())
            .collect())
    }
}

impl LeerDevoluciones for Memoria {
    /// Como ventas: las de eventos de las marcas que se ven, primero la que más espera y hasta el límite.
    async fn por_aprobar(
        &self,
        _empresa: EmpresaId,
        marcas: &MarcasVisibles,
        limite: Limite,
    ) -> Result<Vec<DevolucionLeida>, ErrorAlmacen> {
        let e = self.estado();
        let marca_de = |producto: ProductoId| e.productos.iter().find(|p| p.id == producto).map(|p| p.marca);
        let mut suyas: Vec<_> = e
            .devoluciones
            .iter()
            .filter(|d| marca_de(d.producto).is_some_and(|m| marcas.permite(m)))
            .cloned()
            .collect();
        suyas.sort_by_key(|d| d.solicitado_en);
        suyas.truncate(usize::from(limite.valor()));
        Ok(suyas)
    }
}

impl LeerCompras for Memoria {
    async fn compraron_despues(
        &self,
        _empresa: EmpresaId,
        preguntas: &[CompraPosterior],
    ) -> Result<Vec<CompraPosterior>, ErrorAlmacen> {
        let e = self.estado();
        Ok(preguntas
            .iter()
            .filter(|p| e.compras_posteriores.contains(&(p.evento, p.contacto)))
            .copied()
            .collect())
    }
}
