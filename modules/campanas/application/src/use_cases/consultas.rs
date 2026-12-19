//! Las consultas de campañas (`campanas:ver`): la lista y la ficha de una campaña con su landing y sus seis pasos calculados.
//! Leen vistas con [`LeerCampanas`]; la marca de cada campaña sale de su producto (ventas) y filtra lo que la persona ve.

use super::error::ErrorDeCampanas;
use super::vista::{PasosVistos, pasos_de};
use crate::acceso::{Uso, decidir, marca_visible};
use crate::ports::FiltroCampanas;
use crate::ports::{
    ConsultaEmpresa, LeerAnuncios, LeerCampanas, LeerMarcasVisibles, LeerProductos, VistaCampana,
    VistaLanding,
};
use crate::systeme::{AnalizarSubidas, Informe, inspeccionar};
use kernel::{Actor, CampanaId, EmpresaId, Limite, MarcaId, Pagina, Permiso};
use std::future::Future;
use uuid::Uuid;

/// El avance usa las seis condiciones de la ficha y se calcula solo para las campañas visibles.
pub struct ResumenCampana {
    pub campana: VistaCampana,
    pub marca: MarcaId,
    pub pasos_hechos: u8,
    pub accion_pendiente: Option<&'static str>,
}

/// Una campaña con su marca, su landing y sus pasos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ficha {
    pub campana: VistaCampana,
    pub marca: MarcaId,
    pub landing: Option<VistaLanding>,
    pub pasos: Option<PasosVistos>,
    pub contactos_unicos: Option<i64>,
}

/// Las consultas que ofrece campañas a su adaptador HTTP.
pub trait ConsultasCampanas: Send + Sync {
    /// Devuelve solo los hallazgos del archivo y la ronda de la ficha vigente.
    fn revision(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> impl Future<Output = Result<Informe, ErrorDeCampanas>> + Send;
    /// Entrega el último montaje aprobado incluso mientras se prepara otra edición.
    fn html_final(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        fragmento: bool,
    ) -> impl Future<Output = Result<Vec<u8>, ErrorDeCampanas>> + Send;
    /// Las campañas de las marcas que la persona ve, de la más nueva a la más vieja, con cursor.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroCampanas,
        despues: Option<Uuid>,
        limite: Limite,
    ) -> impl Future<Output = Result<Pagina<ResumenCampana, Uuid>, ErrorDeCampanas>> + Send;

    /// La ficha sin atribución para los pasos y la respuesta de los comandos.
    fn ficha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Ficha, ErrorDeCampanas>> + Send;

    /// La ficha de una campaña junto con el total de contactos de todos sus canales.
    fn ficha_con_atribucion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Ficha, ErrorDeCampanas>> + Send;
}

/// Implementa [`ConsultasCampanas`] sobre sus puertos de lectura.
pub struct ServicioConsultasCampanas<L, E, M, P, A, S, F> {
    pub archivos: F,
    pub leer: L,
    pub empresas: E,
    pub marcas: M,
    pub productos: P,
    pub anuncios: A,
    pub atribucion: S,
}

