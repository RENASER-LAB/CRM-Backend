//! Los comandos de seguimiento: validan con el dominio y guardan por los puertos de escritura. Toda escritura exige el permiso
//! `seguimiento:manejar` y que la empresa exista y esté activa. Lo ajeno (de otro asesor, para quien no ve todo) no existe.

use super::acceso::{decidir, estado_empresa, marcas_del_actor};
use super::error::ErrorSeguimiento;
use crate::alcance::Alcance;
use crate::ports::inbound::{
    CambiarAsesor, ComandosSeguimiento, CrearOportunidad, MoverDeEtapa, RegistrarInteraccion,
};
use crate::ports::outbound::{
    CambioDeAsesor, ConsultaAsesores, ConsultaEmpresa, ConsultaMarca, ErrorContacto, ErrorGuardar,
    EstadoEmpresa, GuardarInteraccion, GuardarOportunidad, GuardarTarea, LeerMarcasVisibles,
    MovimientoDeEtapa, Reloj, ResolverContacto, TareaGuardada, TareaHecha,
};
use crate::vista::{InteraccionVista, OportunidadCreadaVista, OportunidadVista, TareaHechaVista, TareaVista};
use kernel::{
    Actor, Autor, EmpresaId, ErrorAlmacen, MarcasVisibles, OportunidadId, Permiso, TareaId, UsuarioId,
};
use seguimiento_api::{ErrorInteraccionDelBot, RegistrarInteraccionDelBot};
use seguimiento_domain::{
    AutorInteraccion, CambioDeEtapa, ErrorDato, NuevaInteraccion, NuevaOportunidad, Oportunidad, Origen,
};

