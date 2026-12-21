//! Los ajustes de cobro (spec 029) cruzan tres módulos en la MISMA transacción: la fila es de integraciones, quién la configuró es una
//! membresía de usuarios y la auditoría es de ventas. Los adaptadores no se conocen entre sí: solo aquí se juntan.

use integraciones_api::CobroGuardado;
use integraciones_outbound::{ErrorDeCobro, FilaDeCobro, bloquear_cobro_en, guardar_cobro_en};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::PgPool;
use usuarios_outbound::membresia_activa_en;
use ventas_application::ports::outbound::{AlmacenDeCobros, CambioDeCobro, CobroPropio, ErrorGuardar};
use ventas_outbound::{anotar_cobro_en, cobro_a_dominio, cobro_a_guardar};

/// Con qué cobra cada marca, en PostgreSQL.
#[derive(Clone)]
pub struct CobrosDeMarcas(pub PgPool);

/// Traduce por qué integraciones no guardó.
fn a_ventas(e: ErrorDeCobro) -> ErrorGuardar {
    match e {
        ErrorDeCobro::CambioAjeno => ErrorGuardar::CambioAjeno("el cobro"),
        ErrorDeCobro::MarcaAjena => ErrorGuardar::ReferenciaInvalida("la marca"),
        ErrorDeCobro::Almacen(a) => ErrorGuardar::Almacen(a),
    }
}

impl AlmacenDeCobros for CobrosDeMarcas {
    /// Lee con [`bloquear_cobro_en`] en una transacción que solo mira.
    async fn propio(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<Option<CobroPropio>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.0, empresa).await?;
        let fila: Option<FilaDeCobro> = bloquear_cobro_en(&mut tx, empresa, marca).await?;
        fila.map(|f| {
            Ok(CobroPropio {
                datos: cobro_a_dominio(&f.cobro)?,
                version: f.version,
            })
        })
        .transpose()
    }

    /// Busca la membresía, guarda con [`guardar_cobro_en`], audita con [`anotar_cobro_en`] y confirma: todo o nada.
    async fn guardar_cobro(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        cambio: CambioDeCobro<'_>,
    ) -> Result<String, ErrorGuardar> {
        let nuevo: CobroGuardado = cobro_a_guardar(cambio.datos);
        let mut tx = transaccion_de(&self.0, empresa).await?;
        let membresia = membresia_activa_en(&mut tx, empresa, cambio.quien)
            .await?
            .ok_or(ErrorGuardar::ReferenciaInvalida("la persona"))?;
        let (antes, id, version) =
            guardar_cobro_en(&mut tx, empresa, cambio.marca, &nuevo, cambio.version, membresia)
                .await
                .map_err(a_ventas)?;
        let antes = antes.as_ref().map(|f| &f.cobro);
        anotar_cobro_en(&mut tx, autor, empresa, (id, cambio.marca), (antes, &nuevo)).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(version)
    }
}
