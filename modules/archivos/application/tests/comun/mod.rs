//! Dobles en memoria con el mismo contrato que PostgreSQL y el disco (LSP): huella igual para el mismo contenido, registro
//! único por `(empresa, huella)`, bytes guardados una vez por `(empresa, huella)` y archivos visibles solo en su empresa.
//! Solo para pruebas: si el candado se envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used, dead_code)]

use archivos_api::ArchivoId;
use archivos_application::ArchivoVista;
use archivos_application::ports::outbound::{
    CalcularHuella, ErrorGuardar, GuardarBytes, GuardarRegistro, LeerBytes, LeerRegistro, Registrado,
};
use archivos_domain::{Archivo, DatosArchivo, Huella, NuevoArchivo};
use kernel::{EmpresaId, ErrorAlmacen};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Una huella de mentira (no es SHA-256) con la propiedad que importa: el mismo contenido da la misma huella.
#[derive(Clone, Default)]
pub struct HuellaDeMentira {
    cae: Arc<Mutex<bool>>,
}

impl HuellaDeMentira {
    /// Hace que el cálculo falle, como si la base no respondiera.
    pub fn caer(&self) {
        *self.cae.lock().unwrap() = true;
    }
}

impl CalcularHuella for HuellaDeMentira {
    async fn huella_de(&self, bytes: &[u8]) -> Result<Huella, ErrorAlmacen> {
        if *self.cae.lock().unwrap() {
            return Err(ErrorAlmacen::NoDisponible);
        }
        let mut h = DefaultHasher::new();
        bytes.hash(&mut h);
        Ok(Huella::desde_texto(&format!("{:064x}", h.finish())).unwrap())
    }
}

#[derive(Default)]
struct EstadoRegistro {
    empresas: HashSet<EmpresaId>,
    archivos: Vec<Archivo>,
    /// Si es `Some`, solo estas personas existen; con `None`, cualquiera.
    personas: Option<HashSet<Uuid>>,
    cae: bool,
}

/// La tabla `archivos.archivos` en memoria. Se clona para que la prueba mire lo mismo que usa el servicio.
#[derive(Clone, Default)]
pub struct RegistroEnMemoria(Arc<Mutex<EstadoRegistro>>);

impl RegistroEnMemoria {
    /// Un registro donde existen estas empresas (las demás darían «la empresa no existe»).
    pub fn con_empresas(empresas: &[EmpresaId]) -> Self {
        let r = Self::default();
        r.0.lock().unwrap().empresas = empresas.iter().copied().collect();
        r
    }

    /// Un registro donde solo existen estas personas (las demás darían «la persona no existe»).
    pub fn con_personas(self, personas: &[Uuid]) -> Self {
        self.0.lock().unwrap().personas = Some(personas.iter().copied().collect());
        self
    }

    /// Hace que el registro falle, como si la base no respondiera.
    pub fn caer(&self) {
        self.0.lock().unwrap().cae = true;
    }

    /// Vuelve a responder.
    pub fn levantar(&self) {
        self.0.lock().unwrap().cae = false;
    }

    /// Los archivos registrados.
    pub fn archivos(&self) -> Vec<Archivo> {
        self.0.lock().unwrap().archivos.clone()
    }
}

