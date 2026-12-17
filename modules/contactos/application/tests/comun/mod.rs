//! Dobles en memoria con el mismo contrato que PostgreSQL (LSP): cada empresa ve solo lo suyo, un teléfono, correo o id de
//! WhatsApp es único por empresa, la versión sube, el consentimiento es un historial y el vigente es el último. Solo para
//! pruebas: si el candado se envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used)]

use contactos_api::ContactoResumen;
use contactos_application::busqueda::plegar;
use contactos_application::ports::outbound::{
    ConsultaEmpresa, ErrorAceptar, ErrorGuardar, EstadoEmpresa, GuardarAceptacionDeLanding,
    GuardarConsentimiento, GuardarContacto, GuardarIdentidad, LeerContactos, LeerResumenContacto,
};
use contactos_application::{BusquedaContactos, BusquedaPorPersona};
use contactos_application::{ConsentimientoVista, ContactoItem, ContactoVista, IdentidadVista, resumen_de};
use contactos_domain::{
    AceptacionValida, CambiosContacto, Consentimiento, Contacto, Identidad, IdentidadId, NuevaIdentidad,
    NuevoConsentimiento, NuevoContacto, Telefono, TipoIdentidad,
};
use kernel::{ActorTipo, Autor, ContactoId, EmpresaId, ErrorAlmacen, Limite, UsuarioId, Version};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Lo que dejó anotado cada cambio: la acción, quién la originó y en nombre de quién (lo que iría a la auditoría).
pub type Anotacion = (&'static str, ActorTipo, Option<UsuarioId>);

#[derive(Default)]
struct Estado {
    contactos: Vec<(EmpresaId, Contacto)>,
    historial: Vec<(EmpresaId, ContactoId, Consentimiento)>,
    anotaciones: Vec<Anotacion>,
    contador: u128,
}

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct Almacen {
    estado: Arc<Mutex<Estado>>,
}

impl Almacen {
    /// Lo anotado en la «auditoría» hasta ahora, en orden.
    pub fn anotaciones(&self) -> Vec<Anotacion> {
        self.estado.lock().unwrap().anotaciones.clone()
    }

    /// Cuántas filas hay en el historial de consentimientos de la empresa (todas, no solo las vigentes).
    pub fn filas_de_historial(&self, empresa: EmpresaId) -> usize {
        let e = self.estado.lock().unwrap();
        e.historial.iter().filter(|(x, _, _)| *x == empresa).count()
    }

    /// Cuántos contactos tiene la empresa.
    pub fn contactos_de(&self, empresa: EmpresaId) -> usize {
        let e = self.estado.lock().unwrap();
        e.contactos.iter().filter(|(x, _)| *x == empresa).count()
    }
}

impl Estado {
    fn siguiente(&mut self) -> u128 {
        self.contador += 1;
        self.contador
    }

    fn nuevo_id_de_identidad(&mut self) -> IdentidadId {
        IdentidadId::desde(Uuid::from_u128(self.siguiente()))
    }

    fn ahora(&mut self) -> OffsetDateTime {
        let n = self.siguiente();
        OffsetDateTime::UNIX_EPOCH + Duration::seconds(i64::try_from(n).unwrap())
    }

    /// ¿Alguna identidad de la lista ya existe en la empresa (mismo tipo y valor)?
    fn identidad_repetida(&self, empresa: EmpresaId, nuevas: &[(TipoIdentidad, &str)]) -> bool {
        self.contactos
            .iter()
            .filter(|(e, _)| *e == empresa)
            .flat_map(|(_, c)| &c.identidades)
            .any(|i| nuevas.iter().any(|(t, v)| i.tipo == *t && i.valor == *v))
    }

    /// El consentimiento vigente de cada par (finalidad, canal): el último del historial.
    fn vigentes(&self, empresa: EmpresaId, contacto: ContactoId) -> Vec<Consentimiento> {
        let mut por_par: HashMap<_, Consentimiento> = HashMap::new();
        for (e, c, k) in &self.historial {
            if *e == empresa && *c == contacto {
                por_par.insert((k.finalidad, k.canal), k.clone());
            }
        }
        let mut v: Vec<Consentimiento> = por_par.into_values().collect();
        v.sort_by_key(|k| (k.finalidad, k.canal));
        v
    }

    /// El contacto como queda hoy, con su consentimiento vigente.
    fn completo(&self, empresa: EmpresaId, contacto: ContactoId) -> Option<Contacto> {
        let mut c = self
            .contactos
            .iter()
            .find(|(e, c)| *e == empresa && c.id == contacto)
            .map(|(_, c)| c.clone())?;
        c.consentimientos = self.vigentes(empresa, contacto);
        Some(c)
    }

    fn anotar(&mut self, accion: &'static str, autor: &Autor) {
        self.anotaciones.push((accion, autor.tipo(), autor.usuario()));
    }
}

/// Las identidades de un contacto nuevo, todas principales y ordenadas por el texto de su tipo, como las devuelve PostgreSQL
/// (`ORDER BY tipo`).
fn identidades_de(e: &mut Estado, nuevo: &NuevoContacto) -> Vec<Identidad> {
    let mut v: Vec<Identidad> = nuevo
        .identidades()
        .into_iter()
        .map(|(tipo, valor)| Identidad {
            id: e.nuevo_id_de_identidad(),
            tipo,
            valor: valor.to_owned(),
            es_principal: true,
        })
        .collect();
    v.sort_by_key(|i| i.tipo.como_texto());
    v
}

/// Deja las identidades en el orden de PostgreSQL: por tipo, la principal primero y, a igual, la más antigua (el orden en que
/// se agregaron, que es el del vector).
fn ordenar(identidades: &mut [Identidad]) {
    identidades.sort_by_key(|i| (i.tipo.como_texto(), !i.es_principal));
}

impl GuardarContacto for Almacen {
    /// Como PostgreSQL: una identidad o un documento repetidos en la empresa no dejan nada guardado.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoContacto,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        if e.identidad_repetida(empresa, &nuevo.identidades()) {
            return Err(ErrorGuardar::IdentidadRepetida);
        }
        if let Some(d) = &nuevo.documento
            && e.contactos
                .iter()
                .any(|(x, c)| *x == empresa && c.documento.as_ref() == Some(d))
        {
            return Err(ErrorGuardar::DocumentoRepetido);
        }
        let id = ContactoId::desde(Uuid::from_u128(e.siguiente()));
        let creado_en = e.ahora();
        let c = Contacto {
            id,
            nombre: nuevo.nombre.clone(),
            documento: nuevo.documento.clone(),
            identidades: identidades_de(&mut e, nuevo),
            consentimientos: vec![],
            version: Version(1),
            creado_en,
        };
        e.contactos.push((empresa, c.clone()));
        e.anotar("crear", autor);
        Ok(c)
    }

    /// Como PostgreSQL: exige la versión, sube la versión y aplica solo lo que viene.
    async fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        cambios: &CambiosContacto,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let existente = e
            .contactos
            .iter()
            .find(|(x, c)| *x == empresa && c.id == contacto)
            .map(|(_, c)| c.clone())
            .ok_or(ErrorGuardar::NoExiste)?;
        if existente.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        if let Some(Some(d)) = &cambios.documento
            && e.contactos
                .iter()
                .any(|(x, c)| *x == empresa && c.id != contacto && c.documento.as_ref() == Some(d))
        {
            return Err(ErrorGuardar::DocumentoRepetido);
        }
        let (_, c) = e
            .contactos
            .iter_mut()
            .find(|(x, c)| *x == empresa && c.id == contacto)
            .unwrap();
        if let Some(n) = &cambios.nombre {
            c.nombre.clone_from(n);
        }
        if let Some(d) = &cambios.documento {
            c.documento.clone_from(d);
        }
        c.version = Version(version.0 + 1);
        e.anotar("editar", autor);
        Ok(e.completo(empresa, contacto).unwrap())
    }

    /// Como PostgreSQL: el mismo teléfono en la empresa devuelve el mismo contacto; solo el que crea anota.
    async fn buscar_o_crear_por_telefono(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
    ) -> Result<(Contacto, bool), ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let existente = e
            .contactos
            .iter()
            .filter(|(x, _)| *x == empresa)
            .find(|(_, c)| c.principal(TipoIdentidad::Telefono) == Some(telefono.como_texto()))
            .map(|(_, c)| c.id);
        if let Some(id) = existente {
            return Ok((e.completo(empresa, id).unwrap(), false));
        }
        let id = ContactoId::desde(Uuid::from_u128(e.siguiente()));
        let creado_en = e.ahora();
        let c = Contacto {
            id,
            nombre: None,
            documento: None,
            identidades: vec![Identidad {
                id: e.nuevo_id_de_identidad(),
                tipo: TipoIdentidad::Telefono,
                valor: telefono.como_texto().to_owned(),
                es_principal: true,
            }],
            consentimientos: vec![],
            version: Version(1),
            creado_en,
        };
        e.contactos.push((empresa, c.clone()));
        e.anotar("crear", autor);
        Ok((c, true))
    }
}

