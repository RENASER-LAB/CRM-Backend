//! Almacén de marcas en memoria con el mismo contrato que el de PostgreSQL (LSP): nombre único por empresa, versión que
//! sube, conflicto si la versión no coincide y cada empresa ve solo sus marcas. Solo para pruebas: si el candado se
//! envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used)]

use empresas_application::MarcaVista;
use empresas_application::ports::outbound::{CargarMarca, ErrorGuardarMarca, GuardarMarca, LeerMarcas};
use empresas_domain::{CambiosMarca, EstadoMarca, Marca, NuevaMarca};
use kernel::{Autor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Version};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct MarcasEnMemoria {
    filas: Arc<Mutex<Vec<Marca>>>,
    pub caido: bool,
}

impl MarcasEnMemoria {
    /// Un almacén que responde «no disponible» a todo, para probar el camino de la base caída.
    pub fn caido() -> Self {
        Self {
            caido: true,
            ..Self::default()
        }
    }

    /// Cuántas marcas hay en total, de todas las empresas: sirve para comprobar que un rechazo no guardó nada.
    pub fn total(&self) -> usize {
        self.filas.lock().unwrap().len()
    }

    fn caida(&self) -> Result<(), ErrorAlmacen> {
        if self.caido {
            Err(ErrorAlmacen::NoDisponible)
        } else {
            Ok(())
        }
    }

    /// Reemplaza la marca por su versión nueva, en su lugar.
    fn reemplazar(filas: &mut [Marca], nueva: Marca) -> Marca {
        if let Some(f) = filas.iter_mut().find(|f| f.id() == nueva.id()) {
            *f = nueva.clone();
        }
        nueva
    }

    /// La marca con ese id en esa empresa, como la deja ver la seguridad por fila.
    fn de(filas: &[Marca], empresa: EmpresaId, id: MarcaId) -> Option<Marca> {
        filas
            .iter()
            .find(|f| f.empresa() == empresa && f.id() == id)
            .cloned()
    }
}

impl GuardarMarca for MarcasEnMemoria {
    async fn crear(&self, _: &Autor, empresa: EmpresaId, n: &NuevaMarca) -> Result<Marca, ErrorGuardarMarca> {
        self.caida()?;
        let mut filas = self.filas.lock().unwrap();
        if filas
            .iter()
            .any(|f| f.empresa() == empresa && f.nombre() == &n.nombre)
        {
            return Err(ErrorGuardarMarca::NombreRepetido);
        }
        let id = MarcaId::desde(uuid::Uuid::from_u128(filas.len() as u128 + 1));
        let m = Marca::reconstruir(
            id,
            empresa,
            n.nombre.clone(),
            n.nombre_corto.clone(),
            n.color.clone(),
            n.hashtag.clone(),
            n.plantilla_render.clone(),
            EstadoMarca::Activa,
            Version(1),
            OffsetDateTime::UNIX_EPOCH,
        );
        filas.push(m.clone());
        Ok(m)
    }

    async fn editar(
        &self,
        _: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        c: &CambiosMarca,
        version: Version,
    ) -> Result<Marca, ErrorGuardarMarca> {
        self.caida()?;
        let mut filas = self.filas.lock().unwrap();
        let a = Self::de(&filas, empresa, id).ok_or(ErrorGuardarMarca::NoExiste)?;
        if a.version() != version {
            return Err(ErrorGuardarMarca::ConflictoVersion);
        }
        let nombre = c.nombre.clone().unwrap_or_else(|| a.nombre().clone());
        if filas
            .iter()
            .any(|f| f.empresa() == empresa && f.id() != id && f.nombre() == &nombre)
        {
            return Err(ErrorGuardarMarca::NombreRepetido);
        }
        let nueva = Marca::reconstruir(
            id,
            empresa,
            nombre,
            c.nombre_corto.clone().unwrap_or_else(|| a.nombre_corto().clone()),
            c.color.clone().unwrap_or_else(|| a.color().clone()),
            c.hashtag.clone().unwrap_or_else(|| a.hashtag().cloned()),
            c.plantilla_render
                .clone()
                .unwrap_or_else(|| a.plantilla_render().cloned()),
            a.estado(),
            Version(version.0 + 1),
            a.creado_en(),
        );
        Ok(Self::reemplazar(&mut filas, nueva))
    }

    async fn cambiar_estado(
        &self,
        _: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        estado: EstadoMarca,
    ) -> Result<Marca, ErrorGuardarMarca> {
        self.caida()?;
        let mut filas = self.filas.lock().unwrap();
        let a = Self::de(&filas, empresa, id).ok_or(ErrorGuardarMarca::NoExiste)?;
        if a.estado() == estado {
            return Ok(a);
        }
        let nueva = Marca::reconstruir(
            id,
            empresa,
            a.nombre().clone(),
            a.nombre_corto().clone(),
            a.color().clone(),
            a.hashtag().cloned(),
            a.plantilla_render().cloned(),
            estado,
            Version(a.version().0 + 1),
            a.creado_en(),
        );
        Ok(Self::reemplazar(&mut filas, nueva))
    }
}

impl CargarMarca for MarcasEnMemoria {
    async fn por_id(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<Marca>, ErrorAlmacen> {
        self.caida()?;
        Ok(Self::de(&self.filas.lock().unwrap(), empresa, id))
    }
}

impl LeerMarcas for MarcasEnMemoria {
    async fn ver(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaVista>, ErrorAlmacen> {
        self.caida()?;
        Ok(Self::de(&self.filas.lock().unwrap(), empresa, id).map(|m| MarcaVista::from(&m)))
    }

    async fn listar(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMarca>,
        despues: Option<MarcaId>,
        limite: Limite,
    ) -> Result<Vec<MarcaVista>, ErrorAlmacen> {
        self.caida()?;
        let filas = self.filas.lock().unwrap();
        let mut v: Vec<&Marca> = filas
            .iter()
            .filter(|f| f.empresa() == empresa)
            .filter(|f| estado.is_none_or(|e| f.estado() == e))
            .filter(|f| despues.is_none_or(|d| f.id() > d))
            .collect();
        v.sort_by_key(|m| m.id());
        v.truncate(usize::from(limite.valor()) + 1);
        Ok(v.into_iter().map(MarcaVista::from).collect())
    }
}
