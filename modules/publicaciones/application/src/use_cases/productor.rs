//! El arnés del agente: produce una publicación completa a partir de un pedido y la deja por aprobar. Carga la marca y la
//! regla de la red (sin regla configurada falla antes de gastar nada), elige la forma de producir según el formato
//! (`carrusel`, `post` o `flyer`), y entrega con `entrega`. «La IA no hace, el sistema ejecuta»: el modelo solo devuelve
//! texto o imágenes; todo lo que se guarda lo guarda este código, en nombre de quien pidió. Lo llama [`super::Procesador`]
//! a través de [`ProducirPublicacion`]; usa todos los puertos de salida.

use super::borrador::Borrador;
use super::carrusel;
use super::entrada::EntradaTrabajo;
use super::entrega::entregar;
use super::error::ErrorProducir;
use super::flyer;
use super::post;
use super::sesion::Sesion;
use super::topes::{Presupuesto, Topes};
use crate::ports::outbound::{
    BuscarFuentes, CargarPublicacion, CargarReglaRed, DejarPorAprobar, Entorno, GuardarArchivoDeLamina,
    GuardarImagen, GuardarPublicacion, LeerMarca, Modelos, Prompts, Render,
};
use kernel::{EmpresaId, MarcaId};
use publicaciones_domain::{Formato, Plataforma, ReglaLaminas};
use std::future::Future;
use uuid::Uuid;

/// Lo que produjo un trabajo, para el resultado que guarda la cola.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Producida {
    pub publicacion: Uuid,
    pub formato: Formato,
    pub laminas: usize,
    /// Los avisos del dominio, en palabras: la persona que aprueba los decide.
    pub avisos: Vec<String>,
    pub pasos: u16,
    pub imagenes: u16,
}

/// Producir la publicación de un pedido. Lo implementa [`Productor`]; en las pruebas del trabajador, un doble.
pub trait ProducirPublicacion: Send + Sync {
    /// Produce, entrega y deja por aprobar. El cupo agotado y la sesión vencida vuelven como errores propios para que el
    /// trabajador espere o avise.
    fn producir(
        &self,
        empresa: EmpresaId,
        entrada: &EntradaTrabajo,
    ) -> impl Future<Output = Result<Producida, ErrorProducir>> + Send;
}

/// Todos los puertos del arnés, juntos para armarlo de una vez.
pub struct Puertos<E, Rg, M, A, Rn, Pr, B, Mr, T> {
    /// Guardar, cargar y dejar por aprobar la publicación.
    pub escritura: E,
    /// La regla de cada red.
    pub reglas: Rg,
    /// La IA: redactar, juzgar y pintar.
    pub modelos: M,
    /// Guardar las imágenes.
    pub archivos: A,
    /// Las plantillas de `render`.
    pub render: Rn,
    /// Los prompts vigentes.
    pub prompts: Pr,
    /// La biblioteca de transcripciones.
    pub fuentes: B,
    /// La marca.
    pub marcas: Mr,
    /// La hora y los ids.
    pub entorno: T,
}

/// El arnés. Se arma con [`Productor::nuevo`] y los topes y el rango de láminas del carrusel que decide el cliente.
pub struct Productor<E, Rg, M, A, Rn, Pr, B, Mr, T> {
    puertos: Puertos<E, Rg, M, A, Rn, Pr, B, Mr, T>,
    topes: Topes,
    laminas_carrusel: ReglaLaminas,
}

impl<E, Rg, M, A, Rn, Pr, B, Mr, T> Productor<E, Rg, M, A, Rn, Pr, B, Mr, T> {
    /// Arma el arnés con sus puertos, los topes de cada trabajo y el rango de láminas de un carrusel (por cliente).
    pub fn nuevo(
        puertos: Puertos<E, Rg, M, A, Rn, Pr, B, Mr, T>,
        topes: Topes,
        laminas_carrusel: ReglaLaminas,
    ) -> Self {
        Self {
            puertos,
            topes,
            laminas_carrusel,
        }
    }
}