impl GuardarIdentidad for Almacen {
    /// Como PostgreSQL: exige la versión y la sube, el valor no se repite en la empresa y la identidad es la principal de su
    /// tipo solo si no había otra.
    async fn agregar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nueva: &NuevaIdentidad,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let actual = e.completo(empresa, contacto).ok_or(ErrorGuardar::NoExiste)?;
        if actual.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        if e.identidad_repetida(empresa, &[(nueva.tipo, nueva.valor.as_str())]) {
            return Err(ErrorGuardar::IdentidadRepetida);
        }
        let id = e.nuevo_id_de_identidad();
        let (_, c) = e
            .contactos
            .iter_mut()
            .find(|(x, c)| *x == empresa && c.id == contacto)
            .unwrap();
        let es_principal = !c
            .identidades
            .iter()
            .any(|i| i.tipo == nueva.tipo && i.es_principal);
        c.identidades.push(Identidad {
            id,
            tipo: nueva.tipo,
            valor: nueva.valor.clone(),
            es_principal,
        });
        ordenar(&mut c.identidades);
        c.version = Version(version.0 + 1);
        e.anotar("agregar_identidad", autor);
        Ok(e.completo(empresa, contacto).unwrap())
    }

    /// Como PostgreSQL: exige la versión y la sube, nunca deja al contacto sin identidades y, si quitó la principal de un tipo,
    /// la más antigua de ese tipo pasa a ser la principal. Si algo falla no cambia nada.
    async fn quitar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        identidad: IdentidadId,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let actual = e.completo(empresa, contacto).ok_or(ErrorGuardar::NoExiste)?;
        if actual.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let Some(posicion) = actual.identidades.iter().position(|i| i.id == identidad) else {
            return Err(ErrorGuardar::IdentidadNoExiste);
        };
        if actual.identidades.len() <= 1 {
            return Err(ErrorGuardar::UltimaIdentidad);
        }
        let (_, c) = e
            .contactos
            .iter_mut()
            .find(|(x, c)| *x == empresa && c.id == contacto)
            .unwrap();
        // El vector guarda el orden en que se agregaron: la posición es la de la entidad leída.
        let quitada = c.identidades.remove(posicion);
        if quitada.es_principal
            && let Some(otra) = c.identidades.iter_mut().find(|i| i.tipo == quitada.tipo)
        {
            otra.es_principal = true;
        }
        ordenar(&mut c.identidades);
        c.version = Version(version.0 + 1);
        e.anotar("quitar_identidad", autor);
        Ok(e.completo(empresa, contacto).unwrap())
    }
}