impl From<ErrorGuardar> for ErrorSeguimiento {
    /// Pasa el error del almacén a uno del caso de uso. Un asesor que no es de la empresa es un dato inválido del campo
    /// `asesor_id`.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
            ErrorGuardar::TareaCancelada => Self::TareaCancelada,
            ErrorGuardar::YaHayUnaAbierta(id) => Self::YaHayUnaAbierta(id),
            ErrorGuardar::AsesorNoExiste => Self::DatoInvalido(ErrorDato {
                campo: "asesor_id",
                motivo: "esa persona no es de la empresa".into(),
            }),
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<ErrorContacto> for ErrorSeguimiento {
    /// Pasa el error de contactos a uno del caso de uso. Un teléfono que no es E.164 es un dato inválido del campo `telefono`.
    fn from(e: ErrorContacto) -> Self {
        match e {
            ErrorContacto::TelefonoInvalido => Self::DatoInvalido(ErrorDato {
                campo: "telefono",
                motivo: "escribe un teléfono con código de país, como +51987654321".into(),
            }),
            ErrorContacto::EmpresaNoExiste => Self::EmpresaNoExiste,
            ErrorContacto::EmpresaSuspendida => Self::EmpresaSuspendida,
            ErrorContacto::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<&Oportunidad> for OportunidadVista {
    /// Copia la entidad a texto plano: la respuesta de todo comando sobre una oportunidad.
    fn from(o: &Oportunidad) -> Self {
        Self {
            id: o.id,
            contacto_id: o.contacto,
            marca_id: o.marca,
            asesor_id: o.asesor,
            etapa: o.etapa.como_texto(),
            motivo_perdida: o.motivo_perdida.clone(),
            atendido_en: o.atendido_en,
            version: o.version,
            creado_en: o.creado_en,
        }
    }
}

impl From<&TareaGuardada> for TareaVista {
    /// Copia la tarea guardada a texto plano.
    fn from(t: &TareaGuardada) -> Self {
        Self {
            id: t.id,
            paso_cadencia: t.paso_cadencia,
            canal: t.canal.como_texto(),
            texto: t.texto.clone(),
            vence_en: t.vence_en,
            hecha_en: t.hecha_en,
        }
    }
}

/// Los comandos, genéricos sobre el almacén de escritura, la consulta a empresas, el reloj, el módulo de contactos, el de personas y
/// las marcas visibles (DIP).
pub struct ServicioComandosSeguimiento<A, E, R, C, P, M> {
    pub(super) almacen: A,
    pub(super) empresas: E,
    pub(super) reloj: R,
    pub(super) contactos: C,
    personas: P,
    marcas: M,
}

impl<A, E, R, C, P, M> ServicioComandosSeguimiento<A, E, R, C, P, M>
where
    E: ConsultaEmpresa,
    P: ConsultaAsesores,
{
    /// Arma el servicio con sus puertos de salida (el almacén de escritura, `empresas`, el reloj, `contactos`, `usuarios` y las
    /// marcas visibles); lo compone `apps/api` y lo llaman los handlers por [`ComandosSeguimiento`].
    pub fn nuevo(almacen: A, empresas: E, reloj: R, contactos: C, personas: P, marcas: M) -> Self {
        Self {
            almacen,
            empresas,
            reloj,
            contactos,
            personas,
            marcas,
        }
    }

    /// Comprueba que la persona a la que se asigna una oportunidad tenga la membresía activa en la empresa. Si es el propio actor y
    /// su membresía activa ya viene en el [`Actor`], no hace falta preguntar. Si no, [`ConsultaAsesores::esta_activo`] (una
    /// pregunta a usuarios por su API); una persona sin membresía activa es un dato inválido del campo `asesor_id`.
    async fn exigir_asesor_activo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        asesor: UsuarioId,
    ) -> Result<(), ErrorSeguimiento> {
        let es_el_actor = actor.usuario == Some(asesor)
            && actor.membresias.iter().any(|m| m.empresa == empresa && m.activa);
        if es_el_actor || self.personas.esta_activo(empresa, asesor).await? {
            return Ok(());
        }
        Err(ErrorSeguimiento::DatoInvalido(ErrorDato {
            campo: "asesor_id",
            motivo: "esa persona no tiene una membresía activa en la empresa".into(),
        }))
    }

    /// Para cambiar algo: el actor tiene `seguimiento:manejar` y la empresa está activa ([`decidir`]). Devuelve el alcance
    /// del actor, que los comandos sobre algo existente pasan al almacén.
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<Alcance, ErrorSeguimiento> {
        decidir(&self.empresas, actor, empresa, Permiso::SeguimientoManejar, true).await
    }
}

impl<A, E, R, C, P, M> ComandosSeguimiento for ServicioComandosSeguimiento<A, E, R, C, P, M>
where
    A: GuardarOportunidad + GuardarTarea + GuardarInteraccion,
    E: ConsultaEmpresa + ConsultaMarca,
    R: Reloj,
    C: ResolverContacto,
    P: ConsultaAsesores,
    M: LeerMarcasVisibles,
{
    /// Primero el permiso ([`Self::exigir`]); luego la marca: una que la persona no ve es 404 (spec 028) y una que no es de la
    /// empresa es 422 `marca_id` ([`ConsultaMarca::existe`], la misma pregunta del registro desde la landing), las dos antes de crear
    /// nada. Después el origen (así a quien manda datos malos no se le crea un contacto),
    /// luego busca o crea el contacto en `contactos` por su teléfono y, al final, [`GuardarOportunidad::crear`] guarda la
    /// oportunidad con su cadencia desde la hora del reloj. El contacto es de otro módulo y tiene su propia transacción: si
    /// guardar la oportunidad falla, el contacto queda (repetir el pedido lo reutiliza).
    async fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: CrearOportunidad,
    ) -> Result<OportunidadCreadaVista, ErrorSeguimiento> {
        let alcance = self.exigir(actor, empresa).await?;
        // Spec 028: una marca que la persona no ve no existe para ella (404), igual que al pedir una publicación; no se crea ni el
        // contacto.
        if !marcas_del_actor(&self.marcas, actor, empresa)
            .await?
            .permite(d.marca_id)
        {
            return Err(ErrorSeguimiento::NoExiste);
        }
        // Una marca inexistente o de otra empresa se dice igual (422): no revela si existe en otra. Quien no ve todas las marcas ya
        // recibió el 404 de arriba con cualquier marca que no tenga asignada, exista o no. Una marca archivada existe: se acepta, como
        // hasta ahora.
        if !self.empresas.existe(empresa, d.marca_id).await? {
            return Err(ErrorSeguimiento::DatoInvalido(ErrorDato {
                campo: "marca_id",
                motivo: "esa marca no es de la empresa".into(),
            }));
        }
        let origen = d.origen.as_deref().map(Origen::desde_texto).transpose()?;
        if let Some(asesor) = d.asesor_id {
            self.exigir_asesor_activo(actor, empresa, asesor).await?;
        }
        let contacto = self
            .contactos
            .buscar_o_crear_por_telefono(empresa, &d.telefono)
            .await?;
        // Sin asesor pedido, la atiende quien la crea, si trabaja en esta empresa (admin-plataforma no: la clave foránea del
        // asesor exige una membresía).
        let es_de_la_empresa = actor.membresias.iter().any(|m| m.empresa == empresa && m.activa);
        let asesor = d.asesor_id.or(actor.usuario.filter(|_| es_de_la_empresa));
        let nueva = NuevaOportunidad::nueva(contacto.id, d.marca_id, asesor, origen, self.reloj.ahora());
        let g = self
            .almacen
            .crear(&Autor::equipo(actor), empresa, alcance, &nueva)
            .await?;
        Ok(OportunidadCreadaVista {
            oportunidad: OportunidadVista::from(&g.oportunidad),
            contacto,
            tareas: g.tareas.iter().map(TareaVista::from).collect(),
        })
    }

    /// Primero el permiso ([`Self::exigir`]), después la etapa y su motivo ([`CambioDeEtapa::nuevo`]) y al final
    /// [`GuardarOportunidad::mover_de_etapa`], que exige la versión y deja el historial y la auditoría en la misma transacción.
    async fn mover_de_etapa(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        d: MoverDeEtapa,
    ) -> Result<OportunidadVista, ErrorSeguimiento> {
        let alcance = self.exigir(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let cambio = CambioDeEtapa::nuevo(&d.etapa, d.motivo_perdida.as_deref())?;
        let o = self
            .almacen
            .mover_de_etapa(
                &Autor::equipo(actor),
                empresa,
                alcance,
                &marcas,
                oportunidad,
                MovimientoDeEtapa {
                    cambio: &cambio,
                    version: d.version,
                    ahora: self.reloj.ahora(),
                },
            )
            .await?;
        Ok(OportunidadVista::from(&o))
    }

    /// Cambia el asesor con [`GuardarOportunidad::cambiar_asesor`], que exige la versión; antes, [`Self::exigir`] y que el nuevo
    /// asesor tenga la membresía activa ([`Self::exigir_asesor_activo`]). Quien no ve todo puede tomar una oportunidad sin asesor
    /// si se la asigna a sí mismo ([`Alcance::PropioOLibre`]).
    async fn cambiar_asesor(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        d: CambiarAsesor,
    ) -> Result<OportunidadVista, ErrorSeguimiento> {
        let alcance = self.exigir(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        if let Some(asesor) = d.asesor_id {
            self.exigir_asesor_activo(actor, empresa, asesor).await?;
        }
        // Quien no ve todo puede tomar una oportunidad sin asesor, pero solo para sí.
        let alcance = match (alcance, d.asesor_id) {
            (Alcance::Propio(yo), Some(asesor)) if yo == asesor => Alcance::PropioOLibre(yo),
            (otro, _) => otro,
        };
        let o = self
            .almacen
            .cambiar_asesor(
                &Autor::equipo(actor),
                empresa,
                alcance,
                &marcas,
                oportunidad,
                CambioDeAsesor {
                    asesor: d.asesor_id,
                    version: d.version,
                },
            )
            .await?;
        Ok(OportunidadVista::from(&o))
    }

    /// Marca la tarea con [`GuardarTarea::marcar_hecha`] a la hora del reloj; repetirlo no cambia la hora. Antes,
    /// [`Self::exigir`].
    async fn marcar_tarea_hecha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        tarea: TareaId,
    ) -> Result<TareaHechaVista, ErrorSeguimiento> {
        let alcance = self.exigir(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let TareaHecha {
            tarea,
            oportunidad,
            intentos,
        } = self
            .almacen
            .marcar_hecha(
                &Autor::equipo(actor),
                empresa,
                alcance,
                &marcas,
                tarea,
                self.reloj.ahora(),
            )
            .await?;
        Ok(TareaHechaVista {
            tarea: TareaVista::from(&tarea),
            oportunidad_id: oportunidad,
            intentos,
        })
    }

    /// Primero el permiso ([`Self::exigir`]), después el tipo y el texto ([`NuevaInteraccion::nueva`], con la persona del
    /// equipo como autor) y al final [`GuardarInteraccion::registrar`], que marca `atendido_en` solo la primera vez.
    async fn registrar_interaccion(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: RegistrarInteraccion,
    ) -> Result<InteraccionVista, ErrorSeguimiento> {
        let alcance = self.exigir(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let nueva = NuevaInteraccion::nueva(
            d.oportunidad_id,
            AutorInteraccion::Equipo(actor.usuario),
            &d.tipo,
            &d.texto,
        )?;
        let g = self
            .almacen
            .registrar(
                &Autor::equipo(actor),
                empresa,
                alcance,
                &marcas,
                &nueva,
                self.reloj.ahora(),
            )
            .await?;
        Ok(InteraccionVista {
            oportunidad_id: nueva.oportunidad,
            tipo: nueva.tipo.como_texto(),
            texto: nueva.texto.como_texto().to_owned(),
            creado_en: g.creado_en,
            marco_atencion: g.marco_atencion,
        })
    }
}

impl<A, E, R, C, P, M> RegistrarInteraccionDelBot for ServicioComandosSeguimiento<A, E, R, C, P, M>
where
    A: GuardarInteraccion,
    E: ConsultaEmpresa,
    R: Reloj,
    C: Send + Sync,
    P: Send + Sync,
    M: Send + Sync,
{
    /// Lo que otros módulos piden por la API de seguimiento: anotar lo que el bot le dijo a la persona. No comprueba permisos
    /// (no hay actor: quien llama ya los decidió), pero la empresa tiene que existir y estar activa. La interacción es del bot,
    /// así que no marca `atendido_en` ([`AutorInteraccion::Bot`]), y su fila de auditoría es del sistema.
    async fn registrar_interaccion_del_bot(
        &self,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
        texto: &str,
    ) -> Result<(), ErrorInteraccionDelBot> {
        match estado_empresa(&self.empresas, empresa).await {
            Ok(EstadoEmpresa::Activa) => {}
            Ok(EstadoEmpresa::Suspendida) => return Err(ErrorInteraccionDelBot::EmpresaSuspendida),
            Err(ErrorSeguimiento::Almacen(a)) => return Err(ErrorInteraccionDelBot::Almacen(a)),
            Err(_) => return Err(ErrorInteraccionDelBot::EmpresaNoExiste),
        }
        let nueva = NuevaInteraccion::nueva(oportunidad, AutorInteraccion::Bot, "nota", texto)
            .map_err(|_| ErrorInteraccionDelBot::TextoInvalido)?;
        match self
            .almacen
            .registrar(
                &Autor::sistema(),
                empresa,
                Alcance::Todo,
                &MarcasVisibles::Todas,
                &nueva,
                self.reloj.ahora(),
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(ErrorGuardar::NoExiste) => Err(ErrorInteraccionDelBot::NoExiste),
            Err(ErrorGuardar::Almacen(a)) => Err(ErrorInteraccionDelBot::Almacen(a)),
            Err(otro) => Err(ErrorInteraccionDelBot::Almacen(ErrorAlmacen::Interno(
                otro.to_string(),
            ))),
        }
    }
}
