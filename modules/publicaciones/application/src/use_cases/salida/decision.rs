//! Aprobar, devolver y dejar salir directo (023-R1 a R5, P1-A, P2-A, P5-A). Cada uno comprueba su permiso, carga la pieza (lo
//! ajeno o de una marca que no se ve es 404), pide al dominio la transición, valida que pueda salir y decide en UNA transacción
//! corta por [`DecidirPublicacion`], con su auditoría. Repetir el mismo pedido (`x-request-id`) devuelve cómo quedó sin repetir
//! el efecto (023-R15). No llama a la red (ARCH-06). Los llama [`super::ServicioSalida`].

use super::acceso::{TOLERANCIA_DE_HORA, evento, exigir_marca, exigir_para_cambiar};
use super::servicio::{AlmacenSalida, ServicioSalida};
use crate::ports::inbound::salida::{DatosAprobacion, ErrorSalida, ResultadoSalida};
use crate::ports::outbound::{
    Aprobacion, DestinoGuardado, Devolucion, ErrorDecidir, EstadoDeEmpresa, LeerCanales, LeerMarcasVisibles,
    PiezaParaDecidir, PublicacionId, Reloj, RevisionNueva,
};
use kernel::{Actor, Autor, EmpresaId, Permiso, UsuarioId};
use publicaciones_domain::{
    DestinoParaSalir, Estado, EstadoDestino, Formato, MotivoAprobacion, Nota, PiezaParaSalir,
    motivo_de_aprobacion, validar_salida,
};
use serde_json::json;
use time::OffsetDateTime;

/// Entidad de auditoría de estos comandos.
pub(super) const ENTIDAD: &str = "publicacion";

/// Carga la pieza que la persona ve; si no existe en la empresa o es de una marca que no ve, `NoExiste`.
pub(super) async fn pieza_visible<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
) -> Result<PiezaParaDecidir, ErrorSalida>
where
    A: AlmacenSalida,
    V: LeerMarcasVisibles,
{
    let pieza = s
        .almacen
        .pieza(empresa, publicacion)
        .await?
        .ok_or(ErrorSalida::NoExiste)?;
    exigir_marca(&s.visibles, actor, empresa, pieza.marca).await?;
    Ok(pieza)
}

/// Cómo quedó la publicación, para responder.
pub(super) fn resultado(
    publicacion: PublicacionId,
    estado: Estado,
    destinos: Vec<DestinoGuardado>,
) -> ResultadoSalida {
    ResultadoSalida {
        publicacion,
        estado,
        destinos,
    }
}

/// Si el comando ya se hizo en este pedido, cómo quedó (sin repetirlo); si no, `None`.
pub(super) async fn si_ya_se_hizo<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    accion: &'static str,
    entidad: uuid::Uuid,
) -> Result<Option<ResultadoSalida>, ErrorSalida>
where
    A: AlmacenSalida,
    V: LeerMarcasVisibles,
{
    if !s.almacen.ya_hecho(empresa, accion, entidad).await? {
        return Ok(None);
    }
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    Ok(Some(resultado(publicacion, pieza.estado, pieza.destinos)))
}

/// Cada destino con lo que hace falta para validarlo (el canal, por la API de chats; la regla de la red de la marca) y si su canal
/// pide la aprobación de Coordinación.
pub(super) async fn destinos_para_salir<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    empresa: EmpresaId,
    pieza: &PiezaParaDecidir,
    destinos: &[DestinoGuardado],
) -> Result<Vec<(DestinoParaSalir, bool)>, ErrorSalida>
where
    A: AlmacenSalida,
    C: LeerCanales,
{
    let formato = Formato::desde_texto(&pieza.formato).ok();
    let mut salida = Vec::with_capacity(destinos.len());
    for d in destinos {
        let canal = s.canales.canal(empresa, d.canal).await?;
        let regla = match (canal.as_ref().and_then(|c| c.red), formato) {
            (Some(red), Some(f)) => s.almacen.regla(empresa, pieza.marca, red, f).await?,
            _ => None,
        };
        let requiere = canal.as_ref().is_some_and(|c| c.requiere_autorizacion);
        salida.push((
            DestinoParaSalir {
                canal: canal
                    .as_ref()
                    .map_or_else(|| d.canal.to_string(), |c| c.nombre.clone()),
                existe: canal.is_some(),
                red: canal.as_ref().and_then(|c| c.red),
                ubicacion: d.ubicacion,
                conectado: canal.as_ref().is_some_and(|c| c.conectado),
                de_la_marca: canal.as_ref().is_some_and(|c| c.sirve_a(pieza.marca)),
                regla,
            },
            requiere,
        ));
    }
    Ok(salida)
}

