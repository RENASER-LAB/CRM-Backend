//! Las consultas de seguimiento: comprueban el permiso del actor, leen vistas por los puertos de lectura y completan el nombre
//! del contacto con `contactos`. Leer pide `seguimiento:ver`; cada persona ve lo suyo y, con `seguimiento:ver_todo`, lo de toda
//! la empresa, y solo de las marcas que ve (spec 028): las pasan a los puertos, que filtran dentro del SQL. No usan puertos ni
//! tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::{decidir, marcas_del_actor};
use super::error::ErrorSeguimiento;
use crate::alcance::Alcance;
use crate::ports::inbound::{ConsultasSeguimiento, FiltroBandeja, FiltroKanban};
use crate::ports::outbound::{
    ConsultaEmpresa, ConsultaEquipo, CriterioBandeja, CriterioKanban, FichaLeida, LeerBandeja, LeerContactos,
    LeerFicha, LeerIndicadores, LeerKanban, LeerMarcasVisibles, LeerTareasDeHoy, Momento, Reloj,
};
use crate::vista::{
    AtencionVista, BandejaVista, ColumnaVista, ContactoVista, EmbudoVista, EntradaVista, FichaVista,
    LeadVista, PasoVista, RendimientoVista, ResumenVista, TareaDeHoyVista,
};
use kernel::{Acceso, Actor, ContactoId, EmpresaId, OportunidadId, Permiso, UsuarioId};
use seguimiento_domain::{DatosDeAtencion, EstadoAtencion, Etapa, calcular_atencion, estado_de_paso};
use std::collections::{BTreeSet, HashMap, HashSet};
use time::OffsetDateTime;

/// Las cinco etapas del camino del embudo; `perdido` se muestra aparte (como `CAMINO` de `embudo-etapas.tsx`).
const CAMINO_DEL_EMBUDO: [Etapa; 5] = [
    Etapa::Nuevo,
    Etapa::Contactado,
    Etapa::Inscrito,
    Etapa::Asistio,
    Etapa::Cliente,
];

/// Las consultas, genéricas sobre el almacén de lectura, la consulta a empresas, el reloj, el módulo de contactos, el equipo y las
/// marcas visibles (DIP).
pub struct ServicioConsultasSeguimiento<L, E, R, C, P, M> {
    lectura: L,
    empresas: E,
    reloj: R,
    contactos: C,
    equipo: P,
    marcas: M,
}

