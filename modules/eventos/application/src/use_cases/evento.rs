//! Comandos del evento: crear (producto + evento + primera fecha + 3 recordatorios, todo o nada), editar, agregar una fecha y
//! editar una fecha. Valida con el dominio y guarda por [`GuardarEvento`]; el permiso es `eventos:manejar` y la marca del
//! evento tiene que ser una que la persona ve. Los recordatorios salen de `eventos_domain::recordatorios_iniciales`.

use super::acceso::{Entorno, persona_del_equipo, producto_visible};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CambioEvento, CargarRecordatorio, ConsultaEmpresa, EventoAntes, EventoCreado, GuardarEvento, LeerEventos,
    LeerMarcasVisibles, LeerProductos, Moneda, NuevoEvento, NuevoProducto, RecordatorioAProgramar,
    RecordatorioReprogramado, Reloj, ResolverPlantillas,
};
use eventos_api::{FechaEventoId, ProductoId};
use eventos_domain::{
    ErrorEventos, FechaEvento, MomentoRecordatorio, NuevaFecha, enlace_web, recordatorios_iniciales,
    texto_corto,
};
use kernel::{Actor, Autor, EmpresaId, MarcaId, Permiso};
use time::OffsetDateTime;

/// El tope del nombre de un evento (el nombre es el del producto y de él sale el prefijo del código).
const MAX_NOMBRE: usize = 200;

/// Lo que se llena para crear un evento.
#[derive(Debug, Clone)]
pub struct DatosDeEvento {
    pub marca: MarcaId,
    pub nombre: String,
    pub precio_centavos: i64,
    pub moneda: Moneda,
    pub dirige: Option<String>,
    /// De 0 a 100: 50 = se separa con la mitad.
    pub porcentaje_separacion: u8,
    pub enlace_grupo: Option<String>,
    pub fecha: NuevaFecha,
}

/// Valida un nombre (sin espacios de más, de 1 a 200 caracteres) y lo devuelve limpio.
fn nombre_valido(nombre: &str) -> Result<String, ErrorEventos> {
    let limpio = nombre.split_whitespace().collect::<Vec<_>>().join(" ");
    match limpio.chars().count() {
        1..=MAX_NOMBRE => Ok(limpio),
        _ => Err(ErrorEventos::Dato {
            campo: "nombre",
            motivo: "debe tener de 1 a 200 caracteres".into(),
        }),
    }
}

/// Valida el precio (0 o más) y el porcentaje de separación (de 0 a 100).
fn dinero_valido(precio_centavos: Option<i64>, porcentaje: Option<u8>) -> Result<(), ErrorEventos> {
    if precio_centavos.is_some_and(|p| p < 0) {
        return Err(ErrorEventos::Dato {
            campo: "precio",
            motivo: "no puede ser negativo".into(),
        });
    }
    if porcentaje.is_some_and(|p| p > 100) {
        return Err(ErrorEventos::Dato {
            campo: "porcentaje_separacion",
            motivo: "debe estar entre 0 y 100".into(),
        });
    }
    Ok(())
}

/// Los comandos del evento. Se arma en `apps/api` con los adaptadores de `eventos-outbound`.
pub struct ComandosDeEventos<E, M, R, P, PL, L, CR, G> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub plantillas: PL,
    pub eventos: L,
    pub recordatorios: CR,
    pub guardar: G,
}

