//! Adaptadores que puentean a otros módulos por su API pública: archivos (guardar la imagen), empresas (la marca y si la
//! empresa está activa), usuarios (las membresías de quien pidió) y el aviso a Coordinación. Solo traducen tipos; no
//! deciden permisos. Los conecta `apps/api` (T9); los usan `pedir_publicacion`, `procesar_siguiente` y `producir`.

use archivos_api::{ErrorGuardarArchivo, GuardarArchivo};
use empresas_api::{ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico, EstadoMarcaPublico};
use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, UsuarioId};
use publicaciones_application::ports::outbound::{
    AvisarCoordinacion, ErrorGuardarImagen, EstadoDeEmpresa, GuardarImagen, LeerMarca, LeerMarcasVisibles,
    MarcaDeTrabajo, MotivoAviso, ResolverActor,
};
use usuarios_api::ConsultaPersonas;
use uuid::Uuid;

/// Guardar imágenes con el módulo de archivos.
#[derive(Clone)]
pub struct ImagenesEnArchivos<G>(pub G);

impl<G: GuardarArchivo> GuardarImagen for ImagenesEnArchivos<G> {
    /// Guarda los bytes con [`GuardarArchivo::guardar`] y devuelve el id del archivo (idempotente por contenido).
    async fn guardar(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo_mime: &str,
        subido_por: Option<Uuid>,
    ) -> Result<Uuid, ErrorGuardarImagen> {
        match self.0.guardar(empresa, bytes, tipo_mime, subido_por).await {
            Ok(id) => Ok(id.valor()),
            Err(ErrorGuardarArchivo::Invalido(m)) => Err(ErrorGuardarImagen::Invalida(m)),
            Err(ErrorGuardarArchivo::EmpresaNoExiste) => Err(ErrorGuardarImagen::EmpresaNoExiste),
            Err(ErrorGuardarArchivo::PersonaNoExiste) => Err(ErrorGuardarImagen::PersonaNoExiste),
            Err(ErrorGuardarArchivo::Almacen(a)) => Err(ErrorGuardarImagen::Almacen(a)),
        }
    }
}

/// Leer marcas con el módulo de empresas.
#[derive(Clone)]
pub struct MarcasDeEmpresas<M>(pub M);

impl<M: ConsultaMarcas> LeerMarca for MarcasDeEmpresas<M> {
    /// Lee la marca con [`ConsultaMarcas::marca`]; la de otra empresa no aparece. Trae su hashtag y su clave de plantilla.
    async fn marca(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaDeTrabajo>, ErrorAlmacen> {
        Ok(self.0.marca(empresa, id).await?.map(|m| MarcaDeTrabajo {
            id: m.id,
            nombre: m.nombre,
            nombre_corto: m.nombre_corto,
            color: m.color,
            hashtag: m.hashtag,
            plantilla_render: m.plantilla_render,
            activa: m.estado == EstadoMarcaPublico::Activa,
        }))
    }
}

/// Saber si una empresa está activa con el módulo de empresas.
#[derive(Clone)]
pub struct EmpresasActivas<E>(pub E);

impl<E: ConsultaEmpresas> EstadoDeEmpresa for EmpresasActivas<E> {
    /// Pregunta [`ConsultaEmpresas::estado`]: `Some(true)` si está activa.
    async fn esta_activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self
            .0
            .estado(empresa)
            .await?
            .map(|e| e == EstadoEmpresaPublico::Activa))
    }
}

/// Reconstruir el actor de una persona con el módulo de usuarios.
#[derive(Clone)]
pub struct ActoresDeUsuarios<P>(pub P);

impl<P: ConsultaPersonas> ResolverActor for ActoresDeUsuarios<P> {
    /// Arma el actor con las membresías de hoy de [`ConsultaPersonas::membresias`]. Nunca es admin de plataforma (esa
    /// condición no viaja en la API de usuarios): quien pidió y ya no tiene una membresía activa con permiso, pierde el
    /// acceso. Una persona sin membresías es un actor sin membresías (se le oculta todo), no un error.
    async fn actor_de(&self, usuario: Uuid) -> Result<Option<Actor>, ErrorAlmacen> {
        let id = UsuarioId::desde(usuario);
        let membresias = self.0.membresias(id).await?;
        Ok(Some(Actor {
            usuario: Some(id),
            admin_plataforma: false,
            membresias,
        }))
    }
}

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

/// Un aviso a Coordinación que solo deja una traza, sin correo. Ya no es el aviso del servicio: `apps/api` conecta
/// `AvisoACoordinacion` (`apps/api/src/aviso_ia.rs`, spec 022), que encola el correo por `notificaciones`. Este se queda
/// como doble sencillo de [`AvisarCoordinacion`] para las pruebas de este crate que no necesitan correo.
#[derive(Clone, Copy, Default)]
pub struct AvisoPorTraza;

impl AvisarCoordinacion for AvisoPorTraza {
    /// Deja una traza con la empresa y el motivo (nunca secretos) y devuelve `Ok`; no encola nada.
    async fn avisar(&self, empresa: EmpresaId, motivo: MotivoAviso) -> Result<(), ErrorAlmacen> {
        tracing::warn!(empresa = %empresa.valor(), ?motivo, "avisar a Coordinación: el agente de publicaciones se detuvo");
        Ok(())
    }
}