impl GuardarConsentimiento for Almacen {
    /// Como PostgreSQL: solo agrega al historial y el contacto tiene que ser de la empresa.
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoConsentimiento,
    ) -> Result<Consentimiento, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        if e.completo(empresa, contacto).is_none() {
            return Err(ErrorGuardar::NoExiste);
        }
        let k = Consentimiento {
            finalidad: nuevo.finalidad,
            canal: nuevo.canal,
            otorgado: nuevo.otorgado,
            fuente: nuevo.fuente.clone(),
            registrado_en: e.ahora(),
        };
        e.historial.push((empresa, contacto, k.clone()));
        e.anotar("registrar_consentimiento", autor);
        Ok(k)
    }
}

impl GuardarAceptacionDeLanding for Almacen {
    /// Como PostgreSQL: busca o crea el contacto por teléfono con la misma lógica de [`GuardarContacto::buscar_o_crear_por_telefono`],
    /// suma una fila de historial por cada cobertura de la aceptación (también a quien se había dado de baja), rellena el nombre solo
    /// si estaba vacío y se salta un correo repetido en la empresa.
    async fn aceptar_desde_landing(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
        esperado: Option<ContactoId>,
        a: &AceptacionValida,
    ) -> Result<ContactoId, ErrorAceptar> {
        // Como PostgreSQL, en una transacción: si el contacto no es el esperado no queda nada, ni el contacto nuevo. El doble mira
        // antes de crear, para no dejar el contacto.
        let existente = self.estado.lock().unwrap().contactos.iter().find_map(|(x, c)| {
            (*x == empresa && c.principal(TipoIdentidad::Telefono) == Some(telefono.como_texto()))
                .then_some(c.id)
        });
        if esperado.is_some_and(|e| existente != Some(e)) {
            return Err(ErrorAceptar::ContactoDistinto);
        }
        let contacto = self
            .buscar_o_crear_por_telefono(autor, empresa, telefono)
            .await
            .unwrap()
            .0
            .id;
        let mut e = self.estado.lock().unwrap();
        for c in &a.cubre {
            let k = Consentimiento {
                finalidad: c.finalidad,
                canal: c.canal,
                otorgado: true,
                fuente: "landing".into(),
                registrado_en: e.ahora(),
            };
            e.historial.push((empresa, contacto, k));
        }
        let correo_libre = a
            .correo
            .as_ref()
            .is_some_and(|c| !e.identidad_repetida(empresa, &[(TipoIdentidad::Email, c.como_texto())]));
        let nuevo_id = e.nuevo_id_de_identidad();
        let c = e
            .contactos
            .iter_mut()
            .find(|(x, c)| *x == empresa && c.id == contacto)
            .map(|(_, c)| c)
            .unwrap();
        let mut cambio = false;
        if let (None, Some(n)) = (&c.nombre, &a.nombre) {
            c.nombre = Some(n.clone());
            cambio = true;
        }
        if let (true, Some(correo)) = (correo_libre, &a.correo) {
            let es_principal = !c
                .identidades
                .iter()
                .any(|i| i.tipo == TipoIdentidad::Email && i.es_principal);
            c.identidades.push(Identidad {
                id: nuevo_id,
                tipo: TipoIdentidad::Email,
                valor: correo.como_texto().to_owned(),
                es_principal,
            });
            cambio = true;
        }
        if cambio {
            c.version = Version(c.version.0 + 1);
        }
        e.anotar("aceptar_desde_landing", autor);
        Ok(contacto)
    }
}