impl<L, E, M, P, A, S, F> ConsultasCampanas for ServicioConsultasCampanas<L, E, M, P, A, S, F>
where
    F: AnalizarSubidas,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    S: crate::ports::LeerAtribucion,
{
    /// La ficha autoriza la empresa y la marca antes de leer un solo archivo o hallazgo.
    async fn revision(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> Result<Informe, ErrorDeCampanas> {
        let ficha = self.ficha(actor, empresa, c).await?;
        let (Some(l), Some(p)) = (ficha.landing, ficha.pasos) else {
            return Err(ErrorDeCampanas::NoExiste);
        };
        let hallazgos = match (l.archivo, l.revisada_en) {
            (Some(archivo), Some(ronda)) => self.leer.hallazgos(empresa, c, archivo, ronda).await?,
            _ => vec![],
        };
        let opciones = if l.origen.as_deref() == Some("subida") && l.archivo.is_some() {
            inspeccionar(&self.archivos, empresa, &l, false).await?.opciones()
        } else {
            vec![]
        };
        Ok(Informe {
            estado: l.revision_estado,
            al_dia: l.revision_huella.as_ref() == Some(&p.huella),
            hallazgos,
            opciones,
            fechas: l.agenda,
        })
    }

    /// La última aprobación enlaza el archivo original con la configuración usada también en la página pública.
    async fn html_final(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        fragmento: bool,
    ) -> Result<Vec<u8>, ErrorDeCampanas> {
        let l = self
            .ficha(actor, empresa, c)
            .await?
            .landing
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let (Some(id), Some(m)) = (l.archivo_aprobado, l.montaje) else {
            return Err(ErrorDeCampanas::NoExiste);
        };
        let (bytes, tipo) = self
            .archivos
            .leer(empresa, id)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let ruta = if fragmento { "fragmento" } else { "index.html" };
        self.archivos
            .montar(bytes, tipo, m, ruta.into(), false)
            .await?
            .map(|(b, _)| b)
            .ok_or(ErrorDeCampanas::NoExiste)
    }

    /// Resuelve de una vez los productos visibles antes de paginar. Las marcas ocultas no consumen el límite.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroCampanas,
        despues: Option<Uuid>,
        limite: Limite,
    ) -> Result<Pagina<ResumenCampana, Uuid>, ErrorDeCampanas> {
        let visibles = decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::CampanasVer,
            Uso::Consulta,
        )
        .await?;
        let productos = self.leer.productos_de_campanas(empresa).await?;
        let marcas: std::collections::BTreeMap<_, _> = self
            .productos
            .marcas_de(empresa, &productos)
            .await?
            .into_iter()
            .filter(|(_, m)| visibles.permite(*m) && filtro.marca.is_none_or(|marca| marca == *m))
            .collect();
        let permitidos: Vec<_> = marcas.keys().copied().collect();
        let filas = self
            .leer
            .listar(
                empresa,
                &permitidos,
                &filtro,
                despues,
                i64::from(limite.valor()) + 1,
            )
            .await?;
        let con_marca = filas
            .into_iter()
            .filter_map(|c| {
                let marca = *marcas.get(&c.producto)?;
                Some((c, marca))
            })
            .collect();
        let pagina = Pagina::desde_filas(con_marca, limite, |(c, _)| c.id.valor());
        let ids: Vec<_> = pagina.datos.iter().map(|(c, _)| c.id.valor()).collect();
        let mut landings = self.leer.landings(empresa, &ids).await?;
        let productos: std::collections::BTreeMap<_, _> = pagina
            .datos
            .iter()
            .map(|(c, _)| (c.id.valor(), c.producto))
            .collect();
        let subidas: Vec<_> = landings
            .iter()
            .filter(|(_, l)| l.origen.as_deref() == Some("subida"))
            .filter_map(|(id, _)| productos.get(id).copied())
            .collect();
        if !subidas.is_empty() {
            let agendas = self.productos.agendas(empresa, &subidas).await?;
            for (id, l) in &mut landings {
                if let Some(agenda) = productos.get(id).and_then(|p| agendas.get(p)) {
                    l.agenda.clone_from(agenda);
                }
            }
        }
        let pixeles = if landings.is_empty() {
            Vec::new()
        } else {
            self.anuncios.cuentas_con_pixel(empresa).await?
        };
        let datos = pagina
            .datos
            .into_iter()
            .map(|(campana, marca)| {
                let actual = landings
                    .iter()
                    .find(|(id, _)| *id == campana.id.valor())
                    .map_or(1, |(_, l)| {
                        let con_pixel = campana.cuenta.is_some_and(|id| pixeles.contains(&id));
                        pasos_de(&campana, l, con_pixel).pasos.actual
                    });
                let pasos_hechos = actual - 1;
                let accion_pendiente = campanas_domain::PASOS
                    .get(usize::from(pasos_hechos))
                    .map(|(_, clave)| *clave);
                ResumenCampana {
                    campana,
                    marca,
                    pasos_hechos,
                    accion_pendiente,
                }
            })
            .collect();
        Ok(Pagina {
            datos,
            siguiente: pagina.siguiente,
        })
    }

    /// La campaña (de una marca visible), su landing y sus pasos calculados.
    async fn ficha(&self, actor: &Actor, empresa: EmpresaId, c: CampanaId) -> Result<Ficha, ErrorDeCampanas> {
        let visibles = decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::CampanasVer,
            Uso::Consulta,
        )
        .await?;
        let campana = self
            .leer
            .campana(empresa, c)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let marca = marca_visible(&self.productos, &visibles, empresa, campana.producto).await?;
        let mut landing = self.leer.landing(empresa, c).await?;
        if let Some(l) = landing.as_mut() {
            crate::systeme::cargar_agenda(&self.productos, empresa, &campana, l).await?;
        }
        let pixel_de_cuenta = match campana.cuenta {
            Some(cuenta) => self
                .anuncios
                .cuenta(empresa, cuenta)
                .await?
                .is_some_and(|c| c.pixel.is_some()),
            None => false,
        };
        let pasos = landing.as_ref().map(|l| pasos_de(&campana, l, pixel_de_cuenta));
        Ok(Ficha {
            campana,
            marca,
            landing,
            pasos,
            contactos_unicos: None,
        })
    }

    /// Consulta seguimiento solo después de validar la empresa, el permiso y la marca de la ficha.
    async fn ficha_con_atribucion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Ficha, ErrorDeCampanas> {
        let mut ficha = self.ficha(actor, empresa, campana).await?;
        ficha.contactos_unicos = Some(
            self.atribucion
                .contactos_unicos(empresa, ficha.marca, campana)
                .await?,
        );
        Ok(ficha)
    }
}
