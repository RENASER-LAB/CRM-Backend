//! Lo que ventas pide a otros módulos por su API pública (ARCH-04): las marcas que ve una persona (usuarios) y los archivos de las
//! capturas (archivos). Nunca consulta sus tablas.

use archivos_api::{ArchivoId, ErrorGuardarArchivo, GuardarArchivo, LeerArchivo};
use kernel::{EmpresaId, ErrorAlmacen, MarcasVisibles, UsuarioId};
use usuarios_api::ConsultaPersonas;
use uuid::Uuid;
use ventas_application::ports::outbound::{
    AlmacenDeCapturas, CapturaLeida, ErrorCaptura, LeerMarcasVisibles,
};
use ventas_domain::{Captura, TipoCaptura};

/// Saber qué marcas ve una persona con el módulo de usuarios.
#[derive(Clone)]
pub struct MarcasVisiblesDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> LeerMarcasVisibles for MarcasVisiblesDeUsuarios<P> {
    /// Pregunta [`ConsultaPersonas::marcas_visibles`]: ya trae la regla (Administrador y Gerencia ven todas; quien no tiene
    /// marcas asignadas también; el resto, solo las suyas).
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.0.marcas_visibles(empresa, usuario).await
    }
}

/// Guarda y lee las capturas con el módulo de archivos: `G` guarda (por [`GuardarArchivo`]) y `L` lee (por [`LeerArchivo`]).
#[derive(Clone)]
pub struct CapturasEnArchivos<G, L> {
    pub guardar: G,
    pub leer: L,
}

impl<G: GuardarArchivo, L: LeerArchivo> AlmacenDeCapturas for CapturasEnArchivos<G, L> {
    /// Guarda los bytes con [`GuardarArchivo::guardar`]; archivos es idempotente por contenido y empresa.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        captura: &Captura,
        subido_por: Option<UsuarioId>,
    ) -> Result<Uuid, ErrorCaptura> {
        let id = self
            .guardar
            .guardar(
                empresa,
                captura.bytes().to_vec(),
                captura.tipo().como_mime(),
                subido_por.map(UsuarioId::valor),
            )
            .await
            .map_err(|e| match e {
                ErrorGuardarArchivo::Almacen(a) => ErrorCaptura::Almacen(a),
                ErrorGuardarArchivo::Invalido(m) => ErrorCaptura::Invalida(m),
                ErrorGuardarArchivo::EmpresaNoExiste => ErrorCaptura::Invalida("la empresa no existe".into()),
                ErrorGuardarArchivo::PersonaNoExiste => {
                    ErrorCaptura::Invalida("la persona que sube la captura no existe".into())
                }
            })?;
        Ok(id.valor())
    }

    /// Lee los bytes con [`LeerArchivo::leer`] y traduce su tipo; un tipo que no es de captura es un dato corrupto.
    async fn leer(&self, empresa: EmpresaId, id: Uuid) -> Result<Option<CapturaLeida>, ErrorCaptura> {
        let Some(c) = self.leer.leer(empresa, ArchivoId::desde(id)).await? else {
            return Ok(None);
        };
        let tipo = [TipoCaptura::Png, TipoCaptura::Jpeg, TipoCaptura::Webp]
            .into_iter()
            .find(|t| t.como_mime() == c.tipo_mime)
            .ok_or_else(|| ErrorAlmacen::Interno(format!("la captura {id} no es una imagen permitida")))?;
        Ok(Some(CapturaLeida { bytes: c.bytes, tipo }))
    }

    /// Archivos aún no sabe descartar (falta en su API): deja la traza y el archivo, que es idempotente por contenido, queda sin pago.
    async fn descartar(&self, empresa: EmpresaId, id: Uuid) -> Result<(), ErrorCaptura> {
        tracing::warn!(empresa = %empresa.valor(), archivo = %id, "captura sin pago: archivos no ofrece descartar todavía");
        Ok(())
    }
}
