//! Las etapas del procesador: transcribir (una sola vez por material), planear, comprobar el plan, montar y controlar. Cada
//! etapa guarda su avance para retomarla. El permiso de uso del material se comprueba antes de transcribir, antes de la IA y
//! antes de montar (041-R5). Un plan o un control que no pasa gasta una corrección, hasta [`studios_domain::MAX_CORRECCIONES`]
//! (041-R9); sin cupo de IA no se gasta nada y se espera. Los llama [`Procesador::procesar_siguiente`].

use super::procesador::{Contexto, Procesador, Salida};
use crate::ports::outbound::{
    Carpetas, ColaProducciones, Encargo, ErrorPaso, GuardarPerfil, MaterialParaMontar, Materiales, Montador,
    NuevoId, PlanGuardado, Planes, Planificador, Reloj, Transcripciones, Transcriptor, VideoMontado,
};
use kernel::ErrorAlmacen;
use studios_domain::{
    ErrorPlan, Etapa, LimitesPlan, Material, MaterialDelPlan, Palabra, PlanEdicion, Produccion,
};

/// Qué sigue tras un error de un paso externo: sin cupo de IA, esperar; un servicio caído o un tiempo vencido, reintentar (hasta
/// dos veces, con espera creciente) y después fallar; cualquier otro error (lo que entró no sirve), fallar de una vez.
fn tras_error(p: &mut Produccion, e: &ErrorPaso) -> Salida {
    match e {
        ErrorPaso::SinIa => Salida::Espera,
        ErrorPaso::Servicio | ErrorPaso::Tiempo if p.reintentar().is_ok() => Salida::Reintento,
        _ => Salida::Fallo(motivo_de(e)),
    }
}

/// Motivo de fallo cuando el paso externo no sirve: nunca lleva texto crudo del programa o proveedor.
fn motivo_de(e: &ErrorPaso) -> &'static str {
    match *e {
        ErrorPaso::SinIa => "la IA no está disponible",
        ErrorPaso::Tiempo => "un paso superó su tiempo máximo",
        ErrorPaso::Invalido(m) => m,
        ErrorPaso::Servicio => "falló un servicio de producción",
    }
}