impl<L, E, R, C, P, M> ServicioConsultasSeguimiento<L, E, R, C, P, M>
where
    E: ConsultaEmpresa,
    R: Reloj,
    C: LeerContactos,
{
    /// Arma el servicio con sus puertos de salida (la lectura, `empresas`, el reloj, `contactos`, el equipo y las marcas visibles);
    /// lo compone `apps/api` y lo llaman los handlers por [`ConsultasSeguimiento`].
    pub fn nuevo(lectura: L, empresas: E, reloj: R, contactos: C, equipo: P, marcas: M) -> Self {
        Self {
            lectura,
            empresas,
            reloj,
            contactos,
            equipo,
            marcas,
        }
    }

    /// Para leer: el actor tiene `seguimiento:ver` ([`decidir`]). A quien no ve la empresa, como si no existiera; a un miembro
    /// sin el permiso, «sin permiso». Devuelve su alcance.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<Alcance, ErrorSeguimiento> {
        decidir(&self.empresas, actor, empresa, Permiso::SeguimientoVer, false).await
    }

    /// Para leer una lista o una ficha de oportunidades: [`Self::para_leer`], y quien no ve todo pero maneja el seguimiento
    /// (`seguimiento:manejar`) ve además las que no tienen asesor, para poder tomarlas ([`Alcance::PropioOLibre`]; decisión del
    /// dueño, 2026-12-16). Lo de otros asesores sigue oculto. Preguntar por `manejar` no es una negación: no se registra.
    async fn para_ver_oportunidades(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Alcance, ErrorSeguimiento> {
        let alcance = self.para_leer(actor, empresa).await?;
        Ok(match alcance {
            Alcance::Propio(yo)
                if actor.puede(empresa, Permiso::SeguimientoManejar, true) == Acceso::Permitido =>
            {
                Alcance::PropioOLibre(yo)
            }
            otro => otro,
        })
    }

    /// La hora y la zona de la empresa para contar «hoy»: la hora del reloj y [`ConsultaEmpresa::zona_horaria`] (otra pregunta a
    /// empresas por su API; sin zona, la de por defecto).
    async fn momento(&self, empresa: EmpresaId) -> Result<(OffsetDateTime, String), ErrorSeguimiento> {
        Ok((self.reloj.ahora(), self.empresas.zona_horaria(empresa).await?))
    }

    /// Los datos de los contactos de la página, de a uno por contacto distinto, con [`LeerContactos::resumenes`]. Los que no
    /// se encuentran quedan con solo su id.
    async fn contactos_de(
        &self,
        empresa: EmpresaId,
        ids: impl IntoIterator<Item = ContactoId>,
    ) -> Result<HashMap<ContactoId, ContactoVista>, ErrorSeguimiento> {
        let distintos: Vec<ContactoId> = ids.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        if distintos.is_empty() {
            return Ok(HashMap::new());
        }
        let leidos = self.contactos.resumenes(empresa, &distintos).await?;
        Ok(leidos.into_iter().map(|c| (c.id, c)).collect())
    }
}

/// Pone en cada oportunidad los datos de su contacto, si se encontraron.
fn completar(leads: &mut [LeadVista], contactos: &HashMap<ContactoId, ContactoVista>) {
    for lead in leads {
        if let Some(c) = contactos.get(&lead.contacto.id) {
            lead.contacto = c.clone();
        }
    }
}

