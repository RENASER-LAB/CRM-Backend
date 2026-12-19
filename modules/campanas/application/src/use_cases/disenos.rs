//! Guardar conserva la edición. Usar invalida su revisión y deja intacta la página de visitantes.
use super::{ServicioComandosCampanas, Uso, huella_actual, persona, texto};
use crate::disenos::{
    AccionDiseno, CambiarDisenos, CambioDiseno, ComandosDisenos, EdicionVista, GuardarDisenos,
    MaterialDiseno, TipoDiseno,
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
    huella_con_material(c, l, &material_de_campana(material))
}

/// La comparación histórica usa el mismo contexto y el material exacto que guardaba el primer editor.
fn huella_con_material(c: &crate::VistaCampana, l: &crate::VistaLanding, material: &str) -> String {
    let datos = format!("{}|{material}", compatibilidad(c, l));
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
    /// La versión protege la ficha y el archivo protege la edición. La revisión aplica al guardar, antes de comprobar el origen.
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
        let mut l = self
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
        let servicios = &self.campanas.0;
        let (accion, diseno) = match accion {
            AccionDiseno::Guardar(nombre) => {
                let nombre = texto("nombre", &nombre, 200)?;
                crate::systeme::cargar_agenda(&servicios.productos, empresa, &c, &mut l).await?;
                if l.revisada_en.is_none()
                    || !super::super::vista::revision_vigente(&c, &l, &huella_actual(&c, &l))
                {
                    return Err(ErrorDeCampanas::Version);
                }
                (AccionDiseno::Guardar(nombre), None)
            }
            AccionDiseno::Usar(id) => (AccionDiseno::Usar(id), Some(id)),
        };
        let tipo = match (diseno, l.origen.as_deref()) {
            (None, Some("subida")) => {
                confirmar_subida(
                    &l.agenda,
                    tipo_importado(
                        &servicios.archivos,
                        empresa,
                        l.archivo.ok_or(ErrorDeCampanas::Version)?,
                    ),
                    servicios.productos.agenda(empresa, c.producto),
                )
                .await?
            }
            (None, Some("generador")) | (Some(_), _) => {
                verificar(
                    (&servicios.guardar, &self.material),
                    actor,
                    empresa,
                    &c,
                    &l,
                    diseno,
                    true,
                )
                .await?
            }
            _ => return Err(ErrorDeCampanas::Version),
        };
        let huella = if tipo == TipoDiseno::Generado {
            compatibilidad(&c, &l)
        } else {
            huella_actual(&c, &l)
        };
        self.campanas
            .0
            .guardar
            .cambiar_diseno(
                &Autor::equipo(actor),
                empresa,
                campana,
                CambioDiseno {
                    tipo,
                    revisada_en: l.revisada_en,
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

/// Guarda solo si la agenda leída después del original sigue siendo la de su revisión.
async fn confirmar_subida(
    antes: &crate::systeme::Agenda,
    archivo: impl Future<Output = Result<TipoDiseno, ErrorDeCampanas>>,
    agenda: impl Future<Output = Result<crate::systeme::Agenda, kernel::ErrorAlmacen>>,
) -> Result<TipoDiseno, ErrorDeCampanas> {
    crate::systeme::confirmar(antes, archivo, agenda, || ErrorDeCampanas::Version).await
}

/// La captura del estudio usa el tipo almacenado por la carga, sin confiar en el nombre del diseño.
async fn tipo_importado(
    f: &impl ArchivosDePagina,
    e: EmpresaId,
    id: uuid::Uuid,
) -> Result<TipoDiseno, ErrorDeCampanas> {
    let (_, mime) = f.leer(e, id).await?.ok_or(ErrorDeCampanas::NoExiste)?;
    match mime.as_str() {
        "text/html" => Ok(TipoDiseno::HtmlImportado),
        "application/zip" => Ok(TipoDiseno::ZipImportado),
        _ => Err(ErrorDeCampanas::Version),
    }
}

/// Solo se admite la huella histórica si el documento original, incluidos sus ajustes, aún coincide entero.
fn coincide(esperada: &str, datos: &str, huella: impl Fn(&str) -> String) -> bool {
    let material = material_de_campana(datos);
    huella(&material) == esperada || (material != datos && huella(datos) == esperada)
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
) -> Result<TipoDiseno, ErrorDeCampanas> {
    use crate::disenos::OrigenDiseno;
    let (trabajo, huella) = match guardar.origen(empresa, c.id, diseno, l.archivo).await? {
        OrigenDiseno::HtmlImportado => return Ok(TipoDiseno::HtmlImportado),
        OrigenDiseno::ZipImportado => return Ok(TipoDiseno::ZipImportado),
        OrigenDiseno::Generado {
            trabajo,
            huella_generacion,
        } => (trabajo, huella_generacion),
    };
    let datos = material.material(actor, empresa, c.id, trabajo, generar).await?;
    if !coincide(&huella, &datos, |m| huella_con_material(c, l, m)) {
        return Err(ErrorDeCampanas::Version);
    }
    Ok(TipoDiseno::Generado)
}

#[cfg(test)]
mod pruebas {
    use super::{coincide, material_de_campana};

    /// Mismo id, distinto horario durante la lectura del tipo de archivo. La captura debe devolver conflicto.
    #[tokio::test]
    async fn reprogramar_mientras_se_lee_el_original_impide_guardarlo() {
        // Aceptación: 039-R1
        let id = uuid::Uuid::now_v7();
        let inicio = time::OffsetDateTime::UNIX_EPOCH;
        let agenda = vec![(id, inicio)];
        let hora = std::cell::Cell::new(inicio);
        let resultado = super::confirmar_subida(
            &agenda,
            async {
                hora.set(inicio + time::Duration::hours(1));
                Ok(super::TipoDiseno::ZipImportado)
            },
            async { Ok(vec![(id, hora.get())]) },
        )
        .await;
        assert!(matches!(resultado, Err(super::ErrorDeCampanas::Version)));
    }

    /// Las versiones previas incluyen el color. Su huella sigue validando todos los campos originales.
    #[test]
    fn conserva_la_huella_historica_solo_con_material_identico() {
        // Aceptación: 037-R4
        let datos = r#"{"ajustes":{"color":"azul"},"precio":50}"#;
        let huella = |m: &str| campanas_domain::sitio::huella_activo(m.as_bytes());
        let anterior = huella(datos);
        assert!(coincide(&anterior, datos, huella));
        assert!(!coincide(&anterior, &datos.replace("azul", "verde"), huella));
        assert!(!coincide(&anterior, &datos.replace("50", "60"), huella));
        let nueva = huella(&material_de_campana(datos));
        assert!(coincide(&nueva, &datos.replace("azul", "verde"), huella));
        assert!(!coincide(&nueva, &datos.replace("50", "60"), huella));
    }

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
