//! Autentica la entrega completa y separa los avisos antes de resolver sus canales (024-R31).

use kernel::{Acceso, Actor, EmpresaId, ErrorAlmacen, Limite, Pagina, Permiso};
use serde_json::{Value, json};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;
use webhooks_domain::{firma_valida, huella, identificador, reto_valido};

pub struct Recibido {
    pub externo: String,
    pub empresa: Option<EmpresaId>,
    pub contenido: String,
}

/// Única proyección que se permite leer por HTTP.
pub struct AvisoConError {
    pub id: Uuid,
    pub recibido_en: OffsetDateTime,
    pub proveedor: String,
    pub motivo: String,
    pub intentos: i16,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErrorAviso {
    Firma,
    Cuerpo,
    Oculto,
    SinPermiso,
    Almacen(ErrorAlmacen),
}

pub trait Canales: Send + Sync {
    /// Identifica la empresa a partir de la página firmada.
    fn empresa(&self, pagina: &str) -> impl Future<Output = Result<Option<EmpresaId>, ErrorAlmacen>> + Send;
}

pub trait Empresas: Send + Sync {
    /// Distingue una empresa suspendida de una inexistente.
    fn activa(&self, empresa: EmpresaId) -> impl Future<Output = Result<Option<bool>, ErrorAlmacen>> + Send;
}

pub trait RecibirAvisos: Send + Sync {
    /// Solo acepta avisos de una misma entrega verificada.
    fn guardar(&self, avisos: &[Recibido]) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Lista los motivos sin leer el cuerpo ni los ids externos.
    fn errores(
        &self,
        empresa: EmpresaId,
        cursor: Option<Uuid>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<AvisoConError>, ErrorAlmacen>> + Send;
}

pub trait Avisos: Send + Sync {
    /// Verifica el desafío sin revelar el token configurado.
    fn verificar(&self, token: &str, modo: &str, reto: &str) -> bool;
    /// Comprueba la firma antes de resolver cualquier canal.
    fn recibir(&self, firma: &str, cuerpo: &[u8]) -> impl Future<Output = Result<(), ErrorAviso>> + Send;
    /// Autoriza la lectura antes de pedir los errores de una empresa.
    fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cursor: Option<Uuid>,
        limite: Limite,
    ) -> impl Future<Output = Result<Pagina<AvisoConError, Uuid>, ErrorAviso>> + Send;
}

pub struct ServicioAvisos<C, P, E> {
    cola: C,
    canales: P,
    empresas: E,
    clave: Vec<u8>,
    token: String,
}

impl<C, P, E> ServicioAvisos<C, P, E> {
    /// Une los puertos y las credenciales de configuración sin exponerlas en trazas.
    pub fn nuevo(cola: C, canales: P, empresas: E, clave: Vec<u8>, token: String) -> Self {
        Self {
            cola,
            canales,
            empresas,
            clave,
            token,
        }
    }
}

/// Meta admite ids en forma de entero o cadena. Se descartan valores que puedan alterar una ruta.
fn id(valor: &Value) -> Option<String> {
    let texto = valor
        .as_str()
        .map(str::to_owned)
        .or_else(|| valor.as_u64().map(|n| n.to_string()))?;
    identificador(&texto, 100).then_some(texto)
}

/// Mantiene cada cambio junto a su página y comprueba que no señale otra cuenta.
fn separar(cuerpo: &[u8]) -> Option<Vec<(String, Recibido)>> {
    let lote: Value = serde_json::from_slice(cuerpo).ok()?;
    if lote["object"] != "page" {
        return None;
    }
    let mut avisos = Vec::new();
    for entrada in lote["entry"].as_array()? {
        let pagina = id(&entrada["id"])?;
        for cambio in entrada["changes"].as_array()? {
            let valor = &cambio["value"];
            let campo = cambio["field"].as_str()?;
            if !valor.is_object() || (valor.get("page_id").is_some() && id(&valor["page_id"])? != pagina) {
                return None;
            }
            let contenido = json!({"pagina":pagina, "cambio":cambio}).to_string();
            let externo = if campo == "leadgen" && valor.get("leadgen_id").is_some() {
                id(&valor["leadgen_id"])?
            } else {
                huella(&contenido)
            };
            avisos.push((
                pagina.clone(),
                Recibido {
                    externo,
                    empresa: None,
                    contenido,
                },
            ));
        }
    }
    (!avisos.is_empty()).then_some(avisos)
}

impl<C: RecibirAvisos, P: Canales, E: Empresas> Avisos for ServicioAvisos<C, P, E> {
    /// Usa la misma clave que recibir para comparar los tokens en tiempo constante.
    fn verificar(&self, token: &str, modo: &str, reto: &str) -> bool {
        reto_valido(&self.clave, &self.token, token, modo, reto)
    }

    /// Valida incluso el último cambio antes de consultar el primero y resuelve cada cuenta una sola vez.
    async fn recibir(&self, firma: &str, cuerpo: &[u8]) -> Result<(), ErrorAviso> {
        if !firma_valida(&self.clave, firma, cuerpo) {
            return Err(ErrorAviso::Firma);
        }
        let mut paginas = std::collections::HashMap::new();
        let mut avisos = Vec::new();
        for (pagina, mut aviso) in separar(cuerpo).ok_or(ErrorAviso::Cuerpo)? {
            let empresa = match paginas.get(&pagina) {
                Some(&e) => e,
                None => {
                    let e = self.canales.empresa(&pagina).await.map_err(ErrorAviso::Almacen)?;
                    paginas.insert(pagina, e);
                    e
                }
            };
            aviso.empresa = empresa;
            avisos.push(aviso);
        }
        // Mismo orden de claves para dos lotes que traigan los mismos ids en distinto orden.
        avisos.sort_by(|a, b| a.externo.cmp(&b.externo));
        self.cola.guardar(&avisos).await.map_err(ErrorAviso::Almacen)
    }

    /// El permiso se decide para la misma empresa que se pasa al filtro obligatorio del almacén global.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cursor: Option<Uuid>,
        limite: Limite,
    ) -> Result<Pagina<AvisoConError, Uuid>, ErrorAviso> {
        let activa = self
            .empresas
            .activa(empresa)
            .await
            .map_err(ErrorAviso::Almacen)?
            .ok_or(ErrorAviso::Oculto)?;
        match actor
            .puede(empresa, Permiso::AnunciosVer, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => return Err(ErrorAviso::Oculto),
            Acceso::SinPermiso => return Err(ErrorAviso::SinPermiso),
            Acceso::Permitido => {}
        }
        let filas = self
            .cola
            .errores(empresa, cursor, limite)
            .await
            .map_err(ErrorAviso::Almacen)?;
        Ok(Pagina::desde_filas(filas, limite, |a| a.id))
    }
}
