//! Contrasta las dos respuestas locales de 036. Nunca obtiene páginas por red.
use generador_outbound::revision::paridad::contrastar;
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

/// El contrato de transporte fija el mismo tope para los originales y para el sondeo.
fn cargar(ruta: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    const MAXIMO: u64 = 64 * 1024 * 1024;
    File::open(ruta)?.take(MAXIMO + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAXIMO {
        return Err("La respuesta del navegador supera el límite.".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// El resultado por tramo se conserva aunque otra vista difiera o no se pueda medir.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [original, pagina, umbral] = args.as_slice() else {
        return Err("Se necesitan original.json página.json umbral.".into());
    };
    let umbral = umbral.to_str().ok_or("Falta el umbral.")?.parse()?;
    let informe = contrastar(&cargar(original.as_ref())?, &cargar(pagina.as_ref())?, umbral)?;
    println!("{}", serde_json::to_string_pretty(&informe)?);
    if informe.iter().any(|v| v["coincide"] != true) {
        return Err("Hay diferencias sin decisión visual o capturas incompletas.".into());
    }
    Ok(())
}
