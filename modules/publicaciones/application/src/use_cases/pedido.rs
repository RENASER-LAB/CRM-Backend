//! Pedir una publicación al agente. Es el lado «equipo»: comprueba el permiso `publicaciones:pedir`
//! ([`Permiso::PublicacionesPedir`], con [`Actor::puede`]), que la marca exista y esté activa, y deja el pedido en la
//! cola de IA con una clave idempotente. No produce nada: eso lo hace el trabajador con [`super::Procesador`]. Guarda
//! en la entrada del trabajo quién pidió, para que el trabajador vuelva a comprobar su permiso (plan §7). Usa los
//! puertos `EstadoDeEmpresa`, `LeerMarca`, `LeerMarcasVisibles`, `ColaPedidos`, `AuditarPedido` y `NuevoId`.

use super::entrada::{DatosEvento, EntradaTrabajo, VERSION_ENTRADA};
use super::error::ErrorPedido;
use super::marcas_del_actor::marcas_del_actor;
use crate::ports::outbound::{
    ActorAuditoria, AuditarPedido, ColaPedidos, DatosAuditoria, EstadoDeEmpresa, LeerMarca,
    LeerMarcasVisibles, NuevoId, NuevoPedido,
};
use kernel::{Acceso, Actor, EmpresaId, MarcaId, Permiso};
use publicaciones_domain::{Formato, Plataforma};
use uuid::Uuid;

/// Largo máximo del tema y del brief (caracteres); el brief puede traer un texto largo del equipo.
const MAX_TEMA: usize = 500;
const MAX_BRIEF: usize = 4000;
/// Largo máximo del id de pedido (la auditoría lo guarda hasta en 100 caracteres).
const MAX_ID_PEDIDO: usize = 100;
/// La red cuando quien pide no la indica (decisión del dueño, spec 012 «Aclarado» 19).
pub const PLATAFORMA_POR_DEFECTO: Plataforma = Plataforma::Instagram;
/// Prefijo de la clave idempotente de la cola, para no chocar con las claves de otros trabajos de IA.
const PREFIJO_CLAVE: &str = "publicacion:";
/// Lo que pide la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoPublicacion {
    pub marca: MarcaId,
    pub formato: Formato,
    /// La red para la que se escribe el texto: de ella salen los topes de hashtags y de caracteres. Sin ella,
    /// Instagram.
    pub plataforma: Option<Plataforma>,
    /// De qué trata. En el flyer puede ir vacío: se usa el título del evento.
    pub tema: String,
    pub brief: Option<String>,
    /// Cuántas láminas, solo en el carrusel; sin él, el rango configurado.
    pub laminas: Option<u8>,
    /// Los datos del evento: obligatorios en el flyer y solo ahí.
    pub evento: Option<DatosEvento>,
    /// Identifica el pedido: repetirlo no duplica el trabajo.
    pub id_pedido: String,
}

/// El caso de uso de pedir. Se arma una vez con sus puertos y se usa por cada pedido.
pub struct PedirPublicacion<E, M, C, A, I, V> {
    empresas: E,
    marcas: M,
    cola: C,
    auditoria: A,
    ids: I,
    visibles: V,
}

