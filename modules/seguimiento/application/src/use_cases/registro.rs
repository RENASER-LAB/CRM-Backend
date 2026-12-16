//! El registro desde una landing o un formulario de Meta (spec 027): implementa la API pública `RegistrarDesdeLanding` sobre los
//! puertos de salida. No lleva actor ni permisos (quien llama ya decidió); su autor es el sistema. Comparte el servicio de comandos
//! con `comandos.rs` y se apoya en contactos (`ResolverContacto`, `AceptarEnContactos`) y en el almacén de leads
//! (`GuardarLeadDeLanding`).

use super::comandos::ServicioComandosSeguimiento;
use crate::ports::outbound::{
    AceptacionParaContactos, AceptarEnContactos, ConsultaEmpresa, ErrorAceptarContacto, ErrorContacto,
    EstadoEmpresa, GuardarLeadDeLanding, LeadGuardado, Reloj, ResolverContacto,
};
use kernel::{Autor, EmpresaId, ErrorAlmacen};
use seguimiento_api::{ErrorRegistro, LeadRegistrado, RegistrarDesdeLanding, RegistroLanding, ViaLead};
use seguimiento_domain::{DatosDeLead, NuevoLead, Origen};

/// De la vía que dice la API al origen de la tabla `leads`.
fn origen_de(via: ViaLead) -> Origen {
    match via {
        ViaLead::Landing => Origen::Landing,
        ViaLead::FormularioMeta => Origen::FormularioMeta,
    }
}

/// El resultado público a partir de lo guardado.
fn registrado(g: LeadGuardado) -> LeadRegistrado {
    LeadRegistrado {
        contacto: g.contacto,
        lead: g.lead,
        oportunidad: g.oportunidad,
        nuevo: g.nuevo,
    }
}

/// Los datos sin validar, prestados del registro, en la forma del dominio.
fn datos_de(r: &RegistroLanding) -> DatosDeLead<'_> {
    let o = &r.origen;
    DatosDeLead {
        id_externo: &r.id_externo,
        origen: origen_de(r.via),
        marca: r.marca_id,
        campana: r.campana_id,
        producto: r.producto_id,
        codigo_campana: r.codigo_campana.as_deref(),
        nombre: &r.nombre,
        telefono: &r.telefono,
        correo: r.correo.as_deref(),
        consentimiento_version: &r.consentimiento.version,
        consentimiento_texto: &r.consentimiento.texto,
        cubre: &r.consentimiento.cubre,
        publicidad: vec![
            ("utm_source", o.utm_source.as_deref()),
            ("utm_medium", o.utm_medium.as_deref()),
            ("utm_campaign", o.utm_campaign.as_deref()),
            ("utm_content", o.utm_content.as_deref()),
            ("ctwa_clid", o.ctwa_clid.as_deref()),
            ("fbclid", o.fbclid.as_deref()),
            ("fbp", o.fbp.as_deref()),
            ("fbc", o.fbc.as_deref()),
        ],
        respuestas: r
            .respuestas
            .iter()
            .map(|x| (x.pregunta_id, x.valores.iter().map(String::as_str).collect()))
            .collect(),
        calificado: r.calificado,
        puntaje: r.puntaje,
    }
}

impl<A, E, R, C, P> RegistrarDesdeLanding for ServicioComandosSeguimiento<A, E, R, C, P>
where
    A: GuardarLeadDeLanding,
    E: ConsultaEmpresa,
    R: Reloj,
    C: ResolverContacto + AceptarEnContactos,
    P: Send + Sync,
{
    /// En este orden, para no guardar nada si algo falla: sin `otorgado`, [`ErrorRegistro::SinConsentimiento`]; luego los datos
    /// ([`NuevoLead::validar`]); la empresa activa; si ese `id_externo` ya está registrado, devuelve lo mismo con `nuevo = false`;
    /// busca o crea el contacto (contactos valida el teléfono); registra la aceptación (quien se dio de baja queda aceptado otra vez) y al final
    /// [`GuardarLeadDeLanding::registrar`] guarda lead, respuestas, oportunidad y auditoría en una transacción. El contacto y la
    /// aceptación son de contactos, con su propia transacción: si guardar el lead falla, quedan y reintentar los reutiliza.
    async fn registrar(
        &self,
        empresa: EmpresaId,
        registro: RegistroLanding,
    ) -> Result<LeadRegistrado, ErrorRegistro> {
        if !registro.consentimiento.otorgado {
            return Err(ErrorRegistro::SinConsentimiento);
        }
        let nuevo = NuevoLead::validar(datos_de(&registro), self.reloj.ahora())
            .map_err(|e| ErrorRegistro::DatoInvalido { campo: e.campo })?;
        match self.empresas.estado(empresa).await? {
            Some(EstadoEmpresa::Activa) => {}
            _ => return Err(ErrorRegistro::EmpresaNoDisponible),
        }
        if let Some(ya) = self
            .almacen
            .buscar_registrado(empresa, nuevo.origen, &nuevo.id_externo)
            .await?
        {
            return Ok(registrado(ya));
        }
        let contacto = self
            .contactos
            .buscar_o_crear_por_telefono(empresa, &nuevo.telefono)
            .await
            .map_err(|e| match e {
                ErrorContacto::TelefonoInvalido => ErrorRegistro::DatoInvalido { campo: "telefono" },
                ErrorContacto::EmpresaNoExiste | ErrorContacto::EmpresaSuspendida => {
                    ErrorRegistro::EmpresaNoDisponible
                }
                ErrorContacto::Almacen(a) => ErrorRegistro::Almacen(a),
            })?;
        let c = &registro.consentimiento;
        self.contactos
            .aceptar_desde_landing(
                empresa,
                contacto.id,
                AceptacionParaContactos {
                    nombre: nuevo.nombre.clone(),
                    correo: nuevo.correo.clone(),
                    version: c.version.clone(),
                    texto: c.texto.clone(),
                    ip: c.ip,
                    cubre: c.cubre.clone(),
                },
            )
            .await
            .map_err(|e| match e {
                ErrorAceptarContacto::DatoInvalido(campo) => ErrorRegistro::DatoInvalido { campo },
                ErrorAceptarContacto::EmpresaNoExiste | ErrorAceptarContacto::EmpresaSuspendida => {
                    ErrorRegistro::EmpresaNoDisponible
                }
                // El contacto se acaba de buscar o crear en esta misma empresa: que no exista es una falla nuestra.
                ErrorAceptarContacto::NoExiste => ErrorRegistro::Almacen(ErrorAlmacen::Interno(
                    "seguimiento: el contacto recién creado no existe".into(),
                )),
                ErrorAceptarContacto::Almacen(a) => ErrorRegistro::Almacen(a),
            })?;
        let guardado = self
            .almacen
            .registrar(&Autor::sistema(), empresa, contacto.id, &nuevo)
            .await?;
        Ok(registrado(guardado))
    }
}