/// La pieza tal como la valida el dominio.
fn para_validar(pieza: &PiezaParaDecidir) -> PiezaParaSalir<'_> {
    PiezaParaSalir {
        formato: &pieza.formato,
        titulo: &pieza.titulo,
        texto: &pieza.texto,
        hashtags: pieza.hashtags,
        laminas_con_imagen: &pieza.laminas_con_imagen,
    }
}

/// La hora de salida: la pedida (que no puede haber pasado) o, sin ella, la que ya tenían los destinos si no pasó, y si no, ahora
/// (P6-A: sin hora = ahora).
fn hora_de_salida(
    pedida: Option<OffsetDateTime>,
    destinos: &[DestinoGuardado],
    ahora: OffsetDateTime,
) -> OffsetDateTime {
    pedida.unwrap_or_else(|| {
        destinos
            .iter()
            .filter_map(|d| d.programada_para)
            .filter(|h| *h >= ahora)
            .min()
            .unwrap_or(ahora)
    })
}

/// Lo común de aprobar con Coordinación y de salir directo: la transición, los destinos que quedan, la validación (R5) y la
/// decisión atómica. `revisor` vacío = sale directo, sin revisión (P1-A). Solo quien la pidió puede darle salida directa si las reglas lo permiten.
async fn aprobar_con<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    datos: DatosAprobacion,
    revisor: Option<UsuarioId>,
    accion: &'static str,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    if revisor.is_none() && actor.usuario != Some(pieza.autor) {
        kernel::Acceso::SinPermiso.registrar(actor, Some(empresa));
        return Err(ErrorSalida::SinPermiso);
    }
    if s.almacen.ya_hecho(empresa, accion, publicacion.valor()).await? {
        return Ok(resultado(publicacion, pieza.estado, pieza.destinos));
    }
    let estado = pieza
        .estado
        .aprobar()
        .map_err(|_| ErrorSalida::EstadoDePublicacion(pieza.estado.como_texto()))?;
    if let Some(ajeno) = datos
        .quitar
        .iter()
        .find(|q| !pieza.destinos.iter().any(|d| d.id == **q))
    {
        return Err(ErrorSalida::Invalido {
            campo: "quitar",
            motivo: format!("el destino {ajeno} no es de esta publicación"),
        });
    }
    let quedan: Vec<DestinoGuardado> = pieza
        .destinos
        .iter()
        .filter(|d| d.estado == EstadoDestino::Programada && !datos.quitar.contains(&d.id))
        .cloned()
        .collect();
    let ahora = s.reloj.ahora();
    let hora = hora_de_salida(datos.programada_para, &quedan, ahora);
    let para_salir = destinos_para_salir(s, empresa, &pieza, &quedan).await?;
    if revisor.is_none() {
        let reglas = s.almacen.reglas(empresa).await?;
        if let Some(m) = motivo_de_aprobacion(&reglas, &pieza.formato, para_salir.iter().map(|(_, r)| *r)) {
            return Err(ErrorSalida::RequiereAprobacion(m));
        }
    }
    let solo: Vec<DestinoParaSalir> = para_salir.into_iter().map(|(d, _)| d).collect();
    validar_salida(&para_validar(&pieza), &solo, hora, ahora - TOLERANCIA_DE_HORA)
        .map_err(ErrorSalida::NoPuedeSalir)?;
    let aprobacion = Aprobacion {
        empresa,
        publicacion,
        revision: revisor.map(|revisor| RevisionNueva {
            revisor,
            enviada_en: pieza.enviada_a_aprobar_en.unwrap_or(ahora),
            decidida_en: ahora,
        }),
        quitar: datos.quitar,
        validados: quedan.iter().map(|d| d.id).collect(),
        programada_para: hora,
        auditoria: evento(
            empresa,
            Autor::equipo(actor),
            accion,
            ENTIDAD,
            publicacion.valor(),
            json!({"estado": pieza.estado.como_texto()}),
            json!({"estado": estado.como_texto(), "programada_para": hora.unix_timestamp(), "destinos": quedan.len()}),
        ),
    };
    let destinos = s.almacen.aprobar(aprobacion).await.map_err(de_decidir)?;
    Ok(resultado(publicacion, estado, destinos))
}