impl<E, M, C, A, I, V> PedirPublicacion<E, M, C, A, I, V>
where
    E: EstadoDeEmpresa,
    M: LeerMarca,
    C: ColaPedidos,
    A: AuditarPedido,
    I: NuevoId,
    V: LeerMarcasVisibles,
{
    /// Arma el caso de uso con sus puertos: la empresa (activa o no), la marca, la cola, la auditoría, los ids y las
    /// marcas que ve cada persona.
    pub fn nuevo(empresas: E, marcas: M, cola: C, auditoria: A, ids: I, visibles: V) -> Self {
        Self {
            empresas,
            marcas,
            cola,
            auditoria,
            ids,
            visibles,
        }
    }

    /// Comprueba el permiso (lo ajeno se oculta; quien solo puede como admin de plataforma, sin membresía con el
    /// permiso en la empresa, recibe «sin permiso»: el trabajador no podría producir a su nombre), valida el pedido,
    /// comprueba que la persona vea la marca (si no, se oculta como si no existiera, spec 019) y que exista y esté
    /// activa, encola con clave idempotente y deja la auditoría con actor «equipo». Devuelve el id del trabajo: el
    /// mismo si el pedido se repite con el mismo `id_pedido`. El trabajador lo toma con
    /// [`super::Procesador::procesar_siguiente`].
    pub async fn pedir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoPublicacion,
    ) -> Result<Uuid, ErrorPedido> {
        let activa = self
            .empresas
            .esta_activa(empresa)
            .await?
            .ok_or(ErrorPedido::Oculto)?;
        match actor
            .puede(empresa, Permiso::PublicacionesPedir, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => {}
            Acceso::SinPermiso => return Err(ErrorPedido::SinPermiso),
            Acceso::Oculto => return Err(ErrorPedido::Oculto),
        }
        // Sin persona enlazada no hay a nombre de quién producir ni autor que guardar.
        let usuario = actor.usuario.ok_or(ErrorPedido::SinPermiso)?.valor();
        // El trabajo corre en nombre de una persona de la empresa: el trabajador reconstruye a quien pidió con sus
        // membresías (sin ser admin de plataforma, que `usuarios` no expone). Quien solo puede por ser admin de
        // plataforma, sin una membresía activa con el permiso en esta empresa, recibiría un 202 y su pedido fallaría
        // en silencio: se rechaza ahora, con la misma regla que aplicará el trabajador.
        let como_el_trabajador = Actor {
            admin_plataforma: false,
            ..actor.clone()
        };
        if como_el_trabajador
            .puede(empresa, Permiso::PublicacionesPedir, activa)
            .registrar(actor, Some(empresa))
            != Acceso::Permitido
        {
            return Err(ErrorPedido::SinPermiso);
        }
        validar(&pedido)?;
        // Spec 019: quien tiene marcas asignadas solo pide para ellas; una marca que no ve «no existe».
        if !marcas_del_actor(&self.visibles, actor, empresa)
            .await?
            .permite(pedido.marca)
        {
            return Err(ErrorPedido::Oculto);
        }
        let marca = self
            .marcas
            .marca(empresa, pedido.marca)
            .await?
            .ok_or(ErrorPedido::Oculto)?;
        if !marca.activa {
            return Err(ErrorPedido::MarcaArchivada);
        }
        let entrada = EntradaTrabajo {
            version: VERSION_ENTRADA,
            publicacion: self.ids.nuevo(),
            solicitado_por: usuario,
            marca: pedido.marca.valor(),
            formato: pedido.formato.como_texto().to_owned(),
            plataforma: pedido
                .plataforma
                .unwrap_or(PLATAFORMA_POR_DEFECTO)
                .como_texto()
                .to_owned(),
            tema: pedido.tema.trim().to_owned(),
            brief: pedido
                .brief
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
                .map(str::to_owned),
            laminas: pedido.laminas,
            evento: pedido.evento,
            id_pedido: pedido.id_pedido.clone(),
        };
        let trabajo = self
            .cola
            .encolar(NuevoPedido {
                empresa,
                referencia: entrada.publicacion,
                clave: format!("{PREFIJO_CLAVE}{}", entrada.id_pedido),
                entrada: serde_json::to_string(&entrada)
                    .map_err(|e| kernel::ErrorAlmacen::Interno(format!("entrada del trabajo: {e}")))?,
            })
            .await?;
        let datos = DatosAuditoria {
            actor: ActorAuditoria::Equipo,
            usuario: Some(usuario),
            accion: "pedir_publicacion".into(),
            herramienta: None,
            id_pedido: Some(pedido.id_pedido),
        };
        self.auditoria.pedido_registrado(empresa, trabajo, &datos).await?;
        Ok(trabajo)
    }
}

/// Un campo de texto que no puede estar en blanco ni pasar de `max` caracteres.
fn texto_acotado(campo: &'static str, valor: &str, max: usize) -> Result<(), ErrorPedido> {
    if valor.trim().is_empty() {
        return Err(ErrorPedido::Invalido {
            campo,
            motivo: "no puede estar vacío".into(),
        });
    }
    if valor.chars().count() > max {
        return Err(ErrorPedido::Invalido {
            campo,
            motivo: format!("máximo {max} caracteres"),
        });
    }
    Ok(())
}

/// Valida el pedido sin tocar nada: id de pedido, tema, brief, láminas y evento según el formato.
fn validar(p: &PedidoPublicacion) -> Result<(), ErrorPedido> {
    texto_acotado("id_pedido", &p.id_pedido, MAX_ID_PEDIDO)?;
    if p.id_pedido.chars().any(char::is_control) {
        return Err(ErrorPedido::Invalido {
            campo: "id_pedido",
            motivo: "no admite caracteres de control".into(),
        });
    }
    if let Some(b) = &p.brief
        && b.chars().count() > MAX_BRIEF
    {
        return Err(ErrorPedido::Invalido {
            campo: "brief",
            motivo: format!("máximo {MAX_BRIEF} caracteres"),
        });
    }
    if p.laminas.is_some() && p.formato != Formato::Carrusel {
        return Err(ErrorPedido::Invalido {
            campo: "laminas",
            motivo: "solo el carrusel lleva cantidad de láminas".into(),
        });
    }
    if p.laminas == Some(0) {
        return Err(ErrorPedido::Invalido {
            campo: "laminas",
            motivo: "empieza en 1".into(),
        });
    }
    match (&p.evento, p.formato) {
        (Some(e), Formato::Flyer) => {
            texto_acotado("evento.titulo", &e.titulo, MAX_TEMA)?;
            if !p.tema.trim().is_empty() {
                texto_acotado("tema", &p.tema, MAX_TEMA)?;
            }
        }
        (None, Formato::Flyer) => {
            return Err(ErrorPedido::Invalido {
                campo: "evento",
                motivo: "el flyer necesita los datos del evento".into(),
            });
        }
        (Some(_), _) => {
            return Err(ErrorPedido::Invalido {
                campo: "evento",
                motivo: "solo el flyer lleva datos de evento".into(),
            });
        }
        (None, _) => texto_acotado("tema", &p.tema, MAX_TEMA)?,
    }
    Ok(())
}
