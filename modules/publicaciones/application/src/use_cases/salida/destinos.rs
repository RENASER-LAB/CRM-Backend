//! Fijar, cancelar y reintentar destinos (023-R10, P2-A, P6-A, P7-A), con el permiso `publicaciones:programar`. Fijar vale
//! mientras la publicación espera (por aprobar o con cambios); después de aprobada solo se cancela lo que no salió o se reintenta
//! a mano lo fallido, sin pedir aprobación otra vez. Cada cambio pasa por el dominio ([`EstadoDestino`]) y se guarda con su
//! auditoría por [`GuardarDestinos`]. Los llama [`super::ServicioSalida`].

use super::acceso::{TOLERANCIA_DE_HORA, evento, exigir_para_cambiar};
use super::decision::{destinos_para_salir, pieza_visible, resultado, si_ya_se_hizo};
use super::servicio::{AlmacenSalida, ServicioSalida};
use crate::ports::inbound::salida::{DestinoDeEntrada, ErrorSalida, ResultadoSalida};
use crate::ports::outbound::{
    DestinoGuardado, DestinoId, DestinoPedido, ErrorDestinos, EstadoDeEmpresa, FijarDestinos, LeerCanales,
    LeerMarcasVisibles, Movimiento, PublicacionId, Reloj,
};
use kernel::{Actor, Autor, EmpresaId, Permiso};
use publicaciones_domain::{Estado, EstadoDestino, Falta, Ubicacion, validar_destino};
use serde_json::json;
use time::OffsetDateTime;

/// Cuántos destinos admite una publicación: más de los que una marca tiene cuentas, y un tope para la entrada.
pub const MAX_DESTINOS: usize = 20;

/// Entidad de auditoría de los cambios de un destino.
const ENTIDAD_DESTINO: &str = "destino";

/// Un fallo del almacén al cambiar destinos, en el error del comando.
fn de_destinos(e: ErrorDestinos) -> ErrorSalida {
    match e {
        ErrorDestinos::EstadoDePublicacion(estado) => ErrorSalida::EstadoDePublicacion(estado),
        ErrorDestinos::Cambiado => ErrorSalida::EstadoDeDestino("cambiado"),
        ErrorDestinos::Almacen(a) => ErrorSalida::Almacen(a),
    }
}

/// La hora pedida (o ahora): no puede haber pasado (023-R18).
fn hora_pedida(pedida: Option<OffsetDateTime>, ahora: OffsetDateTime) -> Result<OffsetDateTime, ErrorSalida> {
    let hora = pedida.unwrap_or(ahora);
    if hora < ahora - TOLERANCIA_DE_HORA {
        return Err(ErrorSalida::NoPuedeSalir(vec![Falta::HoraPasada]));
    }
    Ok(hora)
}

/// Lee los destinos pedidos: ubicación válida, sin repetir y con tope.
fn leer_pedidos(entrada: Vec<DestinoDeEntrada>) -> Result<Vec<DestinoPedido>, ErrorSalida> {
    if entrada.len() > MAX_DESTINOS {
        return Err(ErrorSalida::Invalido {
            campo: "destinos",
            motivo: format!("usa hasta {MAX_DESTINOS} destinos"),
        });
    }
    let mut pedidos: Vec<DestinoPedido> = Vec::with_capacity(entrada.len());
    for e in entrada {
        let ubicacion = Ubicacion::desde_texto(&e.ubicacion).map_err(|_| ErrorSalida::Invalido {
            campo: "ubicacion",
            motivo: "usa feed, historia o reel".into(),
        })?;
        let pedido = DestinoPedido {
            canal: e.canal,
            ubicacion,
        };
        if !pedidos.contains(&pedido) {
            pedidos.push(pedido);
        }
    }
    Ok(pedidos)
}