impl<E, Rg, M, A, Rn, Pr, B, Mr, T> Productor<E, Rg, M, A, Rn, Pr, B, Mr, T>
where
    E: GuardarPublicacion + CargarPublicacion + GuardarArchivoDeLamina + DejarPorAprobar,
    Rg: CargarReglaRed,
    M: Modelos,
    A: GuardarImagen,
    Rn: Render,
    Pr: Prompts,
    B: BuscarFuentes,
    Mr: LeerMarca,
    T: Entorno,
{
    /// Marca como usada por la marca la fuente de la biblioteca que sustenta la publicación, para que no se repita en esa
    /// cuenta. Si falla no cambia el resultado (la publicación ya quedó por aprobar): solo lo deja en las trazas.
    async fn marcar_fuente_usada(&self, empresa: EmpresaId, marca: MarcaId, borrador: &Borrador) {
        let Some(f) = &borrador.fuente_usada else { return };
        if let Err(e) = self
            .puertos
            .fuentes
            .marcar_usada(empresa, marca, &f.fuente_id)
            .await
        {
            tracing::warn!(error = %e, "no se pudo marcar la fuente como usada");
        }
    }

    /// El rango de láminas del pedido: el cliente fija el del carrusel; si la persona pidió una cantidad, tiene que caber.
    fn regla_de_laminas(&self, entrada: &EntradaTrabajo) -> Result<ReglaLaminas, ErrorProducir> {
        match entrada.laminas {
            None => Ok(self.laminas_carrusel),
            Some(n) => {
                let n = usize::from(n);
                self.laminas_carrusel.comprobar(n).map_err(|_| {
                    ErrorProducir::PedidoIncompleto(format!(
                        "se pidieron {n} láminas y el rango de la cuenta es de {} a {}",
                        self.laminas_carrusel.minimo(),
                        self.laminas_carrusel.maximo()
                    ))
                })?;
                Ok(ReglaLaminas::nueva(n, n)?)
            }
        }
    }
}

impl<E, Rg, M, A, Rn, Pr, B, Mr, T> ProducirPublicacion for Productor<E, Rg, M, A, Rn, Pr, B, Mr, T>
where
    E: GuardarPublicacion + CargarPublicacion + GuardarArchivoDeLamina + DejarPorAprobar,
    Rg: CargarReglaRed,
    M: Modelos,
    A: GuardarImagen,
    Rn: Render,
    Pr: Prompts,
    B: BuscarFuentes,
    Mr: LeerMarca,
    T: Entorno,
{
    /// Carga la marca y la regla de la red, produce el borrador según el formato con un presupuesto nuevo y lo entrega.
    /// Falla sin gastar nada si la marca ya no está activa o no hay regla de red; el resto de los fallos vienen de los
    /// formatos (`carrusel`, `post`, `flyer`) y de `entrega`.
    async fn producir(
        &self,
        empresa: EmpresaId,
        entrada: &EntradaTrabajo,
    ) -> Result<Producida, ErrorProducir> {
        let formato = Formato::desde_texto(&entrada.formato)?;
        let plataforma = Plataforma::desde_texto(&entrada.plataforma)?;
        let marca = self
            .puertos
            .marcas
            .marca(empresa, MarcaId::desde(entrada.marca))
            .await?
            .filter(|m| m.activa)
            .ok_or(ErrorProducir::MarcaNoDisponible)?;
        let regla_red = self
            .puertos
            .reglas
            .regla(empresa, marca.id, plataforma, formato)
            .await?
            .ok_or(ErrorProducir::SinReglaDeRed)?;
        let regla_laminas = if formato == Formato::Carrusel {
            self.regla_de_laminas(entrada)?
        } else {
            self.laminas_carrusel
        };
        let mut sesion = Sesion {
            empresa,
            marca: &marca,
            modelos: &self.puertos.modelos,
            prompts: &self.puertos.prompts,
            reloj: &self.puertos.entorno,
            presupuesto: Presupuesto::nuevo(self.topes, self.puertos.entorno.ahora()),
        };
        let borrador: Borrador = match formato {
            Formato::Carrusel => {
                let pedido = carrusel::Pedido {
                    entrada,
                    regla_red: &regla_red,
                    regla_laminas,
                };
                carrusel::producir(&mut sesion, &pedido, &self.puertos.fuentes, &self.puertos.render).await?
            }
            Formato::Imagen => post::producir(&mut sesion, entrada, &regla_red).await?,
            Formato::Flyer => {
                let pedido = flyer::Pedido {
                    entrada,
                    regla_red: &regla_red,
                };
                flyer::producir(&mut sesion, &pedido, &self.puertos.render).await?
            }
        };
        entregar(
            &self.puertos.escritura,
            &self.puertos.archivos,
            empresa,
            entrada,
            &borrador,
        )
        .await?;
        self.marcar_fuente_usada(empresa, marca.id, &borrador).await;
        Ok(Producida {
            publicacion: entrada.publicacion,
            formato,
            laminas: borrador.laminas.len(),
            avisos: borrador.avisos.iter().map(|a| a.mensaje.clone()).collect(),
            pasos: sesion.presupuesto.pasos(),
            imagenes: sesion.presupuesto.imagenes(),
        })
    }
}
