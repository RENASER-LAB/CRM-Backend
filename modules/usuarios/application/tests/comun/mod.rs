//! Dobles en memoria con el mismo contrato que PostgreSQL (LSP): roles base sin repetir, correo único por persona,
//! una membresía por empresa, versión que sube y cada empresa ve solo lo suyo. Solo para pruebas: si el candado se
//! envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used)]
// Cada archivo de pruebas usa solo una parte de los dobles.
#![allow(dead_code)]

use kernel::{
    Autor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso, RolId, UsuarioId, Version,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    ConsultaEmpresa, ConsultaMarcasDeEmpresa, ErrorGuardar, EstadoEmpresa, GuardarMarcasDePersona,
    GuardarMiembro, GuardarPermisosRol, GuardarRolesBase, LeerMarcasDePersona, LeerMiembros, LeerPermisosRol,
    LeerRoles, PersonaConMarcas, PersonasGlobales,
};
use usuarios_application::{MiembroVista, PermisosRolVista, RolVista};
use usuarios_domain::{
    Correo, EstadoMembresia, Facultad, Miembro, NombrePersona, NuevoMiembro, Rol, RolConPermisos,
    es_rol_administrador, permisos_iniciales, roles_base_que_faltan,
};
use uuid::Uuid;

/// Una anotación de auditoría: la acción, el id del registro sobre el que fue (la persona o el rol) y el autor.
pub type Anotada = (&'static str, Uuid, Autor);

/// Versión y permisos de cada rol de cada empresa.
type PermisosPorRol = HashMap<(EmpresaId, RolId), (Version, Vec<Permiso>)>;

/// Las marcas asignadas a cada persona de cada empresa.
type MarcasPorPersona = HashMap<(EmpresaId, UsuarioId), Vec<MarcaId>>;

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct Almacen {
    roles: Arc<Mutex<Vec<(EmpresaId, Rol)>>>,
    /// Los permisos y la versión de cada rol, como `rol_permisos` y `roles.version` en PostgreSQL.
    permisos: Arc<Mutex<PermisosPorRol>>,
    personas: Arc<Mutex<HashMap<String, (UsuarioId, NombrePersona)>>>,
    miembros: Arc<Mutex<Vec<(EmpresaId, Miembro)>>>,
    contador: Arc<Mutex<u128>>,
    /// Las marcas asignadas a cada persona de cada empresa, como `membresia_marcas` en PostgreSQL.
    marcas: Arc<Mutex<MarcasPorPersona>>,
    /// Lo que se anotaría en la auditoría: la acción, el registro sobre el que fue (persona o rol) y el autor, solo de los
    /// cambios que de verdad se guardan, como hace el adaptador de PostgreSQL (un conflicto o un cambio que no cambia
    /// nada no anotan).
    anotadas: Arc<Mutex<Vec<Anotada>>>,
    /// Cuántas veces se leyeron marcas con `marcas_de_varias` (cada una es un viaje a la base).
    lecturas_de_marcas: Arc<AtomicUsize>,
}

impl Almacen {
    /// Lo anotado hasta ahora, en orden.
    pub fn anotadas(&self) -> Vec<Anotada> {
        self.anotadas.lock().unwrap().clone()
    }

    fn anotar(&self, accion: &'static str, entidad: Uuid, autor: &Autor) {
        self.anotadas
            .lock()
            .unwrap()
            .push((accion, entidad, autor.clone()));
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

    /// ¿Queda algún Administrador ACTIVO en la empresa si `usuario` deja de serlo? Como el conteo de PostgreSQL tras el `UPDATE`.
    fn queda_otro_administrador(&self, empresa: EmpresaId, usuario: UsuarioId) -> bool {
        self.miembros.lock().unwrap().iter().any(|(e, m)| {
            *e == empresa
                && m.usuario_id != usuario
                && m.estado == EstadoMembresia::Activa
                && es_rol_administrador(&m.rol.nombre, m.rol.es_sistema)
        })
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
            // Como el adaptador de PostgreSQL: los permisos iniciales solo se dan a los roles recién creados.
            self.permisos
                .lock()
                .unwrap()
                .insert((empresa, rol.id), (Version(1), permisos_iniciales(nombre)));
            roles.push((empresa, rol));
        }
        Ok(())
    }
}

impl GuardarPermisosRol for Almacen {
    /// Mismo contrato que PostgreSQL: el rol tiene que ser de la empresa, no puede ser el protegido y la versión tiene
    /// que coincidir; al guardar, la versión sube y los permisos quedan exactamente los pedidos.
    async fn reemplazar_permisos(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        rol: RolId,
        permisos: &[Permiso],
        version: Version,
    ) -> Result<RolConPermisos, ErrorGuardar> {
        let r = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == rol)
            .map(|(_, r)| r.clone())
            .ok_or(ErrorGuardar::RolNoEncontrado)?;
        if es_rol_administrador(&r.nombre, r.es_sistema) {
            return Err(ErrorGuardar::RolProtegido);
        }
        let mut todos = self.permisos.lock().unwrap();
        let actual = todos
            .get_mut(&(empresa, rol))
            .ok_or(ErrorGuardar::RolNoEncontrado)?;
        if actual.0 != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        // Pedir los mismos permisos que ya tenía sube la versión pero no cambia nada: no se anota, como en PostgreSQL.
        let cambio = actual.1.len() != permisos.len() || actual.1.iter().any(|p| !permisos.contains(p));
        *actual = (Version(version.0 + 1), permisos.to_vec());
        if cambio {
            self.anotar("cambiar_permisos", rol.valor(), autor);
        }
        Ok(RolConPermisos {
            rol: r,
            version: actual.0,
            permisos: permisos.to_vec(),
        })
    }
}

