//! Un dominio habilitado solo puede resolver las páginas que le asignó la misma empresa.
use super::publico::{PaginaPublica, ServicioPublico};
use crate::ports::{
    Comprobacion, ConsultaEmpresa, Entorno, ErrorGuardar, EstadoEmpresa, GuardarCampanas, LeerCampanas,
    LeerProductos,
};
use campanas_domain::{
    AmbitoDePrueba, EstadoCampana,
    sitio::{activo, pasivo},
};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId};

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum UsoSitio {
    Visita,
    SoloCabeceras,
    Registro,
}

pub struct SolicitudSitio<'a> {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub dominio: &'a str,
    pub ruta: &'a str,
    pub prueba: Option<&'a str>,
    pub permiso: Option<&'a str>,
    pub uso: UsoSitio,
}

pub enum EntregaSitio {
    Archivo {
        pagina: PaginaPublica,
        base: String,
        activo: bool,
    },
    Montaje(String),
    Medicion(String),
    Registro(String),
    ConBarra,
}

/// Solo las bases que pueden terminar en un recurso público, con o sin barra guardada.
fn candidatas(ruta: &str, registro: bool) -> Vec<String> {
    // Las imágenes importadas pueden llevar @2x. La base de la campaña conserva su alfabeto.
    let admite_arroba = !registro && pasivo(ruta.trim_start_matches('/')).is_some();
    if ruta.len() > 512
        || !ruta.starts_with('/')
        || ruta.contains("//")
        || !ruta
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c) || (admite_arroba && c == b'@'))
        || ruta.split('/').any(|s| matches!(s, "." | ".." | "_fuentes"))
        || matches!(
            ruta.split('/').nth(1),
            Some("l" | "v1" | "salud" | "listo" | "webhooks" | "openapi.json")
        )
    {
        return vec![];
    }
    let mut rutas = vec![];
    for (i, _) in ruta.match_indices('/') {
        let (base, resto) = ruta.split_at(i + 1);
        let valido = if registro {
            resto == "registro"
        } else {
            matches!(
                resto,
                "" | "index.html"
                    | "montaje.js"
                    | "medicion.js"
                    | "registro"
                    | "registro/"
                    | "registro/index.html"
                    | "gracias"
                    | "gracias/"
                    | "gracias/index.html"
                    | "privacidad"
                    | "privacidad/"
                    | "privacidad/index.html"
            ) || activo(resto).is_some()
                || pasivo(resto).is_some()
        };
        if valido && !base.contains('@') {
            rutas.push(base.into());
            if base != "/" {
                rutas.push(base[..i].into());
            }
        }
    }
    if !ruta.ends_with('/') && !ruta.contains('.') && !ruta.contains('@') {
        rutas.push(ruta.into());
        rutas.push(format!("{ruta}/"));
    }
    rutas
}

pub trait Sitios: Send + Sync {
    /// Resuelve empresa, asignación, estado y marca del producto antes de entregar la respuesta.
    fn sitio(
        &self,
        s: SolicitudSitio<'_>,
    ) -> impl Future<Output = Result<Option<EntregaSitio>, ErrorAlmacen>> + Send;
}