/// Otra decisión ganó (409) o el almacén falló.
fn de_decidir(e: ErrorDecidir) -> ErrorSalida {
    match e {
        ErrorDecidir::DestinosCambiados => ErrorSalida::DestinosCambiados,
        ErrorDecidir::YaDecidida => ErrorSalida::YaDecidida,
        ErrorDecidir::Almacen(a) => ErrorSalida::Almacen(a),
    }
}

/// Coordinación aprueba (`publicaciones:aprobar`, P5-A: también lo que ella pidió). Puede cambiar la hora y quitar destinos, no
/// sumar canales (P2-A). Deja la revisión `aprobada` y los destinos programados.
pub(super) async fn aprobar<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    datos: DatosAprobacion,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesAprobar).await?;
    let revisor = actor.usuario.ok_or(ErrorSalida::SinPermiso)?;
    aprobar_con(s, actor, empresa, publicacion, datos, Some(revisor), "aprobar").await
}

/// Quien pidió la pieza la deja salir sin pasar por Coordinación (`publicaciones:programar`, P1-A): solo si ni «Revisar todo», ni su formato, ni sus canales lo
/// exigen; si no, 409 con el motivo. Queda en la auditoría como `aprobar_sin_revision` y no escribe revisión.
pub(super) async fn salida_directa<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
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
    let datos = DatosAprobacion {
        programada_para,
        quitar: Vec::new(),
    };
    aprobar_con(
        s,
        actor,
        empresa,
        publicacion,
        datos,
        None,
        "aprobar_sin_revision",
    )
    .await
}

/// Coordinación devuelve con una nota que no puede quedar vacía (023-R3): `por_aprobar → con_cambios`, la revisión `devuelta` y los
/// destinos que no salieron, cancelados.
pub(super) async fn devolver<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    publicacion: PublicacionId,
    nota: &str,
) -> Result<ResultadoSalida, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
    C: LeerCanales,
    V: LeerMarcasVisibles,
    R: Reloj,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesAprobar).await?;
    let revisor = actor.usuario.ok_or(ErrorSalida::SinPermiso)?;
    let nota = Nota::nueva(nota).map_err(|e| ErrorSalida::Invalido {
        campo: "nota",
        motivo: e.to_string().trim_start_matches("nota: ").to_owned(),
    })?;
    if let Some(hecho) =
        si_ya_se_hizo(s, actor, empresa, publicacion, "devolver", publicacion.valor()).await?
    {
        return Ok(hecho);
    }
    let pieza = pieza_visible(s, actor, empresa, publicacion).await?;
    let estado = pieza
        .estado
        .devolver()
        .map_err(|_| ErrorSalida::EstadoDePublicacion(pieza.estado.como_texto()))?;
    let ahora = s.reloj.ahora();
    let devolucion = Devolucion {
        empresa,
        publicacion,
        revision: RevisionNueva {
            revisor,
            enviada_en: pieza.enviada_a_aprobar_en.unwrap_or(ahora),
            decidida_en: ahora,
        },
        nota,
        auditoria: evento(
            empresa,
            Autor::equipo(actor),
            "devolver",
            ENTIDAD,
            publicacion.valor(),
            json!({"estado": pieza.estado.como_texto()}),
            json!({"estado": estado.como_texto()}),
        ),
    };
    let destinos = s.almacen.devolver(devolucion).await.map_err(de_decidir)?;
    Ok(resultado(publicacion, estado, destinos))
}

/// El motivo como texto para el mensaje de 409 (lo usa el adaptador de entrada).
pub fn motivo_en_palabras(m: MotivoAprobacion) -> &'static str {
    match m {
        MotivoAprobacion::RevisarTodo => "La empresa pide revisar todo: la aprueba Coordinación.",
        MotivoAprobacion::Formato => "Su formato pasa siempre por Coordinación.",
        MotivoAprobacion::Canal => "Sale por una cuenta cuyo contenido aprueba Coordinación.",
    }
}