impl LeerPermisosRol for Almacen {
    /// El rol con sus permisos en el orden del catálogo, o `None` si no es de la empresa.
    async fn permisos_de_rol(
        &self,
        empresa: EmpresaId,
        rol: RolId,
    ) -> Result<Option<PermisosRolVista>, ErrorAlmacen> {
        let roles = self.roles.lock().unwrap();
        let Some((_, r)) = roles.iter().find(|(e, r)| *e == empresa && r.id == rol) else {
            return Ok(None);
        };
        let todos = self.permisos.lock().unwrap();
        let (version, permisos) = todos
            .get(&(empresa, rol))
            .cloned()
            .unwrap_or((Version(1), vec![]));
        Ok(Some(PermisosRolVista::nueva(
            RolVista {
                id: r.id,
                nombre: r.nombre.clone(),
                es_sistema: r.es_sistema,
            },
            version,
            permisos,
        )))
    }
}

impl GuardarMiembro for Almacen {
    async fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoMiembro,
        rol: RolId,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let rol = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == rol)
            .map(|(_, r)| r.clone())
            .ok_or(ErrorGuardar::RolNoExiste)?;
        // La misma regla que aplica PostgreSQL dentro de su transacción (LSP).
        if !facultad.puede_cambiar_rol(None, es_rol_administrador(&rol.nombre, rol.es_sistema)) {
            return Err(ErrorGuardar::SoloAdministrador);
        }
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
        self.anotar("agregar", id.valor(), autor);
        Ok(m)
    }

    async fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut m = self.buscar(empresa, usuario).ok_or(ErrorGuardar::NoExiste)?;
        if m.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let rol_antes = m.rol.id;
        let era_administrador = es_rol_administrador(&m.rol.nombre, m.rol.es_sistema);
        m.rol = self
            .roles
            .lock()
            .unwrap()
            .iter()
            .find(|(e, r)| *e == empresa && r.id == rol)
            .map(|(_, r)| r.clone())
            .ok_or(ErrorGuardar::RolNoExiste)?;
        // La misma regla que aplica PostgreSQL dentro de su transacción (LSP): se niega sin guardar nada.
        let sera = es_rol_administrador(&m.rol.nombre, m.rol.es_sistema);
        if !facultad.puede_cambiar_rol(Some(era_administrador), sera) {
            return Err(ErrorGuardar::SoloAdministrador);
        }
        // Como PostgreSQL: un Administrador activo que deja de serlo exige que quede otro.
        if era_administrador
            && !sera
            && m.estado == EstadoMembresia::Activa
            && !self.queda_otro_administrador(empresa, usuario)
        {
            return Err(ErrorGuardar::UltimoAdministrador);
        }
        m.version = Version(version.0 + 1);
        // Pedir el mismo rol sube la versión pero no cambia nada: no se anota, como en PostgreSQL.
        if m.rol.id != rol_antes {
            self.anotar("cambiar_rol", usuario.valor(), autor);
        }
        Ok(self.reemplazar(empresa, m))
    }

    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut m = self.buscar(empresa, usuario).ok_or(ErrorGuardar::NoExiste)?;
        // La misma regla que aplica PostgreSQL con el rol vigente de la fila (LSP), aunque el estado ya sea ese.
        let es_administrador = es_rol_administrador(&m.rol.nombre, m.rol.es_sistema);
        if !facultad.puede_cambiar_rol(Some(es_administrador), es_administrador) {
            return Err(ErrorGuardar::SoloAdministrador);
        }
        // Como PostgreSQL: suspender a un Administrador activo exige que quede otro.
        if es_administrador
            && estado == EstadoMembresia::Suspendida
            && m.estado == EstadoMembresia::Activa
            && !self.queda_otro_administrador(empresa, usuario)
        {
            return Err(ErrorGuardar::UltimoAdministrador);
        }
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
        self.anotar(accion, usuario.valor(), autor);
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

