//! De las vistas que lee la base a las rutas del dominio, y del motivo de «sin ruta» al error que ven los demás módulos.

use crate::ports::outbound::RutaVista;
use ia_api::ErrorIa;
use ia_domain::{Conexion, DatosConexion, DatosRuta, MotivoSinRuta, Ruta};
use kernel::ErrorAlmacen;

/// Valida cada vista con el dominio ([`Conexion::cargar`] y [`Ruta::nueva`]) y arma las rutas. Un dato roto en la base
/// (una ruta que el dominio no acepta) corta todo con un error interno que no repite el contenido: saltarse la ruta rota
/// podría mandar el pedido a una conexión de respaldo que nadie eligió.
pub(crate) fn rutas_del_dominio(vistas: Vec<RutaVista>) -> Result<Vec<Ruta>, ErrorAlmacen> {
    vistas
        .into_iter()
        .map(|v| {
            let conexion = Conexion::cargar(DatosConexion {
                id: v.conexion.id,
                proveedor: v.conexion.proveedor,
                metodo: v.conexion.metodo,
                estado: v.conexion.estado,
                cupo_vuelve_en: v.conexion.cupo_vuelve_en,
                secreto_ref: v.conexion.secreto_ref,
            })
            .map_err(|e| ErrorAlmacen::Interno(format!("conexión de IA con un dato roto: {e}")))?;
            Ruta::nueva(DatosRuta {
                tarea: v.tarea,
                marca: v.marca,
                orden: v.orden,
                modelo: v.modelo,
                conexion,
            })
            .map_err(|e| ErrorAlmacen::Interno(format!("ruta de IA con un dato roto: {e}")))
        })
        .collect()
}

/// Por qué no hay ruta, como el error del contrato público.
pub(crate) const fn error_sin_ruta(motivo: MotivoSinRuta) -> ErrorIa {
    match motivo {
        MotivoSinRuta::SinCupo { vuelve_en } => ErrorIa::SinCupo {
            vuelve_en: Some(vuelve_en),
        },
        MotivoSinRuta::SesionVencida => ErrorIa::SesionVencida,
        MotivoSinRuta::NoHay => ErrorIa::SinRuta,
    }
}
