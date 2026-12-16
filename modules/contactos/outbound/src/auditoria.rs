//! Cómo se anota en `contactos.auditoria` cada cambio de contactos (015-R12): arma el evento común de [`kernel`] con lo que
//! cambió. Lo usa `escritura.rs` dentro de la transacción del cambio; las sentencias son las de `plataforma::auditoria`.
//! No se guardan nombres, documentos, teléfonos ni correos (datos personales): la fila dice qué cambió con etiquetas y con
//! el id del contacto.

use crate::filas::FilaContacto;
use contactos_domain::{Consentimiento, Contacto, TipoIdentidad};
use kernel::{
    Autor, Cambios, CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen, ErrorAuditoria,
    EventoAuditoria,
};
use serde_json::{Value, json};
use sqlx::PgConnection;

/// El `INSERT` en `contactos.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("contactos");
/// El `SELECT` de una página de `contactos.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("contactos");

/// Lo que cambia es el contacto: su `entidad_id` es el id del contacto, como lo nombra la API (`…/contactos/{contacto}`).
const ENTIDAD: &str = "contacto";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de contacto inválida: {e}"))
}

/// Crear: antes no había nada; después, qué clases de identidad tiene y si tiene nombre y documento (sin los valores).
pub(crate) fn al_crear(
    autor: &Autor,
    empresa: EmpresaId,
    contacto: &Contacto,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let tipos: Vec<&str> = contacto.identidades.iter().map(|i| i.tipo.como_texto()).collect();
    let despues = json!({
        "identidades": tipos,
        "con_nombre": contacto.nombre.is_some(),
        "con_documento": contacto.documento.is_some(),
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(EventoAuditoria::nuevo(empresa, autor.clone(), "crear", ENTIDAD)
        .sobre(contacto.id.valor())
        .con_cambios(cambios))
}

/// Cómo se anota un campo personal que cambió, sin su valor: si había algo antes y qué quedó después.
fn etiquetas(habia: bool, hay: bool) -> (Value, Value) {
    let antes = if habia { "con_valor" } else { "sin_valor" };
    let despues = match (habia, hay) {
        (_, false) => "sin_valor",
        (true, true) => "otro_valor",
        (false, true) => "con_valor",
    };
    (json!(antes), json!(despues))
}

/// Un contacto tal como quedó tras editarlo, con el nombre y el documento de antes. Es lo que devuelve la sentencia de
/// editar.
#[derive(sqlx::FromRow)]
pub(crate) struct FilaCambio {
    #[sqlx(flatten)]
    pub(crate) fila: FilaContacto,
    pub(crate) nombre_antes: Option<String>,
    pub(crate) tipo_documento_antes: Option<String>,
    pub(crate) numero_documento_antes: Option<String>,
}

/// Editar: solo los campos que de verdad cambiaron, con etiquetas y sin valores. `None` si no cambió ninguno (se mandó lo
/// mismo que ya había): sube la versión, pero no hay nada que anotar. `despues` es el contacto como quedó; el nombre y el
/// documento de antes salen de la propia sentencia.
pub(crate) fn al_editar(
    autor: &Autor,
    empresa: EmpresaId,
    despues: &Contacto,
    nombre_antes: Option<&str>,
    documento_antes: Option<(&str, &str)>,
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let nombre_despues = despues.nombre.as_ref().map(|n| n.como_texto());
    let documento_despues = despues
        .documento
        .as_ref()
        .map(|d| (d.tipo.como_texto(), d.numero.como_texto()));
    // Solo entra el campo cuyo valor de verdad cambió; las etiquetas no dicen eso por sí solas (con_valor → otro_valor).
    let campos = [
        (
            "nombre",
            nombre_antes != nombre_despues,
            etiquetas(nombre_antes.is_some(), nombre_despues.is_some()),
        ),
        (
            "documento",
            documento_antes != documento_despues,
            etiquetas(documento_antes.is_some(), documento_despues.is_some()),
        ),
    ];
    let cambios = Cambios::diferencias(
        campos
            .into_iter()
            .filter(|(_, cambio, _)| *cambio)
            .map(|(nombre, _, (a, d))| (nombre, a, d)),
    )
    .map_err(interno)?;
    if cambios.es_vacio() {
        return Ok(None);
    }
    Ok(Some(
        EventoAuditoria::nuevo(empresa, autor.clone(), "editar", ENTIDAD)
            .sobre(despues.id.valor())
            .con_cambios(cambios),
    ))
}

/// Registrar un consentimiento: antes no había nada de esa fila; después, finalidad, canal y si acepta. La `fuente` es texto
/// libre de quien registra y podría traer datos personales: no se audita (015-R20); queda en `contactos.consentimientos`.
pub(crate) fn al_registrar_consentimiento(
    autor: &Autor,
    empresa: EmpresaId,
    contacto: uuid::Uuid,
    consentimiento: &Consentimiento,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "finalidad": consentimiento.finalidad.como_texto(),
        "canal": consentimiento.canal.como_texto(),
        "otorgado": consentimiento.otorgado,
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "registrar_consentimiento", ENTIDAD)
            .sobre(contacto)
            .con_cambios(cambios),
    )
}

