//! Almacén en memoria con el mismo contrato que el de PostgreSQL (LSP): slug y RUC únicos, versión que sube y
//! conflicto si la versión no coincide. Solo para pruebas: si el candado se envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used, dead_code)]

use empresas_application::EmpresaVista;
use empresas_application::ports::outbound::{CargarEmpresa, ErrorGuardar, GuardarEmpresa, LeerEmpresas};
use empresas_domain::{CambiosEmpresa, Empresa, EstadoEmpresa, NuevaEmpresa};
use kernel::{Autor, EmpresaId, ErrorAlmacen, Limite, Permiso, ROL_ADMINISTRADOR, Version};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;

/// Los permisos de marcas con los que nace cada rol base, y solo esos: los casos de uso miran `actor.puede`, y el reparto
/// inicial completo ya lo prueba `usuarios`. El Administrador ve y maneja; los otros roles solo ven; un rol que no es base
/// no tiene ninguno.
pub fn permisos_de(rol: &str) -> Vec<Permiso> {
    match rol {
        ROL_ADMINISTRADOR => vec![Permiso::MarcasVer, Permiso::MarcasManejar],
        "Gerencia" | "Marketing" | "Coordinación de marketing" | "Atención al cliente" => {
            vec![Permiso::MarcasVer]
        }
        _ => Vec::new(),
    }
}

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct EnMemoria {
    filas: Arc<Mutex<Vec<Empresa>>>,
    /// Lo que se anotaría en la auditoría: la acción y el autor, solo de los cambios que de verdad se guardan, como hace
    /// el adaptador de PostgreSQL (un conflicto o un cambio que no cambia nada no anotan).
    anotadas: Arc<Mutex<Vec<(&'static str, Autor)>>>,
    pub caido: bool,
}

impl EnMemoria {
    pub fn caido() -> Self {
        Self {
            caido: true,
            ..Self::default()
        }
    }

    /// Lo anotado hasta ahora, en orden.
    pub fn anotadas(&self) -> Vec<(&'static str, Autor)> {
        self.anotadas.lock().unwrap().clone()
    }

    fn anotar(&self, accion: &'static str, autor: &Autor) {
        self.anotadas.lock().unwrap().push((accion, autor.clone()));
    }

    fn reemplazar(filas: &mut [Empresa], nueva: Empresa) -> Empresa {
        if let Some(f) = filas.iter_mut().find(|f| f.id() == nueva.id()) {
            *f = nueva.clone();
        }
        nueva
    }
}

impl GuardarEmpresa for EnMemoria {
    async fn crear(&self, autor: &Autor, n: &NuevaEmpresa) -> Result<Empresa, ErrorGuardar> {
        if self.caido {
            return Err(ErrorAlmacen::NoDisponible.into());
        }
        let mut filas = self.filas.lock().unwrap();
        if filas.iter().any(|f| f.slug() == &n.slug) {
            return Err(ErrorGuardar::SlugRepetido);
        }
        if n.ruc.is_some() && filas.iter().any(|f| f.ruc() == n.ruc.as_ref()) {
            return Err(ErrorGuardar::RucRepetido);
        }
        let id = EmpresaId::desde(uuid::Uuid::from_u128(filas.len() as u128 + 1));
        let e = Empresa::reconstruir(
            id,
            n.nombre.clone(),
            n.slug.clone(),
            n.ruc.clone(),
            n.zona_horaria.clone(),
            EstadoEmpresa::Activa,
            Version(1),
            OffsetDateTime::UNIX_EPOCH,
        );
        filas.push(e.clone());
        self.anotar("crear", autor);
        Ok(e)
    }

    async fn editar(
        &self,
        autor: &Autor,
        id: EmpresaId,
        c: &CambiosEmpresa,
        version: Version,
    ) -> Result<Empresa, ErrorGuardar> {
        let mut filas = self.filas.lock().unwrap();
        let a = filas
            .iter()
            .find(|f| f.id() == id)
            .cloned()
            .ok_or(ErrorGuardar::NoExiste)?;
        if a.version() != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let nueva = Empresa::reconstruir(
            id,
            c.nombre.clone().unwrap_or_else(|| a.nombre().clone()),
            a.slug().clone(),
            c.ruc.clone().unwrap_or_else(|| a.ruc().cloned()),
            c.zona_horaria.clone().unwrap_or_else(|| a.zona_horaria().clone()),
            a.estado(),
            Version(version.0 + 1),
            a.creado_en(),
        );
        // Pedir lo mismo que ya había sube la versión pero no cambia ningún campo: no se anota, como en PostgreSQL.
        if (nueva.nombre(), nueva.ruc(), nueva.zona_horaria()) != (a.nombre(), a.ruc(), a.zona_horaria()) {
            self.anotar("editar", autor);
        }
        Ok(Self::reemplazar(&mut filas, nueva))
    }

    async fn cambiar_estado(
        &self,
        autor: &Autor,
        id: EmpresaId,
        estado: EstadoEmpresa,
    ) -> Result<Empresa, ErrorGuardar> {
        let mut filas = self.filas.lock().unwrap();
        let a = filas
            .iter()
            .find(|f| f.id() == id)
            .cloned()
            .ok_or(ErrorGuardar::NoExiste)?;
        if a.estado() == estado {
            return Ok(a);
        }
        let nueva = Empresa::reconstruir(
            id,
            a.nombre().clone(),
            a.slug().clone(),
            a.ruc().cloned(),
            a.zona_horaria().clone(),
            estado,
            Version(a.version().0 + 1),
            a.creado_en(),
        );
        self.anotar(
            if estado == EstadoEmpresa::Suspendida {
                "suspender"
            } else {
                "activar"
            },
            autor,
        );
        Ok(Self::reemplazar(&mut filas, nueva))
    }
}

impl CargarEmpresa for EnMemoria {
    async fn por_id(&self, id: EmpresaId) -> Result<Option<Empresa>, ErrorAlmacen> {
        Ok(self.filas.lock().unwrap().iter().find(|f| f.id() == id).cloned())
    }
}

impl LeerEmpresas for EnMemoria {
    async fn ver(&self, id: EmpresaId) -> Result<Option<EmpresaVista>, ErrorAlmacen> {
        Ok(self
            .filas
            .lock()
            .unwrap()
            .iter()
            .find(|f| f.id() == id)
            .map(EmpresaVista::from))
    }

    async fn listar(
        &self,
        estado: Option<EstadoEmpresa>,
        despues: Option<EmpresaId>,
        limite: Limite,
    ) -> Result<Vec<EmpresaVista>, ErrorAlmacen> {
        let mut v: Vec<&Empresa> = Vec::new();
        let filas = self.filas.lock().unwrap();
        v.extend(
            filas
                .iter()
                .filter(|f| estado.is_none_or(|e| f.estado() == e))
                .filter(|f| despues.is_none_or(|d| f.id() > d)),
        );
        v.sort_by_key(|e| e.id());
        v.truncate(usize::from(limite.valor()) + 1);
        Ok(v.into_iter().map(EmpresaVista::from).collect())
    }
}
