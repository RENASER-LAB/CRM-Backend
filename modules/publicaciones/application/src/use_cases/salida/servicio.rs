//! El servicio de los comandos de aprobar y publicar (spec 023): junta los puertos que usan [`super::decision`],
//! [`super::destinos`] y [`super::reglas`] e implementa [`ComandosSalida`] delegando en ellos. Genérico sobre el almacén, el
//! estado de la empresa, los canales, las marcas visibles y el reloj (DIP): en producción PostgreSQL y las API de los otros
//! módulos; en pruebas, dobles en memoria.

use super::{decision, destinos, reglas};
use crate::ports::inbound::salida::{
    ComandosSalida, DatosAprobacion, DestinoDeEntrada, ErrorSalida, ResultadoSalida,
};
use crate::ports::outbound::{
    CargarReglaRed, CargarSalida, ComandoRepetido, DecidirPublicacion, DestinoId, DestinoVisto,
    EstadoDeEmpresa, GuardarDestinos, GuardarReglasAprobacion, LeerCanales, LeerMarcasVisibles,
    PublicacionId, Reloj,
};
use kernel::{Actor, EmpresaId};
use publicaciones_domain::ReglasAprobacion;
use time::OffsetDateTime;

/// Todo lo que el almacén de salida ofrece a los comandos: cargar, decidir, guardar destinos y reglas, la regla de cada red y
/// saber si el comando ya se hizo. Lo cumple todo tipo que tenga esos puertos.
pub trait AlmacenSalida:
    CargarSalida
    + DecidirPublicacion
    + GuardarDestinos
    + GuardarReglasAprobacion
    + ComandoRepetido
    + CargarReglaRed
{
}

impl<T> AlmacenSalida for T where
    T: CargarSalida
        + DecidirPublicacion
        + GuardarDestinos
        + GuardarReglasAprobacion
        + ComandoRepetido
        + CargarReglaRed
{
}

/// Los comandos de salida con sus puertos.
pub struct ServicioSalida<A, E, C, V, R> {
    pub(super) almacen: A,
    pub(super) empresas: E,
    pub(super) canales: C,
    pub(super) visibles: V,
    pub(super) reloj: R,
}

impl<A, E, C, V, R> ServicioSalida<A, E, C, V, R>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    /// Arma el servicio con el almacén, el estado de la empresa, los canales, las marcas que ve cada persona y el reloj.
    pub fn nuevo(almacen: A, empresas: E, canales: C, visibles: V, reloj: R) -> Self {
        Self {
            almacen,
            empresas,
            canales,
            visibles,
            reloj,
        }
    }
}

impl<A, E, C, V, R> ComandosSalida for ServicioSalida<A, E, C, V, R>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    /// Ver [`decision::aprobar`].
    async fn aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        datos: DatosAprobacion,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        decision::aprobar(self, actor, empresa, publicacion, datos).await
    }

    /// Ver [`decision::devolver`].
    async fn devolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        nota: String,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        decision::devolver(self, actor, empresa, publicacion, &nota).await
    }

    /// Ver [`decision::salida_directa`].
    async fn salida_directa(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        programada_para: Option<OffsetDateTime>,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        decision::salida_directa(self, actor, empresa, publicacion, programada_para).await
    }

    /// Ver [`destinos::fijar`].
    async fn fijar_destinos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        pedidos: Vec<DestinoDeEntrada>,
        programada_para: Option<OffsetDateTime>,
        vistos: Option<Vec<DestinoVisto>>,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        destinos::fijar(
            self,
            actor,
            empresa,
            publicacion,
            pedidos,
            programada_para,
            vistos,
        )
        .await
    }

    /// Ver [`destinos::cancelar`].
    async fn cancelar_destino(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        destino: DestinoId,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        destinos::cancelar(self, actor, empresa, publicacion, destino).await
    }

    /// Ver [`destinos::reintentar`].
    async fn reintentar_destino(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        destino: DestinoId,
        programada_para: Option<OffsetDateTime>,
    ) -> Result<ResultadoSalida, ErrorSalida> {
        destinos::reintentar(self, actor, empresa, publicacion, destino, programada_para).await
    }

    /// Ver [`reglas::fijar_formato`].
    async fn fijar_formato(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        formato: &str,
        requiere: bool,
    ) -> Result<ReglasAprobacion, ErrorSalida> {
        reglas::fijar_formato(self, actor, empresa, formato, requiere).await
    }

    /// Ver [`reglas::fijar_revisar_todo`].
    async fn fijar_revisar_todo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        activo: bool,
    ) -> Result<ReglasAprobacion, ErrorSalida> {
        reglas::fijar_revisar_todo(self, actor, empresa, activo).await
    }
}
