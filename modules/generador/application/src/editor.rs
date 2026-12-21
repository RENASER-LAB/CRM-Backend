//! Ajustes del equipo. Solo la entrega de una página sustituye el archivo en edición.
use super::{Actor, Ajustes, Destino, Error, Puertos, Servicio};

impl<P: Puertos> Servicio<P> {
    /// La misma vista autorizada del generador expone la versión y el documento del editor.
    pub async fn ajustes(&self, actor: &Actor, d: Destino) -> Result<(i32, Ajustes), Error> {
        let mut m = self.0.material(actor, d, None, false).await?;
        let ajustes = serde_json::from_value::<Option<Ajustes>>(m.contexto["ajustes"].take())
            .map_err(|_| Error::Dato("ajustes", "Los ajustes guardados no se pueden leer."))?
            .unwrap_or_default();
        ajustes.validar()?;
        Ok((m.version, ajustes))
    }

    /// La validación cubre cada propiedad antes de delegar el control de versión.
    pub async fn editar_ajustes(
        &self,
        actor: &Actor,
        d: Destino,
        version: i32,
        ajustes: &Ajustes,
    ) -> Result<(), Error> {
        ajustes.validar()?;
        self.0.guardar_ajustes(actor, d, version, ajustes).await
    }
}