impl<G, L, P, F, X, E, A> Sitios for ServicioPublico<G, L, P, F, X, E, A>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    P: LeerProductos,
    F: crate::systeme::AnalizarSubidas,
    X: Entorno,
    E: ConsultaEmpresa,
    A: Send + Sync,
{
    /// La marca de prueba corriente permite abrir el HTML. La autorización de activos solo permite leer sus dependencias.
    async fn sitio(&self, s: SolicitudSitio<'_>) -> Result<Option<EntregaSitio>, ErrorAlmacen> {
        let rutas = candidatas(s.ruta, s.uso == UsoSitio::Registro);
        if rutas.is_empty() || self.empresas.estado(s.empresa).await? != Some(EstadoEmpresa::Activa) {
            return Ok(None);
        }
        let Some(asignada) = self
            .leer
            .sitio(s.empresa, s.dominio, &rutas, pasivo(&s.ruta[1..]).is_some())
            .await?
        else {
            return Ok(None);
        };
        let Some(archivo) = asignada.archivo else {
            return Ok(None);
        };
        if asignada.estado == EstadoCampana::Terminada
            || !self
                .productos
                .marcas_de(s.empresa, &[asignada.producto])
                .await?
                .contains(&(asignada.producto, s.marca))
        {
            return Ok(None);
        }
        let base = format!("{}/", asignada.ruta.trim_end_matches('/'));
        let resto = s.ruta.strip_prefix(&base).unwrap_or_default();
        let subida = asignada.montaje.is_some();
        let recurso = if subida {
            resto == "montaje.js" || pasivo(resto).is_some()
        } else {
            activo(resto).is_some()
        };
        let ahora = self.entorno.ahora();
        let ambito = AmbitoDePrueba {
            empresa: s.empresa,
            campana: asignada.campana,
            archivo,
            dominio: s.dominio,
            ruta: &base,
        };
        let temporal = s
            .prueba
            .and_then(|p| ambito.autorizar(&self.clave_prueba, p, ahora.unix_timestamp()));
        let autorizado = recurso
            && s.permiso
                .is_some_and(|p| ambito.permite(&self.clave_prueba, p, ahora.unix_timestamp()));
        if asignada.estado != EstadoCampana::Publicada && temporal.is_none() && !autorizado {
            return Ok(None);
        }
        // El guion de montaje es constante. Nunca lleva datos de la campaña ni concede acceso al archivo.
        if resto == "montaje.js" && asignada.montaje.is_some() {
            return Ok(Some(EntregaSitio::Montaje(asignada.codigo)));
        }
        if s.uso == UsoSitio::Registro {
            return Ok((resto == "registro").then_some(EntregaSitio::Registro(asignada.codigo)));
        }
        if !s.ruta.starts_with(&base) || matches!(resto, "registro" | "gracias" | "privacidad") {
            return Ok(Some(EntregaSitio::ConBarra));
        }
        if resto == "medicion.js" {
            return Ok(Some(EntregaSitio::Medicion(asignada.codigo)));
        }
        let entrada = if resto.is_empty() { "index.html" } else { resto };
        let Some((bytes, tipo)) = self.archivos.leer(s.empresa, archivo).await? else {
            return Ok(None);
        };
        let contenido = if let Some(montaje) = asignada.montaje {
            self.archivos
                .montar(bytes, tipo, montaje, entrada.into(), true)
                .await
                .map_err(|_| ErrorAlmacen::NoDisponible)?
        } else {
            self.archivos.recurso(bytes, tipo, entrada)
        };
        let Some((bytes, tipo)) = contenido else {
            return Ok(None);
        };
        if temporal.is_some() && s.uso == UsoSitio::Visita && entrada == "index.html" {
            let apertura = Comprobacion::AbrioDominio {
                archivo,
                dominio: s.dominio.into(),
                ruta: asignada.ruta,
            };
            self.guardar
                .comprobar(&Autor::sistema(), s.empresa, asignada.campana, &apertura, ahora)
                .await
                .map_err(|e| match e {
                    ErrorGuardar::Almacen(e) => e,
                    _ => ErrorAlmacen::Interno("No se pudo registrar la apertura del dominio.".into()),
                })?;
        }
        Ok(Some(EntregaSitio::Archivo {
            pagina: PaginaPublica {
                subida,
                bytes,
                tipo,
                prueba: temporal.is_some() || autorizado,
                temporal: temporal.filter(|_| !recurso && s.uso == UsoSitio::Visita),
            },
            base,
            activo: recurso && !subida,
        }))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Ninguna ruta inválida se normaliza a otro destino.
    #[test]
    fn las_rutas_son_exactas_y_separan_registro() {
        // Aceptación: 038-D5
        // Seguridad: una ruta manipulada no se interpreta como la portada de otro sitio.
        for ruta in [
            "/../",
            "/lima//",
            "/_fuentes/",
            "/%2e%2e/",
            "/l/abcd/",
            "/v1/yo",
            "/lima\\otro",
        ] {
            assert!(candidatas(ruta, false).is_empty(), "{ruta}");
        }
        assert_eq!(
            candidatas("/lima/registro", true),
            ["/lima/", "/lima", "/lima/registro", "/lima/registro/"]
        );
        assert_eq!(
            candidatas("/lima/gracias/", false),
            ["/lima/", "/lima", "/lima/gracias/", "/lima/gracias"]
        );
        assert!(candidatas("/limax/", false).iter().all(|r| r != "/lima/"));
    }
}
