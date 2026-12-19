//! Ensaya el registro contra el receptor en memoria y pide a campañas que evalúe las respuestas observadas.
use super::SIN_MEDIDAS;
use campanas_api::{EnvioDeRespuestas, generacion::ParaGenerar};
use generador_application::{Destino, Error};
use generador_domain::revision::Revision;
use kernel::CampanaId;
use serde_json::{Value, json};
use uuid::Uuid;

/// Elige los extremos de puntuación para el ensayo. La calificación sigue a cargo de campañas.
fn elegir(q: &Value, minimo: bool) -> Value {
    let mut opciones = q["opciones"].as_array().into_iter().flatten().collect::<Vec<_>>();
    opciones.sort_by_key(|o| {
        (
            o["descalifica"] == true,
            -o["puntos"].as_i64().unwrap_or_default(),
        )
    });
    if minimo {
        opciones.reverse();
    }
    let primera = opciones.first().map(|o| o["texto"].clone()).unwrap_or_default();
    if q["tipo"] == "opcion_unica" {
        return primera;
    }
    let lista = opciones
        .into_iter()
        .filter(|o| {
            let puntos = o["puntos"].as_i64().unwrap_or_default();
            if minimo {
                o["descalifica"] == true || puntos < 0
            } else {
                o["descalifica"] != true && puntos > 0
            }
        })
        .map(|o| o["texto"].clone())
        .collect::<Vec<_>>();
    if lista.is_empty() {
        json!([primera])
    } else {
        Value::Array(lista)
    }
}

/// Produce únicamente valores de ensayo, incluso si hay nombres o teléfonos en el contexto.
fn respuestas(c: &Value, minimo: bool) -> Result<Value, Error> {
    let mut r = json!({});
    for q in c["preguntas"].as_array().ok_or(SIN_MEDIDAS)? {
        let id = q["id"].as_str().ok_or(SIN_MEDIDAS)?;
        r[id] = match q["tipo"].as_str() {
            Some("nombre") => json!("Persona de prueba"),
            Some("whatsapp") => json!("999999999"),
            Some("email") => json!("persona@example.test"),
            Some("consentimiento") => json!(true),
            Some("sesion") => c["sesiones"][0]["id"].clone(),
            Some("palabra_clave") => q["palabra"].clone(),
            Some("opcion_unica" | "opcion_multiple") => elegir(q, minimo),
            _ => json!("Ensayo"),
        };
    }
    Ok(r)
}

/// Normaliza el mismo conjunto de tipos admitido por el receptor del registro de campaña.
fn envio(paso: i16, completo: bool, r: &Value) -> Result<EnvioDeRespuestas, Error> {
    let mut respuestas = Vec::new();
    for (id, v) in r.as_object().ok_or(SIN_MEDIDAS)? {
        let valores = match v {
            Value::String(t) => vec![t.clone()],
            Value::Bool(true) => vec!["true".into()],
            Value::Bool(false) | Value::Null => Vec::new(),
            Value::Array(lista) => lista
                .iter()
                .map(|t| t.as_str().map(str::to_owned).ok_or(SIN_MEDIDAS))
                .collect::<Result<_, _>>()?,
            _ => return Err(SIN_MEDIDAS),
        };
        respuestas.push((Uuid::parse_str(id).map_err(|_| SIN_MEDIDAS)?, valores));
    }
    Ok(EnvioDeRespuestas {
        paso,
        completo,
        respuestas,
    })
}

