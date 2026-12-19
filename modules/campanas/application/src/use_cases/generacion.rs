//! La campaña controla tanto el contexto de presentación como la referencia al archivo revisado.
use super::*;
use campanas_api::generacion::{Datos, Entrega, Error, ParaGenerar};
use serde_json::json;

/// Conserva las diferencias entre falta de acceso, ausencia y conflicto de edición.
fn traducir(e: ErrorDeCampanas) -> Error {
    match e {
        ErrorDeCampanas::NoExiste => Error::NoExiste,
        ErrorDeCampanas::SinPermiso | ErrorDeCampanas::EmpresaSuspendida => Error::SinPermiso,
        ErrorDeCampanas::Almacen(e) => Error::Almacen(e),
        _ => Error::Conflicto,
    }
}

/// El formulario del kit usa las mismas preguntas activas que el receptor de B1.
pub(super) fn contexto(c: &VistaCampana, l: &VistaLanding, pixel: Option<String>) -> String {
    let d = &l.datos;
    let etapas = d
        .etapas
        .iter()
        .filter_map(|e| {
            Some(json!({"disparador":e.disparador,
        "evento":campanas_domain::nombre_de_etapa(d.prefijo_eventos.as_deref()?,&e.nombre)}))
        })
        .collect::<Vec<_>>();
    let preguntas=l.preguntas.iter().filter(|q| !q.retirada).map(|q| {
        let opciones=q.opciones.iter().map(|o|json!({"texto":o.texto,"puntos":o.puntos,"descalifica":o.descalifica})).collect::<Vec<_>>();
        json!({"id":q.id.valor(),"paso":q.paso,"orden":q.orden,"etiqueta":q.etiqueta,"tipo":q.tipo.como_texto(),
            "obligatoria":q.obligatoria,"ayuda":q.ayuda,"palabra":q.palabra,"opciones":opciones})
    }).collect::<Vec<_>>();
    let consentimiento = d
        .consentimiento
        .as_ref()
        .map(|v| json!({"texto":v.texto(),"version":v.version()}));
    json!({"codigo":c.codigo,"base":format!("/l/{}/",c.codigo),"titular":d.titular,"descripcion":d.descripcion,
        "etapas":etapas,"registro":d.registro.como_texto(),"consentimiento":consentimiento,"preguntas":preguntas,"pixel":pixel,
        "link_pago":d.link_pago,"filtro":d.filtro,"puntaje_minimo":d.puntaje_minimo,"fotos":[],"secciones":[]}).to_string()
}

