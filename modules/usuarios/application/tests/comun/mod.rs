//! Dobles en memoria con el mismo contrato que PostgreSQL (LSP): roles base sin repetir, correo único por persona,
//! una membresía por empresa, versión que sube y cada empresa ve solo lo suyo. Solo para pruebas: si el candado se
//! envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used)]

use kernel::{Autor, EmpresaId, ErrorAlmacen, Limite, Membresia, RolId, UsuarioId, Version};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarMiembro, GuardarRolesBase, LeerMiembros, LeerRoles,
    PersonasGlobales,
};
use usuarios_application::{MiembroVista, RolVista};
use usuarios_domain::{
    Correo, EstadoMembresia, Miembro, NombrePersona, NuevoMiembro, Rol, roles_base_que_faltan,
};
use uuid::Uuid;

/// Una anotación de auditoría: la acción, la persona sobre la que fue y el autor.
pub type Anotada = (&'static str, UsuarioId, Autor);

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct Almacen {
    roles: Arc<Mutex<Vec<(EmpresaId, Rol)>>>,
    personas: Arc<Mutex<HashMap<String, (UsuarioId, NombrePersona)>>>,
    miembros: Arc<Mutex<Vec<(EmpresaId, Miembro)>>>,
    contador: Arc<Mutex<u128>>,
    /// Lo que se anotaría en la auditoría: la acción, la persona sobre la que fue y el autor, solo de los cambios que de
    /// verdad se guardan, como hace el adaptador de PostgreSQL (un conflicto o un cambio que no cambia nada no anotan).
    anotadas: Arc<Mutex<Vec<Anotada>>>,
}

impl Almacen {
    /// Lo anotado hasta ahora, en orden.
    pub fn anotadas(&self) -> Vec<Anotada> {
        self.anotadas.lock().unwrap().clone()
    }

    fn anotar(&self, accion: &'static str, usuario: UsuarioId, autor: &Autor) {
        self.anotadas
            .lock()
            .unwrap()
            .push((accion, usuario, autor.clone()));
    }

    fn nuevo_id(&self) -> Uuid {
        let mut c = self.contador.lock().unwrap();
        *c += 1;
        Uuid::from_u128(*c)
    }

    /// La entidad de la membresía, para los comandos que cambian algo sobre ella.
    fn buscar(&self, empresa: EmpresaId, usuario: UsuarioId) -> Option<Miembro> {
        let v = self.miembros.lock().unwrap();
        v.iter()
            .find(|(e, m)| *e == empresa && m.usuario_id == usuario)
            .map(|(_, m)| m.clone())
    }

    fn reemplazar(&self, empresa: EmpresaId, m: Miembro) -> Miembro {
        let mut v = self.miembros.lock().unwrap();
        if let Some(x) = v
            .iter_mut()
            .find(|(e, x)| *e == empresa && x.usuario_id == m.usuario_id)
        {
            x.1 = m.clone();
        }
        m
    }
}

impl LeerRoles for Almacen {
    /// Solo lee, como PostgreSQL: los roles que la empresa tenga, por nombre; sin crear ninguno.
    async fn roles_de(&self, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorAlmacen> {
        let mut de_la_empresa: Vec<RolVista> = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, r)| RolVista {
                id: r.id,
                nombre: r.nombre.clone(),
                es_sistema: r.es_sistema,
            })
            .collect();
        de_la_empresa.sort_by(|a, b| a.nombre.cmp(&b.nombre));
        Ok(de_la_empresa)
    }
}

impl GuardarRolesBase for Almacen {
    /// Crea solo los roles base que faltan, como `ON CONFLICT DO NOTHING`: repetirlo no duplica ni cambia los ids.
    async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
        let mut roles = self.roles.lock().unwrap();
        let faltan = roles_base_que_faltan(
            roles
                .iter()
                .filter(|(e, _)| *e == empresa)
                .map(|(_, r)| r.nombre.as_str()),
        );
        for nombre in faltan {
            let rol = Rol {
                id: RolId::desde(self.nuevo_id()),
                nombre: nombre.into(),
                es_sistema: true,
            };
            roles.push((empresa, rol));
        }
        Ok(())
    }
}