impl<L, E, R, C, P, M> ConsultasSeguimiento for ServicioConsultasSeguimiento<L, E, R, C, P, M>
where
    L: LeerBandeja + LeerKanban + LeerFicha + LeerTareasDeHoy + LeerIndicadores,
    E: ConsultaEmpresa,
    R: Reloj,
    C: LeerContactos,
    P: ConsultaEquipo,
    M: LeerMarcasVisibles,
{
    /// Las oportunidades visibles por urgencia, con [`LeerBandeja::bandeja`], el filtro de marca y la pestaña pedida; después
    /// completa los contactos. Una pestaña desconocida es un dato inválido del campo `estado`.
    async fn bandeja(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroBandeja,
    ) -> Result<BandejaVista, ErrorSeguimiento> {
        let alcance = self.para_ver_oportunidades(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        let estado = f.estado.as_deref().map(EstadoAtencion::desde_texto).transpose()?;
        let criterio = CriterioBandeja {
            marca: f.marca,
            estado,
            sin_asignar: f.sin_asignar,
            limite: f.limite,
        };
        let mut leida = self
            .lectura
            .bandeja(
                empresa,
                alcance,
                &marcas,
                criterio,
                Momento { ahora, zona: &zona },
            )
            .await?;
        let contactos = self
            .contactos_de(empresa, leida.filas.iter().map(|l| l.contacto.id))
            .await?;
        completar(&mut leida.filas, &contactos);
        Ok(BandejaVista {
            pestanas: leida.pestanas,
            datos: leida.filas,
            hay_mas: leida.hay_mas,
        })
    }

    /// Las seis columnas del kanban con [`LeerKanban::kanban`]; después completa los contactos de todas las tarjetas.
    async fn kanban(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroKanban,
    ) -> Result<Vec<ColumnaVista>, ErrorSeguimiento> {
        let alcance = self.para_ver_oportunidades(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        let mut columnas = self
            .lectura
            .kanban(
                empresa,
                alcance,
                &marcas,
                CriterioKanban {
                    marca: f.marca,
                    sin_asignar: f.sin_asignar,
                    limite: f.limite,
                },
                Momento { ahora, zona: &zona },
            )
            .await?;
        let mut ids = Vec::new();
        for columna in &columnas {
            ids.extend(columna.oportunidades.iter().map(|l| l.contacto.id));
        }
        let contactos = self.contactos_de(empresa, ids).await?;
        for columna in &mut columnas {
            completar(&mut columna.oportunidades, &contactos);
        }
        Ok(columnas)
    }

    /// La ficha con [`LeerFicha::ficha`]; una que no existe o es de otro asesor (sin `ver_todo`) es 404. Calcula la atención y
    /// el estado de cada paso con el dominio ([`calcular_atencion`], [`estado_de_paso`]) y completa el contacto.
    async fn ficha(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        oportunidad: OportunidadId,
    ) -> Result<FichaVista, ErrorSeguimiento> {
        let alcance = self.para_ver_oportunidades(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        let f = self
            .lectura
            .ficha(
                empresa,
                alcance,
                &marcas,
                oportunidad,
                Momento { ahora, zona: &zona },
            )
            .await?
            .ok_or(ErrorSeguimiento::NoExiste)?;
        let contacto = self
            .contactos_de(empresa, [f.contacto.id])
            .await?
            .remove(&f.contacto.id)
            .unwrap_or_else(|| f.contacto.clone());
        Ok(armar_ficha(f, contacto, ahora))
    }

    /// Las tareas de hoy con [`LeerTareasDeHoy::tareas_de_hoy`]; después completa los contactos.
    async fn tareas_de_hoy(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<TareaDeHoyVista>, ErrorSeguimiento> {
        let alcance = self.para_leer(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        let mut tareas = self
            .lectura
            .tareas_de_hoy(empresa, alcance, &marcas, Momento { ahora, zona: &zona })
            .await?;
        let contactos = self
            .contactos_de(empresa, tareas.iter().map(|t| t.contacto.id))
            .await?;
        for t in &mut tareas {
            if let Some(c) = contactos.get(&t.contacto.id) {
                t.contacto = c.clone();
            }
        }
        Ok(tareas)
    }

    /// Los indicadores con [`LeerIndicadores::resumen`].
    async fn resumen(&self, actor: &Actor, empresa: EmpresaId) -> Result<ResumenVista, ErrorSeguimiento> {
        let alcance = self.para_leer(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        Ok(self
            .lectura
            .resumen(empresa, alcance, &marcas, Momento { ahora, zona: &zona })
            .await?)
    }

    /// El rendimiento por asesor con [`LeerIndicadores::rendimiento`], completado con todo el equipo de seguimiento
    /// ([`ConsultaEquipo::que_manejan`]): quien tiene `seguimiento:manejar` sale aunque tenga 0 oportunidades (decisión del dueño,
    /// 2026-12-16). Quien ve todo recibe al equipo entero; quien ve lo suyo, solo su fila. Los que tienen oportunidades y ya no
    /// están en el equipo salen igual, sin nombre.
    async fn rendimiento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<RendimientoVista>, ErrorSeguimiento> {
        let alcance = self.para_leer(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        let (ahora, zona) = self.momento(empresa).await?;
        let mut filas = self
            .lectura
            .rendimiento(empresa, alcance, &marcas, Momento { ahora, zona: &zona })
            .await?;
        let equipo = self.equipo.que_manejan(empresa).await?;
        for f in &mut filas {
            f.nombre = equipo
                .iter()
                .find(|m| m.id == f.asesor_id)
                .map(|m| m.nombre.clone());
        }
        let con_filas: HashSet<UsuarioId> = filas.iter().map(|f| f.asesor_id).collect();
        let sin_filas = equipo
            .into_iter()
            .filter(|m| alcance.persona().is_none_or(|yo| yo == m.id))
            .filter(|m| !con_filas.contains(&m.id))
            .map(|m| RendimientoVista {
                asesor_id: m.id,
                nombre: Some(m.nombre),
                asignados: 0,
                contactados: 0,
                inscritos: 0,
                vencidas: 0,
            });
        filas.extend(sin_filas);
        Ok(filas)
    }
}

/// Arma la ficha desde lo leído: la atención (con la próxima tarea pendiente), el embudo, los pasos de la cadencia con su
/// estado y la línea de tiempo.
fn armar_ficha(f: FichaLeida, contacto: ContactoVista, ahora: OffsetDateTime) -> FichaVista {
    let proxima_tarea = f
        .tareas
        .iter()
        .filter(|t| t.hecha_en.is_none() && t.cancelada_en.is_none())
        .map(|t| t.vence_en)
        .min();
    let atencion = calcular_atencion(
        &DatosDeAtencion {
            etapa: f.etapa,
            ingreso: f.ingreso,
            atendido_en: f.atendido_en,
            proxima_tarea,
        },
        ahora,
        f.hoy,
    );
    let cerrada = f.etapa.esta_cerrada();
    let cadencia: Vec<PasoVista> = f
        .tareas
        .iter()
        .filter_map(|t| {
            Some(PasoVista {
                tarea_id: t.id,
                dia: t.paso_cadencia?,
                canal: t.canal.como_texto(),
                texto: t.texto.clone(),
                vence_en: t.vence_en,
                hecha_en: t.hecha_en,
                cancelada_en: t.cancelada_en,
                estado: estado_de_paso(
                    t.hecha_en.is_some(),
                    t.cancelada_en.is_some(),
                    t.vence_en,
                    ahora,
                    cerrada,
                )
                .como_texto(),
            })
        })
        .collect();
    let intentos = f
        .tareas
        .iter()
        .filter(|t| t.paso_cadencia.is_some() && t.hecha_en.is_some())
        .count();
    FichaVista {
        id: f.id,
        contacto,
        marca_id: f.marca_id,
        asesor_id: f.asesor_id,
        etapa: f.etapa.como_texto(),
        motivo_perdida: f.motivo_perdida,
        origen: f.origen.map(|o| o.como_texto()),
        ingreso: f.ingreso,
        atendido_en: f.atendido_en,
        version: f.version,
        intentos: i64::try_from(intentos).unwrap_or(i64::MAX),
        atencion: AtencionVista::from(atencion),
        embudo: EmbudoVista {
            camino: CAMINO_DEL_EMBUDO.map(Etapa::como_texto),
            etapa: f.etapa.como_texto(),
            perdida: f.etapa == Etapa::Perdido,
        },
        cadencia,
        linea_de_tiempo: f
            .linea_de_tiempo
            .into_iter()
            .map(|e| EntradaVista {
                fecha: e.fecha,
                clase: if e.es_interaccion { "interaccion" } else { "etapa" },
                tipo: e.es_interaccion.then_some(e.tipo_o_etapa),
                texto: e.texto,
                etapa: (!e.es_interaccion).then_some(e.tipo_o_etapa),
                autor_tipo: "equipo",
                autor_id: e.autor_id,
            })
            .collect(),
    }
}

impl<L, E, R, C, P, M> seguimiento_api::AtribucionCampana for ServicioConsultasSeguimiento<L, E, R, C, P, M>
where
    L: crate::ports::outbound::LeerAtribucion,
    E: Send + Sync,
    R: Send + Sync,
    C: Send + Sync,
    P: Send + Sync,
    M: Send + Sync,
{
    /// Campañas ya comprobó el permiso y la marca. Solo se devuelve el total.
    async fn contactos_unicos(
        &self,
        empresa: EmpresaId,
        marca: kernel::MarcaId,
        campana: kernel::CampanaId,
    ) -> Result<i64, kernel::ErrorAlmacen> {
        self.lectura.contactos_unicos(empresa, marca, campana).await
    }
}
