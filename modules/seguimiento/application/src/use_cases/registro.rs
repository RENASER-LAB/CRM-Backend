//! El registro desde una landing o un formulario de Meta (spec 027): implementa la API pública `RegistrarDesdeLanding` sobre los
//! puertos de salida. No lleva actor ni permisos (quien llama ya decidió); su autor es el sistema. Comparte el servicio de comandos
//! con `comandos.rs` y se apoya en contactos (`AceptarEnContactos`) y en el almacén de leads (`GuardarLeadDeLanding`). Un lead puede
//! llegar incompleto y completarse después con el mismo `id_externo` (`ResultadoRegistro`).

use super::comandos::ServicioComandosSeguimiento;
use crate::ports::outbound::{
    AceptacionParaContactos, AceptarEnContactos, ConsultaEmpresa, ConsultaMarca, ErrorAceptarContacto,
    EstadoEmpresa, GuardarLeadDeLanding, LeadGuardado, Reloj,
};
use kernel::ContactoId;
use kernel::{Autor, EmpresaId};
use seguimiento_api::{
    ErrorRegistro, LeadRegistrado, RegistrarDesdeLanding, RegistroLanding, ResultadoRegistro, ViaLead,
};
use seguimiento_domain::{DatosDeLead, ErrorDato, NuevoLead, Origen, respuestas_caben};

/// De la vía que dice la API al origen de la tabla `leads`.
fn origen_de(via: ViaLead) -> Origen {
    match via {
        ViaLead::Landing => Origen::Landing,
        ViaLead::FormularioMeta => Origen::FormularioMeta,
    }
}

/// El resultado público a partir de lo guardado y de lo que hizo esta llamada.
fn registrado(g: LeadGuardado, resultado: ResultadoRegistro) -> LeadRegistrado {
    LeadRegistrado {
        contacto: g.contacto,
        lead: g.lead,
        oportunidad: g.oportunidad,
        resultado,
    }
}

/// Cuántas veces se vuelve a mirar cuando otro pedido a la vez guardó el mismo `id_externo` justo antes: la segunda ya lo encuentra.
/// El tercero es solo margen.
const VUELTAS: usize = 3;

/// Los datos sin validar, prestados del registro, en la forma del dominio. Antes de copiar las respuestas mira si caben
/// ([`respuestas_caben`]): un envío hostil con millones de valores se rechaza sin recorrerlos.
fn datos_de(r: &RegistroLanding) -> Result<DatosDeLead<'_>, ErrorDato> {
    respuestas_caben(r.respuestas.len(), r.respuestas.iter().map(|x| x.valores.len()))?;
    let o = &r.origen;
    Ok(DatosDeLead {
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
            ("utm_term", o.utm_term.as_deref()),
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
        completo: r.completo,
    })
}

impl<A, E, R, C, P, M> ServicioComandosSeguimiento<A, E, R, C, P, M>
where
    A: GuardarLeadDeLanding,
    C: AceptarEnContactos,
{
    /// Le pide a contactos, en UNA operación, buscar o crear el contacto por teléfono y registrar la aceptación
    /// ([`AceptarEnContactos::aceptar_desde_landing`]). Con `esperado`, el teléfono tiene que ser de ese contacto: otro es
    /// [`ErrorRegistro::IdExternoDeOtroRegistro`] y contactos no guarda nada.
    async fn aceptar(
        &self,
        empresa: EmpresaId,
        registro: &RegistroLanding,
        nuevo: &NuevoLead,
        esperado: Option<ContactoId>,
    ) -> Result<ContactoId, ErrorRegistro> {
        let c = &registro.consentimiento;
        self.contactos
            .aceptar_desde_landing(
                empresa,
                &nuevo.telefono,
                AceptacionParaContactos {
                    nombre: nuevo.nombre.clone(),
                    correo: nuevo.correo.clone(),
                    version: c.version.clone(),
                    texto: c.texto.clone(),
                    ip: c.ip,
                    cubre: c.cubre.clone(),
                    contacto_esperado: esperado,
                },
            )
            .await
            .map_err(|e| match e {
                ErrorAceptarContacto::TelefonoInvalido => ErrorRegistro::DatoInvalido { campo: "telefono" },
                ErrorAceptarContacto::DatoInvalido(campo) => ErrorRegistro::DatoInvalido { campo },
                ErrorAceptarContacto::ContactoDistinto => ErrorRegistro::IdExternoDeOtroRegistro,
                ErrorAceptarContacto::EmpresaNoExiste | ErrorAceptarContacto::EmpresaSuspendida => {
                    ErrorRegistro::EmpresaNoDisponible
                }
                ErrorAceptarContacto::Almacen(a) => ErrorRegistro::Almacen(a),
            })
    }

    /// Ya hay un lead con ese `id_externo` (`ya`): si es de otra marca, [`ErrorRegistro::IdExternoDeOtroRegistro`]; si ya está
    /// completo o este registro es incompleto, [`ResultadoRegistro::SinCambios`]; si estaba incompleto y este registro es completo,
    /// lo completa: contactos suma el nombre, el correo y la cobertura con el contacto esperado (otro teléfono es
    /// `IdExternoDeOtroRegistro`) y [`GuardarLeadDeLanding::completar`] agrega las respuestas y lo calculado. Si otro pedido a la
    /// vez lo completó primero, también `SinCambios`: solo uno dice «quedó completo».
    async fn sobre_un_lead_existente(
        &self,
        empresa: EmpresaId,
        registro: &RegistroLanding,
        nuevo: &NuevoLead,
        ya: LeadGuardado,
    ) -> Result<LeadRegistrado, ErrorRegistro> {
        if ya.marca != Some(nuevo.marca) {
            return Err(ErrorRegistro::IdExternoDeOtroRegistro);
        }
        if ya.completo || !nuevo.completo {
            return Ok(registrado(ya, ResultadoRegistro::SinCambios));
        }
        self.aceptar(empresa, registro, nuevo, Some(ya.contacto)).await?;
        Ok(
            match self
                .almacen
                .completar(&Autor::sistema(), empresa, ya.lead, nuevo)
                .await?
            {
                Some(g) => registrado(g, ResultadoRegistro::Completado),
                None => registrado(ya, ResultadoRegistro::SinCambios),
            },
        )
    }
}