impl GuardarRegistro for RegistroEnMemoria {
    async fn registrar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoArchivo,
        huella: &Huella,
        ruta: &str,
    ) -> Result<Registrado, ErrorGuardar> {
        let mut e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorGuardar::Almacen(ErrorAlmacen::NoDisponible));
        }
        if !e.empresas.contains(&empresa) {
            return Err(ErrorGuardar::EmpresaNoExiste);
        }
        if let Some(a) = e
            .archivos
            .iter()
            .find(|a| a.empresa() == empresa && a.huella() == huella)
        {
            return Ok(Registrado {
                archivo: a.clone(),
                nuevo: false,
            });
        }
        // Como la base: con la huella ya registrada no se inserta nada y la clave de la persona no se comprueba.
        if let (Some(personas), Some(quien)) = (&e.personas, nuevo.subido_por())
            && !personas.contains(&quien)
        {
            return Err(ErrorGuardar::PersonaNoExiste);
        }
        let id = ArchivoId::desde(Uuid::from_u128(1000 + e.archivos.len() as u128));
        let archivo = Archivo::cargar(
            archivos_domain::ArchivoId::desde(id.valor()),
            empresa,
            &DatosArchivo {
                ruta,
                tipo_mime: nuevo.tipo().como_texto(),
                bytes: i64::try_from(nuevo.bytes()).unwrap(),
                huella: huella.como_texto(),
                subido_por: nuevo.subido_por(),
            },
        )
        .unwrap();
        e.archivos.push(archivo.clone());
        Ok(Registrado { archivo, nuevo: true })
    }

    /// ¿Algún archivo registrado de la empresa tiene esa huella?
    async fn hay_registro(&self, empresa: EmpresaId, huella: &Huella) -> Result<bool, ErrorAlmacen> {
        let e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::NoDisponible);
        }
        Ok(e.archivos
            .iter()
            .any(|a| a.empresa() == empresa && a.huella() == huella))
    }
}

impl LeerRegistro for RegistroEnMemoria {
    async fn por_id(&self, empresa: EmpresaId, id: ArchivoId) -> Result<Option<ArchivoVista>, ErrorAlmacen> {
        let e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::NoDisponible);
        }
        Ok(e.archivos
            .iter()
            .find(|a| a.empresa() == empresa && a.id().valor() == id.valor())
            .map(|a| ArchivoVista {
                id,
                tipo: a.tipo(),
                huella: a.huella().clone(),
                bytes: a.bytes(),
            }))
    }
}

#[derive(Default)]
struct EstadoAlmacen {
    bytes: HashMap<(EmpresaId, String), Vec<u8>>,
    escrituras: usize,
    cae: bool,
}

/// El almacén de bytes en memoria, con la misma clave que el disco: empresa y huella.
#[derive(Clone, Default)]
pub struct AlmacenEnMemoria(Arc<Mutex<EstadoAlmacen>>);

impl AlmacenEnMemoria {
    /// Hace que el almacén falle, como un disco lleno.
    pub fn caer(&self) {
        self.0.lock().unwrap().cae = true;
    }

    /// Cuántos contenidos distintos hay guardados.
    pub fn cuantos(&self) -> usize {
        self.0.lock().unwrap().bytes.len()
    }

    /// Cuántas veces se pidió escribir (aunque ya estuviera).
    pub fn escrituras(&self) -> usize {
        self.0.lock().unwrap().escrituras
    }

    /// Borra todos los bytes: simula un registro que perdió su contenido.
    pub fn vaciar(&self) {
        self.0.lock().unwrap().bytes.clear();
    }
}

impl GuardarBytes for AlmacenEnMemoria {
    async fn guardar(
        &self,
        empresa: EmpresaId,
        huella: &Huella,
        bytes: &[u8],
    ) -> Result<String, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::Interno("disco lleno".into()));
        }
        e.escrituras += 1;
        e.bytes
            .insert((empresa, huella.como_texto().to_owned()), bytes.to_vec());
        Ok(format!("{empresa}/{}", huella.como_texto()))
    }

    /// Quita los bytes de esa empresa y huella.
    async fn quitar(&self, empresa: EmpresaId, huella: &Huella) -> Result<(), ErrorAlmacen> {
        self.0
            .lock()
            .unwrap()
            .bytes
            .remove(&(empresa, huella.como_texto().to_owned()));
        Ok(())
    }
}

impl LeerBytes for AlmacenEnMemoria {
    async fn leer(&self, empresa: EmpresaId, huella: &Huella) -> Result<Option<Vec<u8>>, ErrorAlmacen> {
        let e = self.0.lock().unwrap();
        Ok(e.bytes.get(&(empresa, huella.como_texto().to_owned())).cloned())
    }
}
