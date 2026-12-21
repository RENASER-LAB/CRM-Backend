//! Con qué cobra una marca, guardado por el módulo de integraciones (por su API). Aquí está la forma del JSON: se lee validando con el
//! dominio, así que un dato que no cumple sus reglas es un error y nunca se le muestra a quien paga.

use crate::auditoria;
use crate::filas::corrupto;
use empresas_api::ConsultaMarcas;
use integraciones_api::{CobroGuardado, LeerCobroGuardado};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;
use uuid::Uuid;
use ventas_application::ports::outbound::{LeerDatosDeCobro, LeerNombreDeMarca};
use ventas_domain::{CuentaBancaria, CuentaYape, DatosDeCobro, ErrorVentas, MedioCobro, Moneda};

/// Lee los datos de cobro con el módulo de integraciones.
#[derive(Clone)]
pub struct CobrosDeIntegraciones<I>(pub I);

impl<I: LeerCobroGuardado> LeerDatosDeCobro for CobrosDeIntegraciones<I> {
    /// Pregunta [`LeerCobroGuardado::cobro_de`] y arma los datos con [`datos_de`]; sin nada guardado, vacíos.
    async fn datos_de_cobro(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<DatosDeCobro, ErrorAlmacen> {
        match self.0.cobro_de(empresa, marca).await? {
            Some(c) => cobro_a_dominio(&c),
            None => Ok(DatosDeCobro::default()),
        }
    }
}

/// El texto de un campo obligatorio.
fn texto<'a>(v: &'a Value, campo: &'static str) -> Result<&'a str, ErrorVentas> {
    v.get(campo)
        .and_then(Value::as_str)
        .ok_or_else(|| ErrorVentas::dato(campo, "falta o no es texto"))
}

/// El Yape guardado, con el id del archivo de su QR si lo tiene.
fn yape_de(v: &Value) -> Result<CuentaYape, ErrorVentas> {
    let qr = match v.get("qr") {
        None | Some(Value::Null) => None,
        Some(id) => Some(
            id.as_str()
                .and_then(|t| Uuid::parse_str(t).ok())
                .ok_or_else(|| ErrorVentas::dato("qr", "no es un archivo"))?,
        ),
    };
    CuentaYape::nueva(texto(v, "celular")?, texto(v, "titular")?, qr)
}

/// Una cuenta guardada.
fn cuenta_de(v: &Value) -> Result<CuentaBancaria, ErrorVentas> {
    CuentaBancaria::nueva(
        texto(v, "banco")?,
        Moneda::desde_texto(texto(v, "moneda")?)?,
        texto(v, "numero")?,
        v.get("interbancario").and_then(Value::as_str),
        texto(v, "titular")?,
    )
}

/// Arma los datos de cobro desde `{"yape": {…}, "cuentas": […]}` y los medios ofrecidos.
fn datos_de(datos: &Value, medios: &[String]) -> Result<DatosDeCobro, ErrorVentas> {
    let yape = datos
        .get("yape")
        .filter(|y| !y.is_null())
        .map(yape_de)
        .transpose()?;
    let cuentas = datos
        .get("cuentas")
        .and_then(Value::as_array)
        .map(|c| c.iter().map(cuenta_de).collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();
    let medios = medios
        .iter()
        .map(|m| MedioCobro::desde_texto(m))
        .collect::<Result<_, _>>()?;
    DatosDeCobro::nuevos(yape, cuentas, medios)
}

/// Lee un cobro guardado validando con el dominio. La usan la página y los ajustes.
pub fn cobro_a_dominio(c: &CobroGuardado) -> Result<DatosDeCobro, ErrorAlmacen> {
    datos_de(&c.datos, &c.medios).map_err(corrupto)
}

/// Lo inverso de [`cobro_a_dominio`]: la forma en que se guardan los datos de cobro.
pub fn cobro_a_guardar(d: &DatosDeCobro) -> CobroGuardado {
    let yape = d
        .yape()
        .map(|y| json!({"celular": y.celular(), "titular": y.titular(), "qr": y.qr()}));
    let cuentas: Vec<Value> = d
        .cuentas()
        .iter()
        .map(|c| {
            json!({
                "banco": c.banco(), "moneda": c.moneda().como_texto(), "numero": c.numero(),
                "interbancario": c.interbancario(), "titular": c.titular(),
            })
        })
        .collect();
    CobroGuardado {
        datos: json!({"yape": yape, "cuentas": cuentas}),
        medios: d.ofrecidos().iter().map(|m| m.como_texto().to_owned()).collect(),
    }
}

/// Anota en la auditoría de ventas el cambio de un cobro, con el antes y el después, en la transacción de `conexion`. Si alguien
/// cambia el número al que pagan las personas, aquí queda quién y cuál era.
pub async fn anotar_cobro_en(
    conexion: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    (id, marca): (Uuid, Option<MarcaId>),
    (antes, despues): (Option<&CobroGuardado>, &CobroGuardado),
) -> Result<(), ErrorAlmacen> {
    if let Some(evento) = auditoria::al_cambiar_cobro(autor, empresa, id, marca, antes, despues)? {
        auditoria::anotar(conexion, &evento).await?;
    }
    Ok(())
}

/// El nombre de una marca con cualquier [`ConsultaMarcas`]; `apps/api` le pasa el servicio de marcas de empresas.
pub struct NombresDeMarcas<C>(pub Arc<C>);

impl<C: ConsultaMarcas> LeerNombreDeMarca for NombresDeMarcas<C> {
    /// Pregunta [`ConsultaMarcas::marca`], que solo mira las de esa empresa.
    async fn nombre_de_marca(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> Result<Option<String>, ErrorAlmacen> {
        Ok(self.0.marca(empresa, marca).await?.map(|m| m.nombre))
    }
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn lee_lo_guardado_y_rechaza_lo_que_no_cumple_las_reglas() {
        let bueno = json!({
            "yape": {"celular": "987654321", "titular": "Renaser", "qr": "01980000-0000-7000-8000-000000000001"},
            "cuentas": [{"banco": "BCP", "moneda": "PEN", "numero": "1911234567", "interbancario": null, "titular": "Renaser"}],
        });
        let ambos = ["transferencia".to_owned(), "yape".to_owned()];
        let d = datos_de(&bueno, &ambos).unwrap();
        assert_eq!(
            d.medios_en(Moneda::Pen),
            [MedioCobro::Transferencia, MedioCobro::Yape]
        );
        assert!(d.yape().unwrap().qr().is_some());
        assert_eq!(cobro_a_dominio(&cobro_a_guardar(&d)).unwrap(), d, "ida y vuelta");
        assert_eq!(datos_de(&json!({}), &[]).unwrap(), DatosDeCobro::default());
        for malo in [
            json!({"yape": {"celular": "123", "titular": "Renaser"}}),
            json!({"yape": {"celular": "987654321"}}),
            json!({"yape": {"celular": "987654321", "titular": "Renaser", "qr": "x"}}),
            json!({"cuentas": [{"banco": "BCP"}]}),
        ] {
            assert!(datos_de(&malo, &[]).is_err(), "{malo}");
        }
        assert!(
            datos_de(&json!({}), &["yape".to_owned()]).is_err(),
            "ofrece Yape sin sus datos"
        );
    }
}
