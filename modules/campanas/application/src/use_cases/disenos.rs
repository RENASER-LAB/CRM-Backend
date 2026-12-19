//! Guardar conserva la edición. Usar invalida su revisión y deja intacta la página de visitantes.
use super::{ServicioComandosCampanas, Uso, huella_actual, persona, texto};
use crate::disenos::{
    AccionDiseno, CambiarDisenos, CambioDiseno, ComandosDisenos, EdicionVista, GuardarDisenos, MaterialDiseno,
};
use crate::{
    ArchivosDePagina, ConsultaEmpresa, Entorno, ErrorDeCampanas, EstadoCampana, GuardarCampanas,
    LeerAnuncios, LeerCampanas, LeerMarcasVisibles, LeerProductos,
};
use kernel::{Actor, Autor, CampanaId, EmpresaId, Permiso};

/// La huella propia añade los textos, la medición y las coberturas sin invalidar la revisión histórica de la 024.
pub(crate) fn compatibilidad(c: &crate::VistaCampana, l: &crate::VistaLanding) -> String {
    let d = &l.datos;
    let etapas = d
        .etapas
        .iter()
        .map(|e| (&e.nombre, &e.disparador))
        .collect::<Vec<_>>();
    let cubre = d.consentimiento.as_ref().map(|k| {
        k.cubre()
            .iter()
            .map(|x| (x.finalidad.como_texto(), x.canal.como_texto()))
            .collect::<Vec<_>>()
    });
    let datos = serde_json::json!([
        c.producto,
        c.fecha_evento,
        c.cuenta,
        d.prefijo_eventos,
        etapas,
        cubre,
        super::generacion::contexto(c, l, d.pixel.map(|id| id.to_string()))
    ]);
    campanas_domain::huella_de(
        &datos.to_string(),
        d.registro,
        d.filtro,
        d.puntaje_minimo.map(i32::from),
        &[],
    )
}

/// El paquete guarda su estilo. Las reglas del editor afectan la próxima generación, no el material de la campaña.
fn material_de_campana(material: &str) -> String {
    let Ok(serde_json::Value::Object(mut datos)) = serde_json::from_str(material) else {
        return material.to_owned();
    };
    if datos.remove("ajustes").is_none() {
        return material.to_owned();
    }
    serde_json::Value::Object(datos).to_string()
}

/// Une la ficha y el material validado por el generador. Ni las fotos ni las respuestas se guardan en auditoría.
pub(super) fn huella_del_kit(c: &crate::VistaCampana, l: &crate::VistaLanding, material: &str) -> String {
    let datos = format!("{}|{}", compatibilidad(c, l), material_de_campana(material));
    campanas_domain::huella_de(
        &datos,
        l.datos.registro,
        l.datos.filtro,
        l.datos.puntaje_minimo.map(i32::from),
        &[],
    )
}

impl<G, L, E, M, P, A, F, X, R> CambiarDisenos
    for ComandosDisenos<ServicioComandosCampanas<G, L, E, M, P, A, F, X>, R>
where
    R: MaterialDiseno,
    G: GuardarCampanas + GuardarDisenos,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    F: ArchivosDePagina,
    X: Entorno,
{
    /// Reutiliza la autorización del generador. La versión puede seguir igual aunque otro trabajo cambie el ZIP.
    async fn cambiar_diseno(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
        edicion: EdicionVista,
        accion: AccionDiseno,
    ) -> Result<(), ErrorDeCampanas> {
        let (c, _) = self
            .campanas
            .cargar(actor, empresa, campana, Permiso::LandingsGenerar, Uso::Cambio)
            .await?;
        let usuario = persona(actor)?;
        let l = self
            .campanas
            .0
            .leer
            .landing(empresa, campana)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        if c.version != edicion.version
            || l.archivo != edicion.archivo
            || c.estado == EstadoCampana::Terminada
        {
            return Err(ErrorDeCampanas::Version);
        }
        let huella = compatibilidad(&c, &l);
        let accion = match accion {
            AccionDiseno::Guardar(nombre) => {
                let nombre = texto("nombre", &nombre, 200)?;
                if l.origen.as_deref() != Some("generador")
                    || l.archivo.is_none()
                    || l.revision_huella.as_ref() != Some(&huella_actual(&c, &l))
                    || l.huella_guardada.as_ref().is_some_and(|h| h != &huella)
                    || l.bloqueantes_abiertos
                    || !matches!(
                        l.revision_estado.as_deref(),
                        Some("sin_hallazgos" | "con_hallazgos")
                    )
                {
                    return Err(ErrorDeCampanas::Version);
                }
                AccionDiseno::Guardar(nombre)
            }
            otra => otra,
        };
        let diseno = match &accion {
            AccionDiseno::Guardar(_) => None,
            AccionDiseno::Usar(id) => Some(*id),
        };
        verificar(
            (&self.campanas.0.guardar, &self.material),
            actor,
            empresa,
            &c,
            &l,
            diseno,
            true,
        )
        .await?;
        self.campanas
            .0
            .guardar
            .cambiar_diseno(
                &Autor::equipo(actor),
                empresa,
                campana,
                CambioDiseno {
                    edicion,
                    accion,
                    revision: l.revision_huella,
                    huella,
                    usuario,
                },
            )
            .await?;
        Ok(())
    }
}

/// Relee el material de la entrega al guardar o usar. Revisar y aprobar conservan sus permisos y solo comprueban diseños guardados.
pub(super) async fn verificar(
    (guardar, material): (&impl GuardarDisenos, &impl MaterialDiseno),
    actor: &Actor,
    empresa: EmpresaId,
    c: &crate::VistaCampana,
    l: &crate::VistaLanding,
    diseno: Option<uuid::Uuid>,
    generar: bool,
) -> Result<(), ErrorDeCampanas> {
    if !generar && l.huella_guardada.is_none() {
        return Ok(());
    }
    let origen = guardar.origen(empresa, c.id, diseno, l.archivo).await?;
    let datos = material
        .material(actor, empresa, c.id, origen.trabajo, generar)
        .await?;
    if origen.huella_generacion != huella_del_kit(c, l, &datos) {
        return Err(ErrorDeCampanas::Version);
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::material_de_campana;

    /// Los ajustes de presentación no invalidan la alternativa, el precio y las fotos sí.
    #[test]
    fn solo_se_separa_el_estilo_del_editor() {
        // Aceptación: 037-R4
        let original = r#"{"fotos":["uno"],"precio":50}"#;
        let ajustado = r#"{"ajustes":{"tema":{"color":"azul"}},"fotos":["uno"],"precio":50}"#;
        assert_eq!(material_de_campana(ajustado), original);
        for cambio in [ajustado.replace("50", "60"), ajustado.replace("uno", "dos")] {
            assert_ne!(material_de_campana(&cambio), original);
        }
    }
}
