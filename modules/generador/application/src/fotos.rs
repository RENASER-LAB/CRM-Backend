//! La autorización sobre el ponente es independiente de la aprobación humana del archivo.
use super::{Actor, Destino, Error, Material, Puertos, Servicio, Trabajo, Uuid};

/// Cada espera puede coincidir con una revocación. Comprueba antes de crear, guardar y entregar.
async fn preparar<A, S, G>(
    cantidad: u8,
    comprobar: impl Fn() -> A,
    simular: impl Fn(u8) -> S,
    guardar: impl Fn(Vec<u8>) -> G,
) -> Result<Vec<Uuid>, Error>
where
    A: Future<Output = Result<(), Error>>,
    S: Future<Output = Result<Vec<u8>, Error>>,
    G: Future<Output = Result<Uuid, Error>>,
{
    let mut archivos = Vec::new();
    for i in 0..cantidad {
        comprobar().await?;
        let png = simular(i).await?;
        comprobar().await?;
        let archivo = guardar(png).await?;
        if archivos.contains(&archivo) {
            return Err(Error::Conflicto);
        }
        archivos.push(archivo);
    }
    comprobar().await?;
    Ok(archivos)
}

impl<P: Puertos> Servicio<P> {
    /// Renueva la reserva y vuelve a leer la sesión y los permisos de todos los recursos elegidos.
    async fn confirmar_foto(&self, t: &Trabajo, m: &Material) -> Result<(), Error> {
        if !self.0.registrar(t, super::Cambio::Avance).await? {
            return Err(Error::Conflicto);
        }
        let actor = self.0.actor(t.usuario).await?;
        let vigente = self
            .0
            .material(&actor, t.destino, Some(&t.seleccion), true)
            .await?;
        if vigente.marca != m.marca || vigente.version != m.version || vigente.contexto != m.contexto {
            return Err(Error::Conflicto);
        }
        Ok(())
    }

    /// Solo asocia el lote completo al trabajo cuando su entrega sigue autorizada.
    pub(super) async fn generar_fotos(&self, t: &mut Trabajo, m: Material, n: u8) -> Result<(), Error> {
        let archivos = preparar(
            n,
            || self.confirmar_foto(t, &m),
            |i| self.0.simular_foto(t, i),
            |png| self.0.guardar_foto(t, png),
        )
        .await?;
        t.informe.archivos = archivos;
        t.informe.avisos =
            vec!["Imágenes sintéticas de prueba. Cada una requiere aprobación individual.".into()];
        Ok(())
    }

    /// Ni la vista previa ni la aprobación pueden seleccionar un archivo de otro resultado.
    async fn propuesta(
        &self,
        a: &Actor,
        d: Destino,
        id: Uuid,
        archivo: Uuid,
    ) -> Result<(Trabajo, Material), Error> {
        self.0.material(a, d, None, true).await?;
        let t = self.0.ver(d, id).await?;
        if t.estado != "terminado"
            || t.seleccion.cantidad_fotos_ia.is_none()
            || !t.informe.archivos.contains(&archivo)
        {
            return Err(Error::NoExiste);
        }
        t.seleccion.validar()?;
        let m = self.0.material(a, d, Some(&t.seleccion), true).await?;
        Ok((t, m))
    }

    /// La salida privada se limita a imágenes emitidas por este trabajo.
    pub async fn vista_foto(&self, a: &Actor, d: Destino, id: Uuid, archivo: Uuid) -> Result<Vec<u8>, Error> {
        self.propuesta(a, d, id, archivo).await?;
        self.0.leer_foto(d, archivo).await
    }

    /// El destino y el ponente provienen del pedido autorizado y no del cuerpo de aprobación.
    pub async fn aprobar_foto(&self, a: &Actor, d: Destino, id: Uuid, archivo: Uuid) -> Result<Uuid, Error> {
        let (t, m) = self.propuesta(a, d, id, archivo).await?;
        self.0.incorporar_foto(a, &t, m.marca, archivo).await
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::{cell::Cell, future::ready};

    /// La segunda simulación no empieza si el permiso acaba de vencer tras guardar la primera.
    #[tokio::test]
    async fn revocar_antes_de_simular_guardar_o_entregar_interrumpe_el_lote() {
        // Seguridad: tras la revocación no se emite un PNG más ni se entrega un lote parcial.
        for (revocar, creadas, persistidas) in [(0, 0, 0), (1, 1, 0), (2, 1, 1), (3, 2, 1), (4, 2, 2)] {
            let controles = Cell::new(0);
            let imagenes = Cell::new(0);
            let guardadas = Cell::new(0);
            let resultado = preparar(
                2,
                || {
                    let n = controles.get();
                    controles.set(n + 1);
                    ready(if n == revocar {
                        Err(Error::SinPermiso)
                    } else {
                        Ok(())
                    })
                },
                |i| {
                    imagenes.set(imagenes.get() + 1);
                    ready(Ok(vec![i]))
                },
                |_| {
                    guardadas.set(guardadas.get() + 1);
                    ready(Ok(Uuid::now_v7()))
                },
            )
            .await;
            assert!(matches!(resultado, Err(Error::SinPermiso)));
            assert_eq!((imagenes.get(), guardadas.get()), (creadas, persistidas));
        }
    }
}
