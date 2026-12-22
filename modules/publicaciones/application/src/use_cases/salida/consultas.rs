//! Las consultas de aprobar y publicar (CQRS ligero, 023-R20): la salida de una publicación con el motivo por el que pasa por
//! Coordinación, el calendario de una semana con los choques marcados (solo aviso, P6-A), lo que no salió, las reglas y las
//! métricas. Comprueban `publicaciones:ver` y las marcas que ve la persona, y leen vistas por [`LeerSalidas`], sin entidades ni
//! puertos de escritura. Implementan [`ConsultasSalida`].

use super::acceso::exigir;
use crate::ports::inbound::salida::{
    ConsultasSalida, CuentaVista, DIAS_DE_CALENDARIO, ErrorSalida, SalidaConMotivo,
};
use crate::ports::outbound::{
    DestinoId, EstadoDeEmpresa, FilaCalendario, LeerCanales, LeerMarcasVisibles, LeerSalidas, MetricaVista,
    PublicacionId, ZonaDeEmpresa,
};
use crate::use_cases::marcas_del_actor::marcas_del_actor;
use kernel::{Actor, EmpresaId, Limite, MarcasVisibles, Permiso};
use publicaciones_domain::{ReglasAprobacion, Ubicacion, motivo_de_aprobacion};
use time::{Duration, OffsetDateTime};

/// Las consultas, genéricas sobre la lectura, el estado y la zona de la empresa, los canales y las marcas visibles (DIP).
pub struct ServicioConsultasSalida<L, E, C, V> {
    lectura: L,
    empresas: E,
    canales: C,
    visibles: V,
}

impl<L, E, C, V> ServicioConsultasSalida<L, E, C, V>
where
    L: LeerSalidas,
    E: EstadoDeEmpresa + ZonaDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
{
    /// Arma las consultas con su lectura, la empresa (estado y zona), los canales y las marcas que ve cada persona.
    pub fn nuevo(lectura: L, empresas: E, canales: C, visibles: V) -> Self {
        Self {
            lectura,
            empresas,
            canales,
            visibles,
        }
    }

    /// El permiso de ver publicaciones y las marcas que ve el actor.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<MarcasVisibles, ErrorSalida> {
        exigir(&self.empresas, actor, empresa, Permiso::PublicacionesVer).await?;
        Ok(marcas_del_actor(&self.visibles, actor, empresa).await?)
    }

    /// Las reglas guardadas con sus valores efectivos.
    async fn reglas_de(&self, empresa: EmpresaId) -> Result<ReglasAprobacion, ErrorSalida> {
        let (revisar_todo, filas) = self.lectura.reglas(empresa).await?;
        ReglasAprobacion::desde_guardado(revisar_todo, filas.iter().map(|(f, r)| (f.as_str(), *r))).map_err(
            |e| ErrorSalida::Invalido {
                campo: "reglas",
                motivo: e.to_string(),
            },
        )
    }
}

impl<L, E, C, V> ConsultasSalida for ServicioConsultasSalida<L, E, C, V>
where
    L: LeerSalidas,
    E: EstadoDeEmpresa + ZonaDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
{
    /// Las cuentas con [`LeerCanales::de_empresa`], sin WhatsApp (ahí no se publica) ni las de marcas que la persona no ve.
    async fn cuentas(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<CuentaVista>, ErrorSalida> {
        let marcas = self.para_leer(actor, empresa).await?;
        let canales = self.canales.de_empresa(empresa).await?;
        Ok(canales
            .into_iter()
            .filter(|c| c.marca.is_none_or(|m| marcas.permite(m)))
            .filter_map(|c| {
                c.red.map(|red| CuentaVista {
                    id: c.id,
                    marca: c.marca,
                    red,
                    nombre: c.nombre,
                    conectada: c.conectado,
                    ubicaciones: Ubicacion::de_red(red),
                })
            })
            .collect())
    }

    /// La salida con [`LeerSalidas::salida`] y su motivo de aprobación con las reglas y los canales de sus destinos vigentes.
    async fn salida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
    ) -> Result<SalidaConMotivo, ErrorSalida> {
        let marcas = self.para_leer(actor, empresa).await?;
        let zona = self.empresas.zona_horaria(empresa).await?;
        let salida = self
            .lectura
            .salida(empresa, publicacion, &marcas, &zona)
            .await?
            .ok_or(ErrorSalida::NoExiste)?;
        let reglas = self.reglas_de(empresa).await?;
        let mut requieren = Vec::new();
        for d in salida.destinos.iter().filter(|d| d.estado != "cancelada") {
            requieren.push(
                self.canales
                    .canal(empresa, d.canal)
                    .await?
                    .is_some_and(|c| c.requiere_autorizacion),
            );
        }
        Ok(SalidaConMotivo {
            motivo_de_aprobacion: motivo_de_aprobacion(&reglas, &salida.formato, requieren),
            salida,
            zona_horaria: zona,
        })
    }

    /// El calendario con [`LeerSalidas::calendario`]: `hasta` después de `desde` y a lo más una semana (si no, 422).
    async fn calendario(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        desde: OffsetDateTime,
        hasta: OffsetDateTime,
        limite: Limite,
    ) -> Result<Vec<FilaCalendario>, ErrorSalida> {
        if hasta <= desde || hasta - desde > Duration::days(DIAS_DE_CALENDARIO) {
            return Err(ErrorSalida::Invalido {
                campo: "hasta",
                motivo: format!("debe ser posterior a desde y a lo más {DIAS_DE_CALENDARIO} días después"),
            });
        }
        let marcas = self.para_leer(actor, empresa).await?;
        let zona = self.empresas.zona_horaria(empresa).await?;
        Ok(self
            .lectura
            .calendario(empresa, desde, hasta, &marcas, &zona, limite)
            .await?)
    }

    /// Lo que no salió con [`LeerSalidas::no_salieron`].
    async fn no_salieron(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        limite: Limite,
    ) -> Result<Vec<FilaCalendario>, ErrorSalida> {
        let marcas = self.para_leer(actor, empresa).await?;
        let zona = self.empresas.zona_horaria(empresa).await?;
        Ok(self.lectura.no_salieron(empresa, &marcas, &zona, limite).await?)
    }

    /// Las reglas con sus valores efectivos.
    async fn reglas(&self, actor: &Actor, empresa: EmpresaId) -> Result<ReglasAprobacion, ErrorSalida> {
        self.para_leer(actor, empresa).await?;
        self.reglas_de(empresa).await
    }

    /// Las cifras de un destino con [`LeerSalidas::metricas`]; el ajeno o de una marca que no se ve, 404.
    async fn metricas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        destino: DestinoId,
    ) -> Result<Vec<MetricaVista>, ErrorSalida> {
        let marcas = self.para_leer(actor, empresa).await?;
        self.lectura
            .metricas(empresa, destino, &marcas)
            .await?
            .ok_or(ErrorSalida::NoExiste)
    }
}