/// Cuando no existe un recorrido que descalifique, el informe no inventa una prueba negativa.
pub(super) async fn casos(
    c: &Value,
    d: Destino,
    servidor: &impl ParaGenerar,
    ahora: &str,
) -> Result<Vec<Value>, Error> {
    let corto = c["registro"] == "formulario";
    let pagina = if corto { "landing" } else { "registro" };
    let alta = respuestas(c, false)?;
    let caso = |id: &str, datos: &Value, fecha: &str| json!({"id":id,"pagina":pagina,"respuestas":datos,"ahora":fecha,"simular_409":id=="registro_nuevo"});
    let mut lista = vec![
        caso("sin_consentimiento", &alta, ahora),
        caso(if corto { "corto" } else { "calificado" }, &alta, ahora),
        caso("registro_nuevo", &alta, ahora),
    ];
    if !corto && c["filtro"] == true {
        let baja = respuestas(c, true)?;
        let evaluaciones = servidor
            .evaluar_ensayo(d.empresa, CampanaId::desde(d.campana), &[envio(1, true, &baja)?])
            .await
            .map_err(super::super::traducir)?;
        if evaluaciones.first().is_some_and(|e| e.calificado == Some(false)) {
            lista.push(caso("no_calificado", &baja, ahora));
        }
    }
    if !c["sesiones"][0].is_null() {
        let mut vencido = caso("pasado", &alta, "9999-12-31T23:59:59Z");
        vencido["pagina"] = json!("landing");
        lista.push(vencido);
    }
    if c["link_pago"].is_string() {
        let mut pago = caso("pago", &alta, ahora);
        pago["pagina"] = json!("landing");
        lista.push(pago);
    }
    Ok(lista)
}

/// Solo puede haber una conversión por evento y debe llevar el mismo identificador observado al enviar.
fn conversiones(caso: &Value, finalizado: &Value, califica: bool) -> bool {
    let Some(eventos) = caso["eventos"].as_array() else {
        return false;
    };
    [
        ("Lead", "lead"),
        ("CompleteRegistration", "complete_registration"),
    ]
    .iter()
    .all(|(nombre, id)| {
        let mut vistos = eventos.iter().filter(|e| e["nombre"] == *nombre);
        if !califica {
            return vistos.next().is_none();
        }
        vistos
            .next()
            .is_some_and(|e| e["id"].is_string() && e["id"] == finalizado["event_ids"][id])
            && vistos.next().is_none()
    })
}

/// Comprueba la secuencia de envíos aceptados y separa el único reintento con nuevo identificador.
fn secuencia(c: &Value, caso: &Value, envios: &[Value]) -> bool {
    let varios = c["preguntas"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|q| q["paso"].as_i64().is_some_and(|n| n > 1));
    let reintento = caso["id"] == "registro_nuevo";
    if envios.len() != 1 + usize::from(varios) + usize::from(reintento) {
        return false;
    }
    if reintento
        && (envios[0]["estado_http"] != 409
            || envios[0]["registro_id"] == envios[1]["registro_id"]
            || envios[0]["completo"] != envios[1]["completo"])
    {
        return false;
    }
    let aceptados = &envios[usize::from(reintento)..];
    let primero = &aceptados[0];
    let ultimo = &aceptados[aceptados.len() - 1];
    ultimo["completo"] == true
        && primero["registro_id"] == ultimo["registro_id"]
        && (!varios
            || (primero["paso"] == 1
                && primero["completo"] == false
                && primero["calificado"].is_null()
                && primero["puntaje"].is_null()))
        && aceptados.iter().all(|e| e["estado_http"] == 202)
        && envios.iter().all(|e| {
            e["acepta_privacidad"] == true
                && e["consentimiento_version"] == c["consentimiento"]["version"]
                && e["registro_id"]
                    .as_str()
                    .is_some_and(|s| Uuid::parse_str(s).is_ok())
        })
}