/// Qué hizo una aceptación de landing: qué coberturas aceptó, cuántas filas nuevas dejó, y si completó el nombre o sumó el correo
/// (solo sí o no, nunca el dato).
pub(crate) struct QueHizoLaAceptacion<'a> {
    pub(crate) nombre_completado: bool,
    pub(crate) correo_agregado: bool,
    pub(crate) cubre: &'a [CoberturaConsentimiento],
    /// Cuántas de esas coberturas eran nuevas (el resto ya estaba vigente con la misma prueba).
    pub(crate) consentimientos_nuevos: u64,
}

/// Aceptar desde una landing: antes no había nada de esa fila; después, las coberturas que aceptó (`finalidad/canal`), cuántas
/// filas eran nuevas y si se completó el nombre o se sumó el correo (solo sí o no). Nunca el nombre, el correo, la IP ni el texto: son
/// datos personales o prueba del consentimiento.
pub(crate) fn al_aceptar_desde_landing(
    autor: &Autor,
    empresa: EmpresaId,
    contacto: ContactoId,
    hecho: &QueHizoLaAceptacion<'_>,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let cubre: Vec<String> = hecho
        .cubre
        .iter()
        .map(|c| format!("{}/{}", c.finalidad.como_texto(), c.canal.como_texto()))
        .collect();
    let despues = json!({
        "otorgado": true,
        "cubre": cubre,
        "consentimientos_nuevos": hecho.consentimientos_nuevos,
        "nombre_completado": hecho.nombre_completado,
        "correo_agregado": hecho.correo_agregado,
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "aceptar_desde_landing", ENTIDAD)
            .sobre(contacto.valor())
            .con_cambios(cambios),
    )
}

/// Agregar una identidad: antes no había nada de esa fila; después, de qué tipo es y si quedó como principal de su tipo. Nunca
/// el valor (un teléfono o un correo son datos personales).
pub(crate) fn al_agregar_identidad(
    autor: &Autor,
    empresa: EmpresaId,
    contacto: ContactoId,
    tipo: TipoIdentidad,
    es_principal: bool,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({"tipo": tipo.como_texto(), "es_principal": es_principal});
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "agregar_identidad", ENTIDAD)
            .sobre(contacto.valor())
            .con_cambios(cambios),
    )
}

/// Quitar una identidad: antes, de qué tipo era y si era la principal de su tipo; después, nada. Nunca el valor.
pub(crate) fn al_quitar_identidad(
    autor: &Autor,
    empresa: EmpresaId,
    contacto: ContactoId,
    tipo: &str,
    era_principal: bool,
) -> Result<EventoAuditoria, ErrorAlmacen> {
    let antes = json!({"tipo": tipo, "es_principal": era_principal});
    let cambios = Cambios::nuevo(antes, Value::Null).map_err(interno)?;
    Ok(
        EventoAuditoria::nuevo(empresa, autor.clone(), "quitar_identidad", ENTIDAD)
            .sobre(contacto.valor())
            .con_cambios(cambios),
    )
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    transaccion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(transaccion, SQL_INSERTAR, evento).await
}