/// La vista de un contacto, armada como la armaría la consulta SQL.
fn vista(c: &Contacto) -> ContactoVista {
    ContactoVista {
        id: c.id,
        nombre: c.nombre.as_ref().map(|n| n.como_texto().to_owned()),
        tipo_documento: c.documento.as_ref().map(|d| d.tipo.como_texto()),
        numero_documento: c.documento.as_ref().map(|d| d.numero.como_texto().to_owned()),
        identidades: c
            .identidades
            .iter()
            .map(|i| IdentidadVista {
                id: i.id,
                tipo: i.tipo.como_texto(),
                valor: i.valor.clone(),
                es_principal: i.es_principal,
            })
            .collect(),
        consentimientos: c
            .consentimientos
            .iter()
            .map(|k| ConsentimientoVista {
                finalidad: k.finalidad.como_texto(),
                canal: k.canal.como_texto(),
                otorgado: k.otorgado,
                fuente: k.fuente.clone(),
                registrado_en: k.registrado_en,
            })
            .collect(),
        version: c.version,
        creado_en: c.creado_en,
    }
}

impl LeerContactos for Almacen {
    async fn contacto(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoVista>, ErrorAlmacen> {
        Ok(self
            .estado
            .lock()
            .unwrap()
            .completo(empresa, contacto)
            .as_ref()
            .map(vista))
    }

    /// Como la consulta SQL: por id, después de `despues`, por nombre (sin mayúsculas) o por dígitos del teléfono.
    async fn listar(
        &self,
        empresa: EmpresaId,
        busqueda: &BusquedaContactos,
        despues: Option<ContactoId>,
        limite: Limite,
    ) -> Result<Vec<ContactoItem>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        let mut v: Vec<&Contacto> = e
            .contactos
            .iter()
            .filter(|(x, _)| *x == empresa)
            .map(|(_, c)| c)
            .filter(|c| despues.is_none_or(|d| c.id > d))
            .filter(|c| match &busqueda.texto {
                None => true,
                Some(t) => {
                    let por_nombre = c
                        .nombre
                        .as_ref()
                        .is_some_and(|n| n.como_texto().to_lowercase().contains(&t.to_lowercase()));
                    let por_telefono = busqueda.digitos.as_ref().is_some_and(|d| {
                        c.identidades
                            .iter()
                            .any(|i| i.tipo == TipoIdentidad::Telefono && i.valor.contains(d.as_str()))
                    });
                    por_nombre || por_telefono
                }
            })
            .collect();
        v.sort_by_key(|c| c.id);
        Ok(v.into_iter()
            .take(usize::from(limite.valor()) + 1)
            .map(|c| ContactoItem {
                id: c.id,
                nombre: c.nombre.as_ref().map(|n| n.como_texto().to_owned()),
                telefono: c.principal(TipoIdentidad::Telefono).map(str::to_owned),
                correo: c.principal(TipoIdentidad::Email).map(str::to_owned),
                creado_en: c.creado_en,
            })
            .collect())
    }
}