impl GuardarMarcasDePersona for Almacen {
    /// Mismo contrato que PostgreSQL: la persona tiene que ser de la empresa; deja exactamente las marcas pedidas, y solo
    /// anota `asignar_marcas` si el conjunto cambió. Las marcas ya llegan validadas (el doble no sabe de otras empresas).
    async fn reemplazar_marcas(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        marcas: &[MarcaId],
    ) -> Result<Vec<MarcaId>, ErrorGuardar> {
        self.buscar(empresa, usuario).ok_or(ErrorGuardar::NoExiste)?;
        let mut nuevas = marcas.to_vec();
        nuevas.sort();
        nuevas.dedup();
        let antes = self
            .marcas
            .lock()
            .unwrap()
            .insert((empresa, usuario), nuevas.clone())
            .unwrap_or_default();
        if antes != nuevas {
            self.anotar("asignar_marcas", usuario.valor(), autor);
        }
        Ok(nuevas)
    }
}

impl Almacen {
    /// Cuántas lecturas de marcas de varias personas se hicieron hasta ahora.
    pub fn lecturas_de_marcas(&self) -> usize {
        self.lecturas_de_marcas.load(Ordering::SeqCst)
    }
}

impl LeerMarcasDePersona for Almacen {
    /// Una lectura (se cuenta) con el rol y las marcas de cada una que es de la empresa; las demás no salen.
    async fn marcas_de_varias(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> Result<Vec<(UsuarioId, PersonaConMarcas)>, ErrorAlmacen> {
        self.lecturas_de_marcas.fetch_add(1, Ordering::SeqCst);
        let mut leidas = Vec::new();
        for usuario in usuarios {
            if let Some(p) = self.marcas_de(empresa, *usuario).await? {
                leidas.push((*usuario, p));
            }
        }
        Ok(leidas)
    }

    /// Su rol y sus marcas, o `None` si no es de la empresa.
    async fn marcas_de(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<PersonaConMarcas>, ErrorAlmacen> {
        Ok(self.buscar(empresa, usuario).map(|m| PersonaConMarcas {
            rol: m.rol.nombre,
            marcas: self
                .marcas
                .lock()
                .unwrap()
                .get(&(empresa, usuario))
                .cloned()
                .unwrap_or_default(),
        }))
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
                permisos: self
                    .permisos
                    .lock()
                    .unwrap()
                    .get(&(*e, m.rol.id))
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default(),
                marcas: None,
                activa: m.estado == EstadoMembresia::Activa,
            })
            .collect())
    }

    async fn personas_con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> Result<Vec<usuarios_api::PersonaConPermiso>, ErrorAlmacen> {
        let v = self.miembros.lock().unwrap();
        let permisos = self.permisos.lock().unwrap();
        let mut personas: Vec<_> = v
            .iter()
            .filter(|(e, m)| {
                *e == empresa
                    && m.estado == EstadoMembresia::Activa
                    && permisos
                        .get(&(*e, m.rol.id))
                        .is_some_and(|(_, p)| p.contains(&permiso))
            })
            .map(|(_, m)| usuarios_api::PersonaConPermiso {
                id: m.usuario_id,
                nombre: m.nombre.como_texto().to_owned(),
            })
            .collect();
        personas.sort_by(|a, b| a.nombre.cmp(&b.nombre));
        Ok(personas)
    }

    /// Las personas activas de la empresa con ese rol, como la consulta de PostgreSQL (en el doble no hay cuentas
    /// bloqueadas).
    async fn activos_con_rol(
        &self,
        empresa: EmpresaId,
        rol: &str,
    ) -> Result<Vec<usuarios_api::Destinatario>, ErrorAlmacen> {
        let mut v: Vec<usuarios_api::Destinatario> = self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, m)| *e == empresa && m.rol.nombre == rol && m.estado == EstadoMembresia::Activa)
            .map(|(_, m)| usuarios_api::Destinatario {
                usuario: m.usuario_id,
                correo: m.correo.como_texto().to_owned(),
                nombre: m.nombre.como_texto().to_owned(),
            })
            .collect();
        v.sort_by_key(|d| d.usuario);
        Ok(v)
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

/// Las marcas activas de cada empresa, como las diría el módulo de empresas.
#[derive(Default, Clone)]
pub struct Marcas(
    pub Arc<Mutex<HashMap<EmpresaId, Vec<MarcaId>>>>,
    pub Arc<AtomicUsize>,
);

impl Marcas {
    /// Cuántas veces se pidieron las marcas activas (cada una es una llamada a `empresas`, otra transacción).
    pub fn consultas(&self) -> usize {
        self.1.load(Ordering::SeqCst)
    }

    pub fn con(pares: &[(EmpresaId, &[MarcaId])]) -> Self {
        Self(
            Arc::new(Mutex::new(pares.iter().map(|(e, m)| (*e, m.to_vec())).collect())),
            Arc::default(),
        )
    }
}

impl ConsultaMarcasDeEmpresa for Marcas {
    async fn activas(&self, empresa: EmpresaId) -> Result<Vec<MarcaId>, ErrorAlmacen> {
        self.1.fetch_add(1, Ordering::SeqCst);
        Ok(self.0.lock().unwrap().get(&empresa).cloned().unwrap_or_default())
    }
}