/// Fija los destinos y la hora mientras la publicación espera (por aprobar o con cambios). Cada canal tiene que existir, estar
/// conectado, servir a la marca y admitir la ubicación (023-R5); si algo falta, 422 con todo lo que falta y no se escribe nada.
pub(super) async fn fijar<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    entrada: Vec<DestinoDeEntrada>,
    programada_para: Option<OffsetDateTime>,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesProgramar).await?;
    let pedidos = leer_pedidos(entrada)?;
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    if !matches!(pieza.estado, Estado::PorAprobar | Estado::ConCambios) {
        return Err(ErrorSalida::EstadoDePublicacion(pieza.estado.como_texto()));
    }
    let hora = hora_pedida(programada_para, s.reloj.ahora())?;
    let como_guardados: Vec<DestinoGuardado> = pedidos
        .iter()
        .map(|p| DestinoGuardado {
            id: DestinoId::desde(uuid::Uuid::nil()),
            canal: p.canal,
            ubicacion: p.ubicacion,
            estado: EstadoDestino::Programada,
            programada_para: Some(hora),
        })
        .collect();
    let faltas: Vec<Falta> = destinos_para_salir(s, empresa, &pieza, &como_guardados)
        .await?
        .iter()
        .filter_map(|(d, _)| validar_destino(d).err())
        .flatten()
        .collect();
    if !faltas.is_empty() {
        return Err(ErrorSalida::NoPuedeSalir(faltas));
    }
    let auditoria = evento(
        empresa,
        Autor::equipo(actor),
        "fijar_destinos",
        super::decision::ENTIDAD,
        publicacion.valor(),
        json!({"destinos": pieza.destinos.iter().filter(|d| d.estado == EstadoDestino::Programada).count()}),
        json!({"destinos": pedidos.len(), "programada_para": hora.unix_timestamp()}),
    );
    let destinos = s
        .almacen
        .fijar(FijarDestinos {
            empresa,
            publicacion,
            destinos: pedidos,
            programada_para: hora,
            auditoria,
        })
        .await
        .map_err(de_destinos)?;
    Ok(resultado(publicacion, pieza.estado, destinos))
}

/// Qué destino se mueve, con qué acción de auditoría y a qué hora (si se da).
struct Cambio {
    destino: DestinoId,
    accion: &'static str,
    hora: Option<OffsetDateTime>,
}

/// Mueve un destino de la publicación con la transición del dominio `transicion`, según el [`Cambio`]. Lo usan cancelar y
/// reintentar: busca el destino entre los de la pieza (ajeno: 404), aplica la transición (no admitida: 409) y guarda.
async fn mover<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    cambio: Cambio,
    transicion: impl Fn(EstadoDestino) -> Result<EstadoDestino, publicaciones_domain::ErrorPublicacion>,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    V: LeerMarcasVisibles,
{
    let Cambio {
        destino,
        accion,
        hora,
    } = cambio;
    if let Some(hecho) = si_ya_se_hizo(s, actor, empresa, publicacion, accion, destino.valor()).await? {
        return Ok(hecho);
    }
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    let actual = pieza
        .destinos
        .iter()
        .find(|d| d.id == destino)
        .ok_or(ErrorSalida::NoExiste)?;
    let hacia =
        transicion(actual.estado).map_err(|_| ErrorSalida::EstadoDeDestino(actual.estado.como_texto()))?;
    let movido = s
        .almacen
        .mover(Movimiento {
            empresa,
            publicacion,
            destino,
            desde: actual.estado,
            hacia,
            programada_para: hora,
            auditoria: evento(
                empresa,
                Autor::equipo(actor),
                accion,
                ENTIDAD_DESTINO,
                destino.valor(),
                json!({"estado": actual.estado.como_texto()}),
                json!({"estado": hacia.como_texto(), "programada_para": hora.map(OffsetDateTime::unix_timestamp)}),
            ),
        })
        .await
        .map_err(de_destinos)?;
    let destinos = pieza
        .destinos
        .into_iter()
        .map(|d| if d.id == destino { movido.clone() } else { d })
        .collect();
    Ok(resultado(publicacion, pieza.estado, destinos))
}

/// Cancela un destino que aún no salió (`programada` o `reintento`); queda el rastro, no se borra.
pub(super) async fn cancelar<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    destino: DestinoId,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesProgramar).await?;
    let cambio = Cambio {
        destino,
        accion: "cancelar_destino",
        hora: None,
    };
    mover(s, actor, empresa, publicacion, cambio, EstadoDestino::cancelar).await
}

/// Reintenta a mano una salida `fallida` de una publicación aprobada: vuelve a `programada` a la hora pedida (o ahora), con los
/// intentos en cero, sin pedir aprobación otra vez. El canal tiene que seguir conectado.
pub(super) async fn reintentar<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    destino: DestinoId,
    programada_para: Option<OffsetDateTime>,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesProgramar).await?;
    let hora = hora_pedida(programada_para, s.reloj.ahora())?;
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    if pieza.estado != Estado::Aprobada {
        return Err(ErrorSalida::EstadoDePublicacion(pieza.estado.como_texto()));
    }
    if let Some(d) = pieza.destinos.iter().find(|d| d.id == destino) {
        let faltas: Vec<Falta> = destinos_para_salir(s, empresa, &pieza, std::slice::from_ref(d))
            .await?
            .iter()
            .filter_map(|(d, _)| validar_destino(d).err())
            .flatten()
            .collect();
        if !faltas.is_empty() {
            return Err(ErrorSalida::NoPuedeSalir(faltas));
        }
    }
    let cambio = Cambio {
        destino,
        accion: "reintentar_destino",
        hora: Some(hora),
    };
    mover(
        s,
        actor,
        empresa,
        publicacion,
        cambio,
        EstadoDestino::reintentar_a_mano,
    )
    .await
}