impl<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En> Procesador<Co, Ma, Se, Pn, Pf, Tr, Pl, Mo, Ca, En>
where
    Co: ColaProducciones,
    Ma: Materiales,
    Se: Transcripciones,
    Pn: Planes,
    Pf: GuardarPerfil,
    Tr: Transcriptor,
    Pl: Planificador,
    Mo: Montador,
    Ca: Carpetas,
    En: Reloj + NuevoId,
{
    /// Recorre las etapas desde la guardada hasta revisión, fallo, espera o pérdida del arriendo.
    pub(super) async fn recorrer(&self, p: &mut Produccion) -> Result<Salida, ErrorAlmacen> {
        let mut ctx = Contexto {
            correccion: p.nota().map(str::to_owned),
            ..Contexto::default()
        };
        loop {
            if let Some(motivo) = self.tope_superado(p, self.entorno.ahora()) {
                return Ok(Salida::Fallo(motivo));
            }
            let salida = match p.etapa() {
                Etapa::Transcribir => self.transcribir(p).await?,
                Etapa::Planear => self.planear(p, &mut ctx).await?,
                Etapa::Montar => self.montar(p, &mut ctx).await?,
                Etapa::Controlar => self.controlar(p, &mut ctx).await?,
                Etapa::Revision => return Ok(Salida::Fallo("etapa inesperada")),
            };
            if let Some(s) = salida {
                return Ok(s);
            }
        }
    }

    /// Los materiales del pedido con su permiso de uso comprobado AHORA; `Err(motivo)` si falta uno o venció (041-R5).
    async fn materiales_vigentes(
        &self,
        p: &Produccion,
    ) -> Result<Result<Vec<Material>, &'static str>, ErrorAlmacen> {
        let hallados = self.materiales.por_ids(p.empresa(), p.materiales()).await?;
        let ahora = self.entorno.ahora();
        let mut en_orden = Vec::new();
        for id in p.materiales() {
            match hallados.iter().find(|m| m.id() == *id && m.marca() == p.marca()) {
                None => return Ok(Err("un material del pedido ya no existe")),
                Some(m) if !m.uso_vigente(ahora) => return Ok(Err("un material perdió su permiso de uso")),
                Some(m) => en_orden.push(m.clone()),
            }
        }
        Ok(Ok(en_orden))
    }

    /// Material para el agente o el montaje: su ruta real en la carpeta de entrada y sus palabras ya transcritas.
    async fn para_montar(
        &self,
        p: &Produccion,
        ms: &[Material],
    ) -> Result<Result<Vec<MaterialParaMontar>, &'static str>, ErrorAlmacen> {
        let mut fuera = Vec::new();
        for m in ms {
            let Ok(ruta) = self.carpetas.material(p.empresa(), m.ruta()).await else {
                return Ok(Err("un material ya no está en la carpeta de entrada"));
            };
            let palabras = self
                .transcripciones
                .de_material(p.empresa(), m.id())
                .await?
                .unwrap_or_default();
            fuera.push(MaterialParaMontar {
                id: m.id(),
                ruta,
                duracion_ms: m.duracion_ms(),
                palabras,
            });
        }
        Ok(Ok(fuera))
    }

    /// Transcribe cada material que aún no tiene transcripción y la guarda; ya hecha, no se repite (041-R6). Pasa a planear.
    async fn transcribir(&self, p: &mut Produccion) -> Result<Option<Salida>, ErrorAlmacen> {
        let ms = match self.materiales_vigentes(p).await? {
            Ok(ms) => ms,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        for m in &ms {
            if self
                .transcripciones
                .de_material(p.empresa(), m.id())
                .await?
                .is_some()
            {
                continue;
            }
            let Ok(ruta) = self.carpetas.material(p.empresa(), m.ruta()).await else {
                return Ok(Some(Salida::Fallo(
                    "un material ya no está en la carpeta de entrada",
                )));
            };
            let palabras: Vec<Palabra> = match self.transcriptor.transcribir(&ruta).await {
                Ok(pal) => pal,
                Err(e) => return Ok(Some(tras_error(p, &e))),
            };
            self.transcripciones
                .guardar(p.empresa(), m.id(), &palabras)
                .await?;
            // Cada material puede tardar lo que dura Whisper: se renueva el arriendo entre uno y otro (si ya no es nuestra, se para).
            if !self.guardar(p).await? {
                return Ok(Some(Salida::Perdida));
            }
        }
        self.avanzar(p, Etapa::Planear).await
    }

    /// Pasa a la `etapa` y guarda; `Some(Perdida)` si la producción ya no es nuestra, `None` para seguir.
    async fn avanzar(&self, p: &mut Produccion, etapa: Etapa) -> Result<Option<Salida>, ErrorAlmacen> {
        if p.avanzar_a(etapa).is_err() || !self.guardar(p).await? {
            return Ok(Some(Salida::Perdida));
        }
        Ok(None)
    }

    /// Gasta una corrección con el `motivo` del plan o del control; sin correcciones, falla la producción.
    async fn corregir(
        &self,
        p: &mut Produccion,
        ctx: &mut Contexto,
        motivo: String,
    ) -> Result<Option<Salida>, ErrorAlmacen> {
        if p.corregir().is_err() {
            return Ok(Some(Salida::Fallo("se acabaron las correcciones automáticas")));
        }
        ctx.correccion = Some(motivo);
        if !self.guardar(p).await? {
            return Ok(Some(Salida::Perdida));
        }
        Ok(None)
    }

    /// Pide el plan al agente y lo comprueba con [`PlanEdicion::comprobar`]; uno que no cumple se guarda y gasta una
    /// corrección. Sin cupo de IA espera sin gastar nada. Un plan bueno se guarda y pasa a montar.
    async fn planear(&self, p: &mut Produccion, ctx: &mut Contexto) -> Result<Option<Salida>, ErrorAlmacen> {
        let ms = match self.materiales_vigentes(p).await? {
            Ok(ms) => ms,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        let materiales = match self.para_montar(p, &ms).await? {
            Ok(m) => m,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        let (perfil, _) = self.perfiles.leer(p.empresa(), p.marca()).await?;
        let encargo = Encargo {
            empresa: p.empresa(),
            marca: p.marca(),
            modo: p.modo(),
            formato: p.formato(),
            duracion_ms: p.duracion_ms(),
            orden: p.orden().to_owned(),
            perfil: perfil.como_texto(),
            materiales,
            correccion: ctx.correccion.clone(),
        };
        let propuesta = match self.planificador.planear(&encargo).await {
            Ok(x) => x,
            Err(e) => return Ok(Some(tras_error(p, &e))),
        };
        p.anotar_plan(propuesta.tokens, &propuesta.skill.clave, &propuesta.skill.version);
        let del_plan: Vec<MaterialDelPlan> = ms
            .iter()
            .map(|m| MaterialDelPlan {
                id: m.id(),
                duracion_ms: m.duracion_ms(),
            })
            .collect();
        let limites = LimitesPlan {
            duracion_ms: p.duracion_ms(),
            materiales: &del_plan,
        };
        let comprobado = PlanEdicion::comprobar(
            &propuesta.titulo,
            propuesta.cortes.clone(),
            propuesta.con_subtitulos,
            limites,
        );
        self.registrar_plan(
            p,
            ctx,
            propuesta.titulo,
            propuesta.cortes,
            propuesta.con_subtitulos,
            comprobado,
        )
        .await
    }

    /// Guarda el intento de plan (válido o no) y decide: corregir, o pasar a montar con el plan en el contexto.
    async fn registrar_plan(
        &self,
        p: &mut Produccion,
        ctx: &mut Contexto,
        titulo: String,
        cortes: Vec<studios_domain::Corte>,
        con_subtitulos: bool,
        comprobado: Result<PlanEdicion, ErrorPlan>,
    ) -> Result<Option<Salida>, ErrorAlmacen> {
        let (resultado, problemas) = match &comprobado {
            Ok(_) => ("plan_aprobado", Vec::new()),
            Err(e) => ("plan_invalido", vec![e.to_string()]),
        };
        let numero = self
            .planes
            .guardar(
                p.empresa(),
                p.id(),
                &PlanGuardado {
                    titulo,
                    cortes,
                    con_subtitulos,
                    resultado,
                    problemas,
                },
            )
            .await?;
        match comprobado {
            Err(e) => self.corregir(p, ctx, e.to_string()).await,
            Ok(plan) => {
                ctx.plan = Some((plan, numero));
                ctx.correccion = None;
                self.avanzar(p, Etapa::Montar).await
            }
        }
    }

    /// El plan del contexto o, tras un reinicio, el último guardado vuelto a comprobar; `None` si no sirve y hay que replanear.
    async fn plan_vigente(
        &self,
        p: &Produccion,
        ctx: &mut Contexto,
        ms: &[Material],
    ) -> Result<bool, ErrorAlmacen> {
        if ctx.plan.is_some() {
            return Ok(true);
        }
        let Some((numero, g)) = self.planes.ultimo(p.empresa(), p.id()).await? else {
            return Ok(false);
        };
        let del_plan: Vec<MaterialDelPlan> = ms
            .iter()
            .map(|m| MaterialDelPlan {
                id: m.id(),
                duracion_ms: m.duracion_ms(),
            })
            .collect();
        let limites = LimitesPlan {
            duracion_ms: p.duracion_ms(),
            materiales: &del_plan,
        };
        if let Ok(plan) = PlanEdicion::comprobar(&g.titulo, g.cortes, g.con_subtitulos, limites) {
            ctx.plan = Some((plan, numero));
            return Ok(true);
        }
        Ok(false)
    }

    /// Vuelve a planear sin gastar corrección (se perdió el plan en memoria y no sirve el guardado).
    async fn replanear(&self, p: &mut Produccion) -> Result<Option<Salida>, ErrorAlmacen> {
        if p.avanzar_a(Etapa::Planear).is_err() || !self.guardar(p).await? {
            return Ok(Some(Salida::Perdida));
        }
        Ok(None)
    }

    /// Monta el plan comprobado en la carpeta de salida, con el permiso de uso comprobado otra vez (041-R5).
    async fn montar(&self, p: &mut Produccion, ctx: &mut Contexto) -> Result<Option<Salida>, ErrorAlmacen> {
        let ms = match self.materiales_vigentes(p).await? {
            Ok(ms) => ms,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        if !self.plan_vigente(p, ctx, &ms).await? {
            return self.replanear(p).await;
        }
        let materiales = match self.para_montar(p, &ms).await? {
            Ok(m) => m,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        let Some((plan, numero)) = ctx.plan.as_ref() else {
            return self.replanear(p).await;
        };
        let (destino, relativa) = self.carpetas.destino(p.empresa(), p.id(), *numero).await;
        let video = match self
            .montador
            .montar(plan, p.formato(), &materiales, &destino)
            .await
        {
            Ok(v) => v,
            Err(e) => return Ok(Some(tras_error(p, &e))),
        };
        ctx.video = Some((video, relativa));
        self.avanzar(p, Etapa::Controlar).await
    }

    /// Controla el MP4 contra el plan y el formato (041-R8): si pasa, queda en revisión; si no, gasta una corrección.
    async fn controlar(
        &self,
        p: &mut Produccion,
        ctx: &mut Contexto,
    ) -> Result<Option<Salida>, ErrorAlmacen> {
        let ms = match self.materiales_vigentes(p).await? {
            Ok(ms) => ms,
            Err(motivo) => return Ok(Some(Salida::Fallo(motivo))),
        };
        if !self.plan_vigente(p, ctx, &ms).await? {
            return self.replanear(p).await;
        }
        let Some((plan, numero)) = ctx.plan.clone() else {
            return self.replanear(p).await;
        };
        let (video, relativa) = match ctx.video.clone() {
            Some(montado) => montado,
            None => {
                let (ruta, relativa) = self.carpetas.destino(p.empresa(), p.id(), numero).await;
                (VideoMontado { ruta }, relativa)
            }
        };
        let control = match self.montador.controlar(&video, &plan, p.formato()).await {
            Ok(c) => c,
            Err(e) => return Ok(Some(tras_error(p, &e))),
        };
        let pasa = control.problemas.is_empty();
        let guardado = PlanGuardado {
            titulo: plan.titulo().to_owned(),
            cortes: plan.cortes().to_vec(),
            con_subtitulos: plan.con_subtitulos(),
            resultado: if pasa { "control_ok" } else { "control_fallido" },
            problemas: control.problemas.clone(),
        };
        self.planes.guardar(p.empresa(), p.id(), &guardado).await?;
        if !pasa {
            ctx.plan = None;
            return self.corregir(p, ctx, control.problemas.join("; ")).await;
        }
        if p.enviar_a_revision(relativa).is_err() {
            return Ok(Some(Salida::Perdida));
        }
        let auditoria = super::procesador::del_sistema("enviar_a_revision");
        let ok = self
            .cola
            .guardar_avance(p, crate::ports::outbound::Arriendo::Soltar, Some(&auditoria))
            .await?;
        Ok(Some(if ok { Salida::Revision } else { Salida::Perdida }))
    }
}