/// Los datos del navegador solo viven durante el cotejo. El informe conserva resultados sin respuestas.
pub(super) async fn comprobar(
    r: &mut Revision,
    c: &Value,
    casos: &Value,
    d: Destino,
    servidor: &impl ParaGenerar,
) -> Result<(), Error> {
    let mut pedidos = Vec::new();
    let mut observados = Vec::new();
    for caso in casos.as_array().ok_or(SIN_MEDIDAS)? {
        let id = caso["id"].as_str().ok_or(SIN_MEDIDAS)?;
        let envios = caso["envios"].as_array().ok_or(SIN_MEDIDAS)?;
        let casilla = &caso["casilla"];
        match id {
            "sin_consentimiento" => r.exigir(
                "casilla_paso_1",
                id,
                envios.is_empty()
                    && casilla["paso"] == 1
                    && casilla["marcada"] == false
                    && casilla["obligatoria"] == true
                    && casilla["avanzo_sin_aceptar"] == false
                    && casilla["guardo_sin_aceptar"] == false,
                "La casilla no protege el primer paso.",
            ),
            "pasado" => r.exigir(
                "pasado",
                id,
                caso["aviso"] == true && caso["activos"] == 0 && envios.is_empty(),
                "El registro no se cerró al terminar el evento.",
            ),
            "pago" => r.exigir(
                "pago",
                id,
                caso["pagos"].as_u64().is_some_and(|n| n > 0)
                    && caso["destino"].as_str().is_some_and(|s| s.ends_with("/gracias/")),
                "Falta el pago al terminar el registro.",
            ),
            _ => {
                let califica = id != "no_calificado";
                let destino = format!(
                    "{}gracias/{}",
                    c["base"].as_str().ok_or(SIN_MEDIDAS)?,
                    if califica { "" } else { "?r=nc" }
                );
                let control = match id {
                    "corto" => "registro_corto",
                    "calificado" => "cuestionario_calificado",
                    "no_calificado" => "cuestionario_no_calificado",
                    _ => "registro_nuevo",
                };
                r.exigir(
                    control,
                    id,
                    caso["destino"] == destino && secuencia(c, caso, envios),
                    "El formulario no completó el recorrido esperado.",
                );
                if let Some(fin) = envios.last() {
                    r.exigir(
                        "crm",
                        id,
                        conversiones(caso, fin, califica),
                        "Las conversiones no coinciden con el registro final.",
                    );
                }
                for e in envios {
                    let paso = e["paso"]
                        .as_i64()
                        .and_then(|n| i16::try_from(n).ok())
                        .ok_or(SIN_MEDIDAS)?;
                    pedidos.push(envio(
                        paso,
                        e["completo"].as_bool().ok_or(SIN_MEDIDAS)?,
                        &e["respuestas"],
                    )?);
                    observados.push((id, e, califica));
                }
            }
        }
    }
    let resultados = servidor
        .evaluar_ensayo(d.empresa, CampanaId::desde(d.campana), &pedidos)
        .await
        .map_err(|_| SIN_MEDIDAS)?;
    if resultados.len() != pedidos.len() {
        return Err(SIN_MEDIDAS);
    }
    for ((id, e, califica), resultado) in observados.into_iter().zip(resultados) {
        r.exigir(
            "crm",
            id,
            resultado.calificado == e["calificado"].as_bool()
                && resultado.puntaje.map(i64::from) == e["puntaje"].as_i64()
                && resultado.calificado.is_none_or(|v| v == califica),
            "La calificación no coincide con el servidor.",
        );
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// El parcial no es una segunda inscripción y nunca autoriza conversiones para un descalificado.
    #[test]
    fn dos_pasos_con_un_solo_id() {
        // Aceptación: 033-R2 033-R3
        let c = json!({"preguntas":[{"paso":1},{"paso":2}],"consentimiento":{"version":"v1"}});
        let p = json!({"paso":1,"completo":false,"registro_id":Uuid::now_v7(),"estado_http":202,"acepta_privacidad":true,"consentimiento_version":"v1"});
        let mut f = p.clone();
        f["completo"] = true.into();
        f["paso"] = 2.into();
        let caso = json!({"id":"calificado","eventos":[]});
        assert!(secuencia(&c, &caso, &[p.clone(), f.clone()]));
        assert!(conversiones(&caso, &f, false));
        assert!(!conversiones(&caso, &f, true));
        assert!(!secuencia(&c, &caso, &[p.clone(), f.clone(), f.clone()]));
        f["registro_id"] = json!(Uuid::now_v7());
        assert!(!secuencia(&c, &caso, &[p, f]));
    }
}