impl<E, M, R, P, PL, L, CR, G> ComandosDeEventos<E, M, R, P, PL, L, CR, G>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    PL: ResolverPlantillas,
    L: LeerEventos,
    CR: CargarRecordatorio,
    G: GuardarEvento,
{
    /// Los recordatorios de una fecha que empieza en `inicia_en`, cada uno con la plantilla de su momento; si la empresa no
    /// tiene alguna, el recordatorio queda sin plantilla y la vista lo dice (aclarado 18). Usa `recordatorios_iniciales` del dominio.
    async fn recordatorios_de(
        &self,
        empresa: EmpresaId,
        inicia_en: OffsetDateTime,
    ) -> Result<Vec<RecordatorioAProgramar>, ErrorDeEventos> {
        let mut lista = Vec::new();
        for recordatorio in recordatorios_iniciales(inicia_en, self.entorno.ahora())? {
            let momento: MomentoRecordatorio = recordatorio.momento();
            let plantilla = self.plantillas.de_momento(empresa, momento).await?;
            lista.push(RecordatorioAProgramar {
                plantilla,
                recordatorio,
            });
        }
        Ok(lista)
    }

    /// Crea el evento con su producto, su primera fecha y sus 3 recordatorios, todo o nada (un solo método del puerto).
    pub async fn crear_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeEvento,
    ) -> Result<EventoCreado, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        if !marcas.permite(datos.marca) {
            return Err(ErrorDeEventos::NoExiste);
        }
        let nombre = nombre_valido(&datos.nombre)?;
        dinero_valido(Some(datos.precio_centavos), Some(datos.porcentaje_separacion))?;
        let fecha = FechaEvento::nueva(datos.fecha)?;
        let recordatorios = self.recordatorios_de(empresa, fecha.inicia_en()).await?;
        let nuevo = NuevoEvento {
            producto: NuevoProducto {
                marca: datos.marca,
                responsable: persona_del_equipo(actor, empresa),
                nombre,
                precio_centavos: datos.precio_centavos,
                moneda: datos.moneda,
            },
            dirige: texto_corto("dirige", datos.dirige)?,
            porcentaje_separacion: datos.porcentaje_separacion,
            enlace_grupo: enlace_web("enlace_grupo", datos.enlace_grupo)?,
            fecha,
            recordatorios,
        };
        Ok(self
            .guardar
            .crear_evento(empresa, &Autor::equipo(actor), &nuevo)
            .await?)
    }

    /// Cambia lo propio del evento y el nombre o el precio de su producto. Lo que no se pide queda igual.
    pub async fn editar_evento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        mut cambio: CambioEvento,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        let actual = producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let leido = self
            .eventos
            .evento(empresa, producto)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        let antes = EventoAntes {
            nombre: actual.nombre,
            precio_centavos: actual.precio_centavos,
            dirige: leido.dirige,
            porcentaje_separacion: leido.porcentaje_separacion,
            enlace_grupo: leido.enlace_grupo,
        };
        cambio.nombre = cambio.nombre.as_deref().map(nombre_valido).transpose()?;
        dinero_valido(cambio.precio_centavos, cambio.porcentaje_separacion)?;
        cambio.dirige = cambio.dirige.map(|t| texto_corto("dirige", t)).transpose()?;
        cambio.enlace_grupo = cambio
            .enlace_grupo
            .map(|t| enlace_web("enlace_grupo", t))
            .transpose()?;
        Ok(self
            .guardar
            .editar_evento(empresa, &Autor::equipo(actor), producto, &antes, &cambio)
            .await?)
    }

    /// Agrega una fecha al evento, con sus 3 recordatorios, todo o nada.
    pub async fn agregar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        datos: NuevaFecha,
    ) -> Result<FechaEventoId, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let fecha = FechaEvento::nueva(datos)?;
        let recordatorios = self.recordatorios_de(empresa, fecha.inicia_en()).await?;
        Ok(self
            .guardar
            .agregar_fecha(empresa, &Autor::equipo(actor), producto, &fecha, &recordatorios)
            .await?)
    }

    /// Reemplaza los datos de una fecha y reprograma sus recordatorios no enviados según la hora nueva (aclarado 20: la
    /// confirmación no se mueve; si la hora nueva de uno ya pasó, sale de inmediato). Todo o nada, y solo si la fecha y sus
    /// recordatorios siguen como se leyeron. Usa `Recordatorio::reprogramar` del dominio.
    pub async fn editar_fecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        fecha: FechaEventoId,
        datos: NuevaFecha,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::EventosManejar, true)
            .await?;
        let actual = self
            .eventos
            .fecha(empresa, fecha)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        producto_visible(&self.productos, &marcas, empresa, actual.producto).await?;
        let nueva = FechaEvento::nueva(datos)?;
        let mut reprogramados = Vec::new();
        for cargado in self.recordatorios.de_fecha(empresa, fecha).await? {
            let mut despues = cargado.recordatorio;
            if despues.reprogramar(nueva.inicia_en())? {
                reprogramados.push(RecordatorioReprogramado {
                    id: cargado.id,
                    antes: cargado.recordatorio,
                    despues,
                });
            }
        }
        Ok(self
            .guardar
            .editar_fecha(
                empresa,
                &Autor::equipo(actor),
                fecha,
                &actual,
                &nueva,
                &reprogramados,
            )
            .await?)
    }
}