impl LeerResumenContacto for Almacen {
    async fn resumen(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
    ) -> Result<Option<ContactoResumen>, ErrorAlmacen> {
        Ok(self
            .estado
            .lock()
            .unwrap()
            .completo(empresa, contacto)
            .as_ref()
            .map(resumen_de))
    }

    /// Como la consulta SQL: los de la empresa entre los pedidos, ordenados por id y sin repetir.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        contactos: &[ContactoId],
    ) -> Result<Vec<ContactoResumen>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        let mut v: Vec<ContactoResumen> = e
            .contactos
            .iter()
            .filter(|(x, c)| *x == empresa && contactos.contains(&c.id))
            .map(|(_, c)| resumen_de(c))
            .collect();
        v.sort_by_key(|r| r.id);
        Ok(v)
    }

    /// Como la consulta SQL: nombre plegado que contiene, documento exacto o teléfono que termina en los dígitos; con nombre
    /// primero, por nombre y luego por id, y hasta `limite`.
    async fn buscar(
        &self,
        empresa: EmpresaId,
        b: &BusquedaPorPersona,
        limite: u16,
    ) -> Result<Vec<ContactoResumen>, ErrorAlmacen> {
        let e = self.estado.lock().unwrap();
        let mut v: Vec<ContactoResumen> = e
            .contactos
            .iter()
            .filter(|(x, _)| *x == empresa)
            .map(|(_, c)| resumen_de(c))
            .filter(|r| {
                r.nombre.as_deref().is_some_and(|n| plegar(n).contains(&b.nombre))
                    || b.documento
                        .as_ref()
                        .is_some_and(|d| r.documento.as_ref().is_some_and(|x| &x.numero == d))
                    || b.digitos
                        .as_ref()
                        .is_some_and(|d| r.telefono.as_ref().is_some_and(|t| t.ends_with(d.as_str())))
            })
            .collect();
        v.sort_by(|a, z| (a.nombre.is_none(), &a.nombre, a.id).cmp(&(z.nombre.is_none(), &z.nombre, z.id)));
        v.truncate(usize::from(limite));
        Ok(v)
    }
}

/// Las empresas que existen y su estado.
#[derive(Clone, Default)]
pub struct Empresas(Arc<Mutex<HashMap<EmpresaId, EstadoEmpresa>>>);

impl Empresas {
    pub fn con(lista: &[(EmpresaId, EstadoEmpresa)]) -> Self {
        Self(Arc::new(Mutex::new(lista.iter().copied().collect())))
    }
}

impl ConsultaEmpresa for Empresas {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().get(&empresa).copied())
    }
}