impl GuardarMiembro for Almacen {
    async fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoMiembro,
        rol: RolId,
    ) -> Result<Miembro, ErrorGuardar> {
        let rol = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == rol)
            .map(|(_, r)| r.clone())
            .ok_or(ErrorGuardar::RolNoExiste)?;
        let nuevo_id = UsuarioId::desde(self.nuevo_id());
        let (id, _nombre_de_registro) = self
            .personas
            .lock()
            .unwrap()
            .entry(n.correo.como_texto().into())
            .or_insert((nuevo_id, n.nombre.clone()))
            .clone();
        let mut v = self.miembros.lock().unwrap();
        if v.iter().any(|(e, m)| *e == empresa && m.usuario_id == id) {
            return Err(ErrorGuardar::YaEsMiembro);
        }
        let m = Miembro {
            usuario_id: id,
            correo: Correo::nuevo(n.correo.como_texto()).unwrap(),
            nombre: n.nombre.clone(),
            rol,
            estado: EstadoMembresia::Activa,
            version: Version(1),
            creado_en: OffsetDateTime::UNIX_EPOCH,
        };
        v.push((empresa, m.clone()));
        self.anotar("agregar", id, autor);
        Ok(m)
    }

    async fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut m = self.buscar(empresa, usuario).ok_or(ErrorGuardar::NoExiste)?;
        if m.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let rol_antes = m.rol.id;
        m.rol = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == rol)
            .map(|(_, r)| r.clone())
            .ok_or(ErrorGuardar::RolNoExiste)?;
        m.version = Version(version.0 + 1);
        // Pedir el mismo rol sube la versión pero no cambia nada: no se anota, como en PostgreSQL.
        if m.rol.id != rol_antes {
            self.anotar("cambiar_rol", usuario, autor);
        }
        Ok(self.reemplazar(empresa, m))
    }

    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut m = self.buscar(empresa, usuario).ok_or(ErrorGuardar::NoExiste)?;
        if m.estado == estado {
            return Ok(m);
        }
        m.estado = estado;
        m.version = Version(m.version.0 + 1);
        let accion = if estado == EstadoMembresia::Suspendida {
            "suspender"
        } else {
            "activar"
        };
        self.anotar(accion, usuario, autor);
        Ok(self.reemplazar(empresa, m))
    }
}

impl LeerMiembros for Almacen {
    async fn miembro(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<MiembroVista>, ErrorAlmacen> {
        Ok(self.buscar(empresa, usuario).as_ref().map(MiembroVista::from))
    }

    async fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> Result<Vec<MiembroVista>, ErrorAlmacen> {
        let mut v: Vec<Miembro> = self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, m)| {
                *e == empresa
                    && estado.is_none_or(|x| m.estado == x)
                    && rol.is_none_or(|r| m.rol.id == r)
                    && despues.is_none_or(|d| m.usuario_id > d)
            })
            .map(|(_, m)| m.clone())
            .collect();
        v.sort_by_key(|m| m.usuario_id);
        v.truncate(usize::from(limite.valor()) + 1);
        Ok(v.iter().map(MiembroVista::from).collect())
    }
}

impl PersonasGlobales for Almacen {
    async fn persona_por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        Ok(self.personas.lock().unwrap().get(correo).map(|(id, _)| *id))
    }

    async fn membresias_de(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        let v = self.miembros.lock().unwrap();
        Ok(v.iter()
            .filter(|(_, m)| m.usuario_id == usuario)
            .map(|(e, m)| Membresia {
                empresa: *e,
                rol: m.rol.nombre.clone(),
                permisos: vec![],
                activa: m.estado == EstadoMembresia::Activa,
            })
            .collect())
    }
}

/// Empresas que existen, con su estado.
#[derive(Default, Clone)]
pub struct Empresas(pub Arc<Mutex<HashMap<EmpresaId, EstadoEmpresa>>>);

impl Empresas {
    pub fn con(pares: &[(EmpresaId, EstadoEmpresa)]) -> Self {
        Self(Arc::new(Mutex::new(pares.iter().copied().collect())))
    }
}

impl ConsultaEmpresa for Empresas {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().get(&empresa).copied())
    }
}
