//! Los puentes de la salida a otros módulos por su API pública: los canales del módulo de chats (`ConsultaCanales`, P13) y la zona
//! horaria de la empresa (`ConsultaEmpresas`). Solo traducen tipos; no deciden permisos (ARCH-04). Los conecta `apps/api`.

use crate::otros_modulos::EmpresasActivas;
use conversaciones_api::{CanalPublico, ConsultaCanales, EstadoCanal, Plataforma as PlataformaCanal};
use empresas_api::ConsultaEmpresas;
use kernel::{CanalId, EmpresaId, ErrorAlmacen};
use publicaciones_application::ports::outbound::{CanalDeSalida, LeerCanales, ZonaDeEmpresa};
use publicaciones_domain::Plataforma;

/// La zona que se usa si la empresa no dice otra (la del diseño: `empresas.zona_horaria` nace así).
pub const ZONA_POR_DEFECTO: &str = "America/Lima";

/// Leer canales con el módulo de chats.
#[derive(Clone)]
pub struct CanalesDeChats<C>(pub C);

/// La red donde se publica; WhatsApp no lo es.
fn red_de(p: PlataformaCanal) -> Option<Plataforma> {
    match p {
        PlataformaCanal::Facebook => Some(Plataforma::Facebook),
        PlataformaCanal::Instagram => Some(Plataforma::Instagram),
        PlataformaCanal::Tiktok => Some(Plataforma::Tiktok),
        PlataformaCanal::Whatsapp => None,
    }
}

/// El canal público como lo necesita la salida.
fn a_salida(c: CanalPublico) -> CanalDeSalida {
    CanalDeSalida {
        id: c.id,
        marca: c.marca_id,
        red: red_de(c.plataforma),
        nombre: c.nombre,
        cuenta_externa: c.id_externo,
        conectado: c.estado == EstadoCanal::Conectado,
        requiere_autorizacion: c.requiere_autorizacion,
    }
}

impl<C: ConsultaCanales> LeerCanales for CanalesDeChats<C> {
    /// Pregunta [`ConsultaCanales::canal`]: el de otra empresa no aparece.
    async fn canal(&self, empresa: EmpresaId, canal: CanalId) -> Result<Option<CanalDeSalida>, ErrorAlmacen> {
        Ok(self.0.canal(empresa, canal).await?.map(a_salida))
    }

    /// Pregunta [`ConsultaCanales::de_empresa`].
    async fn de_empresa(&self, empresa: EmpresaId) -> Result<Vec<CanalDeSalida>, ErrorAlmacen> {
        Ok(self
            .0
            .de_empresa(empresa)
            .await?
            .into_iter()
            .map(a_salida)
            .collect())
    }
}

impl<E: ConsultaEmpresas> ZonaDeEmpresa for EmpresasActivas<E> {
    /// Pregunta [`ConsultaEmpresas::zona_horaria`]; sin respuesta, [`ZONA_POR_DEFECTO`].
    async fn zona_horaria(&self, empresa: EmpresaId) -> Result<String, ErrorAlmacen> {
        Ok(self
            .0
            .zona_horaria(empresa)
            .await?
            .unwrap_or_else(|| ZONA_POR_DEFECTO.to_owned()))
    }
}