impl<A, E, R, C, P, M> RegistrarDesdeLanding for ServicioComandosSeguimiento<A, E, R, C, P, M>
where
    A: GuardarLeadDeLanding,
    E: ConsultaEmpresa + ConsultaMarca,
    R: Reloj,
    C: AceptarEnContactos,
    P: Send + Sync,
    M: Send + Sync,
{
    /// En este orden, para no guardar nada si algo falla: sin `otorgado`, [`ErrorRegistro::SinConsentimiento`]; luego los datos
    /// ([`NuevoLead::validar`]); la empresa activa; que la marca sea de la empresa ([`ConsultaMarca::existe`]: una ajena o
    /// inexistente es `DatoInvalido{campo: "marca_id"}`). Después mira si ese `id_externo` ya está registrado
    /// ([`GuardarLeadDeLanding::buscar_registrado`]): si lo está, [`Self::sobre_un_lead_existente`] (completar, no cambiar nada o
    /// `IdExternoDeOtroRegistro`). Si no, contactos busca o crea el contacto por su teléfono y registra la aceptación en UNA sola
    /// transacción ([`Self::aceptar`]), así nunca queda un contacto sin su aceptación, y al final [`GuardarLeadDeLanding::registrar`]
    /// guarda lead, respuestas, oportunidad y auditoría en otra transacción, de seguimiento. Si otro pedido a la vez guardó el mismo
    /// `id_externo` primero, vuelve a mirar (hasta [`VUELTAS`] veces). Si guardar el lead falla, el contacto y su aceptación quedan
    /// completos y reintentar con el mismo `id_externo` los reutiliza sin duplicar nada.
    async fn registrar(
        &self,
        empresa: EmpresaId,
        registro: RegistroLanding,
    ) -> Result<LeadRegistrado, ErrorRegistro> {
        if !registro.consentimiento.otorgado {
            return Err(ErrorRegistro::SinConsentimiento);
        }
        let nuevo = datos_de(&registro)
            .and_then(|d| NuevoLead::validar(d, self.reloj.ahora()))
            .map_err(|e| ErrorRegistro::DatoInvalido { campo: e.campo })?;
        match self.empresas.estado(empresa).await? {
            Some(EstadoEmpresa::Activa) => {}
            _ => return Err(ErrorRegistro::EmpresaNoDisponible),
        }
        if !self.empresas.existe(empresa, nuevo.marca).await? {
            return Err(ErrorRegistro::DatoInvalido { campo: "marca_id" });
        }
        for _ in 0..VUELTAS {
            if let Some(ya) = self
                .almacen
                .buscar_registrado(empresa, nuevo.origen, &nuevo.id_externo)
                .await?
            {
                return self.sobre_un_lead_existente(empresa, &registro, &nuevo, ya).await;
            }
            let contacto = self.aceptar(empresa, &registro, &nuevo, None).await?;
            if let Some(g) = self
                .almacen
                .registrar(&Autor::sistema(), empresa, contacto, &nuevo)
                .await?
            {
                let resultado = ResultadoRegistro::Creado {
                    completo: nuevo.completo,
                };
                return Ok(registrado(g, resultado));
            }
        }
        Err(ErrorRegistro::Almacen(kernel::ErrorAlmacen::NoDisponible))
    }
}