impl<G, L, E, M, P, A, F, X> ParaGenerar for ServicioComandosCampanas<G, L, E, M, P, A, F, X>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    F: ArchivosDePagina,
    X: Entorno,
{
    /// El navegador puede equivocarse. El mismo evaluador que usa el registro comprueba todos los envíos.
    async fn evaluar_ensayo(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envios: &[campanas_api::EnvioDeRespuestas],
    ) -> Result<Vec<campanas_api::Evaluacion>, Error> {
        let pagina = self
            .0
            .leer
            .landing(empresa, campana)
            .await
            .map_err(Error::Almacen)?
            .ok_or(Error::Incompleta)?;
        envios
            .iter()
            .map(|envio| {
                crate::use_cases::publico::evaluar_envio(&pagina, envio, None).map_err(|_| Error::Incompleta)
            })
            .collect()
    }

    /// Fija el ámbito por la campaña autorizada antes de buscar la última página de su marca.
    async fn ultima_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<Vec<u8>>, Error> {
        let (_, marca) = self
            .cargar(actor, empresa, campana, Permiso::LandingsGenerar, Uso::Cambio)
            .await
            .map_err(traducir)?;
        let ids = self
            .0
            .leer
            .productos_de_campanas(empresa)
            .await
            .map_err(Error::Almacen)?;
        let productos = self
            .0
            .productos
            .marcas_de(empresa, &ids)
            .await
            .map_err(Error::Almacen)?
            .into_iter()
            .filter_map(|(id, m)| (m == marca).then_some(id))
            .collect::<Vec<_>>();
        let Some(archivo) = self
            .0
            .leer
            .ultimo_paquete(empresa, campana, &productos)
            .await
            .map_err(Error::Almacen)?
        else {
            return Ok(None);
        };
        Ok(self
            .0
            .archivos
            .leer(empresa, archivo)
            .await
            .map_err(Error::Almacen)?
            .filter(|(_, tipo)| tipo == "application/zip")
            .map(|(bytes, _)| bytes))
    }

    /// El mismo permiso del diseñador cubre las propuestas previas a la generación.
    async fn autorizar_propuesta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<(), Error> {
        let (c, _) = self
            .cargar(actor, empresa, campana, Permiso::LandingsGenerar, Uso::Cambio)
            .await
            .map_err(traducir)?;
        if c.estado == EstadoCampana::Terminada {
            return Err(Error::Conflicto);
        }
        Ok(())
    }

    /// Reutiliza la conversión del formulario y la validación del dominio.
    fn propuesta_valida(&self, preguntas: &[PedidoPregunta]) -> bool {
        preguntas
            .iter()
            .map(|q| pregunta(q).map(|(_, p)| p))
            .collect::<Result<Vec<_>, _>>()
            .is_ok_and(|activas| validar_cuestionario(Registro::Cuestionario, &activas).is_ok())
    }

    /// Vuelve a consultar la marca y el permiso incluso dentro del trabajador.
    async fn datos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        escritura: bool,
    ) -> Result<Datos, Error> {
        let (permiso, uso) = if escritura {
            (Permiso::LandingsGenerar, Uso::Cambio)
        } else {
            (Permiso::CampanasVer, Uso::Consulta)
        };
        let (c, marca) = self
            .cargar(actor, empresa, campana, permiso, uso)
            .await
            .map_err(traducir)?;
        if escritura && c.estado == EstadoCampana::Terminada {
            return Err(Error::Conflicto);
        }
        let l = self
            .0
            .leer
            .landing(empresa, campana)
            .await
            .map_err(Error::Almacen)?
            .ok_or(Error::Incompleta)?;
        let recurso = match l.datos.pixel {
            Some(id) => Some(id),
            None => self
                .cuenta(empresa, c.cuenta)
                .await
                .map_err(traducir)?
                .and_then(|r| r.pixel),
        };
        let pixel = match recurso {
            Some(id) => self
                .0
                .anuncios
                .pixel(empresa, id)
                .await
                .map_err(Error::Almacen)?
                .filter(|p| p.marca.is_none_or(|m| m == marca))
                .map(|p| p.id_meta),
            None => None,
        };
        Ok(Datos {
            ajustes: l.ajustes.clone(),
            marca,
            producto: c.producto,
            fecha_evento: c.fecha_evento,
            version: c.version,
            anterior: l.archivo,
            contexto: contexto(&c, &l, pixel),
        })
    }

    /// Verifica acceso y delega el bloqueo y la versión a campañas.
    async fn guardar_ajustes(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        ajustes: &str,
    ) -> Result<(), Error> {
        self.cargar(actor, empresa, campana, Permiso::CampanasManejar, Uso::Cambio)
            .await
            .map_err(traducir)?;
        self.0
            .guardar
            .guardar_ajustes(&Autor::equipo(actor), empresa, campana, version, ajustes)
            .await
            .map_err(|e| traducir(e.into()))
    }

    /// La comprobación interna no entrega datos del archivo ni del usuario.
    async fn entregada(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        trabajo: Uuid,
    ) -> Result<bool, kernel::ErrorAlmacen> {
        self.0.leer.entregada(empresa, campana, trabajo).await
    }

    /// La revisión acompaña al archivo, conservando siempre la aprobación anterior.
    async fn guardar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        entrega: Entrega,
    ) -> Result<(), Error> {
        let (c, _) = self
            .cargar(actor, empresa, campana, Permiso::LandingsGenerar, Uso::Cambio)
            .await
            .map_err(traducir)?;
        let l = self
            .0
            .leer
            .landing(empresa, campana)
            .await
            .map_err(Error::Almacen)?
            .ok_or(Error::Incompleta)?;
        if c.version != entrega.version || l.archivo != entrega.anterior {
            return Err(Error::Conflicto);
        }
        let archivo = self
            .0
            .archivos
            .guardar_pagina(empresa, entrega.paquete, "application/zip", actor.usuario)
            .await
            .map_err(|e| traducir(e.into()))?;
        // La huella entregada pertenece al kit, aunque la edición sustituida fuera una subida.
        let mut l = l;
        l.origen = Some("generador".into());
        let revision = crate::ports::RevisionDePagina {
            version_generada: Some(c.version),
            subida: None,
            trabajo: Some(entrega.trabajo),
            huella_generacion: Some(super::disenos::huella_del_kit(&c, &l, &entrega.contexto)),
            archivo,
            huella: huella_actual(&c, &l),
            estado: "sin_hallazgos",
            ahora: self.0.entorno.ahora(),
        };
        self.0
            .guardar
            .entregar(
                &Autor::equipo(actor),
                empresa,
                campana,
                c.version,
                l.archivo,
                &revision,
            )
            .await
            .map_err(|e| traducir(e.into()))
    }

    /// La vista y las descargas del kit requieren origen y archivo de la misma edición autorizada.
    async fn descargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Vec<u8>, Error> {
        self.cargar(actor, empresa, campana, Permiso::CampanasVer, Uso::Consulta)
            .await
            .map_err(traducir)?;
        let archivo = self
            .0
            .leer
            .landing(empresa, campana)
            .await
            .map_err(Error::Almacen)?
            .filter(|l| l.origen.as_deref() == Some("generador"))
            .and_then(|l| l.archivo)
            .ok_or(Error::NoExiste)?;
        self.0
            .archivos
            .leer(empresa, archivo)
            .await
            .map_err(Error::Almacen)?
            .filter(|(_, t)| t == "application/zip")
            .map(|(b, _)| b)
            .ok_or(Error::NoExiste)
    }
}
