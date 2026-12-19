//! La autorización sobre el ponente es independiente de la aprobación humana del archivo.
use super::{Actor, Destino, Error, Material, Puertos, Servicio, Trabajo, Uuid};

impl<P: Puertos> Servicio<P> {
    /// Antes de cada imagen y al terminar vuelve a comprobar la sesión y el permiso del ponente.
    pub(super) async fn generar_fotos(&self, t: &mut Trabajo, m: Material, n: u8) -> Result<(), Error> {
        let mut archivos = Vec::new();
        for i in 0..n {
            self.avanzar(t, "medios").await?;
            let archivo = self.0.simular_foto(t, i).await?;
            let actor = self.0.actor(t.usuario).await?;
            let vigente = self
                .0
                .material(&actor, t.destino, Some(&t.seleccion), true)
                .await?;
            if vigente.marca != m.marca
                || vigente.version != m.version
                || vigente.contexto != m.contexto
                || archivos.contains(&archivo)
            {
                return Err(Error::Conflicto);
            }
            archivos.push(archivo);
        }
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
