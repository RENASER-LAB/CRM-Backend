//! El trabajo de la cola de IA y sus estados: `en_cola → en_curso → terminado | fallido | espera_cupo → en_cola`, y
//! `cancelado`. Es la misma máquina que aplican las sentencias de `ia-outbound` (que lo hacen atómico en la base); aquí
//! está escrita una vez, sin hora ni base, para razonarla y para el doble en memoria de las pruebas (ARCH-05).

use crate::valores::{TareaIa, TrabajoId};
use kernel::EmpresaId;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Largo máximo de la clave de idempotencia (el CHECK de `ia_trabajos`).
pub const MAX_CLAVE: usize = 200;
/// Tamaño máximo de la entrada de un trabajo, en bytes: es el encargo, no los archivos.
pub const MAX_BYTES_ENTRADA: usize = 1_000_000;

/// Por qué un trabajo no es válido o no puede hacer lo que se le pide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorTrabajo {
    #[error("la clave del trabajo tiene que tener entre 1 y {MAX_CLAVE} caracteres")]
    ClaveInvalida,
    #[error("la entrada del trabajo está vacía o pasa de {MAX_BYTES_ENTRADA} bytes")]
    EntradaInvalida,
    /// El chatbot y los embeddings no van por la cola de trabajos largos.
    #[error("esa tarea no va por la cola de trabajos")]
    TareaNoEsDeCola,
    /// Todavía no le toca (espera su hora o su arriendo no venció) o ya terminó.
    #[error("el trabajo no está listo para tomarse")]
    NoEstaListo,
    /// El estado actual no permite ese cambio.
    #[error("un trabajo {desde} no puede pasar a {hacia}")]
    Transicion {
        desde: &'static str,
        hacia: &'static str,
    },
    /// Otro trabajador lo retomó: el intento con que se llega ya no es el vigente.
    #[error("otro trabajador retomó el trabajo")]
    IntentoAjeno,
}

/// En qué punto está un trabajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoTrabajo {
    EnCola,
    EnCurso,
    EsperaCupo,
    Terminado,
    Fallido,
    Cancelado,
}

impl EstadoTrabajo {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::EnCola => "en_cola",
            Self::EnCurso => "en_curso",
            Self::EsperaCupo => "espera_cupo",
            Self::Terminado => "terminado",
            Self::Fallido => "fallido",
            Self::Cancelado => "cancelado",
        }
    }

    /// Lee el texto de la base; `None` si no es uno de los seis estados.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "en_cola" => Some(Self::EnCola),
            "en_curso" => Some(Self::EnCurso),
            "espera_cupo" => Some(Self::EsperaCupo),
            "terminado" => Some(Self::Terminado),
            "fallido" => Some(Self::Fallido),
            "cancelado" => Some(Self::Cancelado),
            _ => None,
        }
    }

    /// ¿Ya no cambia más?
    pub const fn es_final(self) -> bool {
        matches!(self, Self::Terminado | Self::Fallido | Self::Cancelado)
    }
}

/// Por qué terminó mal un trabajo: los valores de `ia_ejecuciones.motivo_fallo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoFallo {
    SinSesion,
    SesionVencida,
    LimitePlan,
    ModeloNoDisponible,
    Tiempo,
    Otro,
}

impl MotivoFallo {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::SinSesion => "sin_sesion",
            Self::SesionVencida => "sesion_vencida",
            Self::LimitePlan => "limite_plan",
            Self::ModeloNoDisponible => "modelo_no_disponible",
            Self::Tiempo => "tiempo",
            Self::Otro => "otro",
        }
    }
}

/// Un trabajo para encolar, ya validado. `referencia` es el id del registro de quien pide (la publicación) y `clave` hace
/// idempotente el pedido: la misma clave en la misma empresa es el mismo trabajo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoTrabajo {
    tarea: TareaIa,
    referencia: Uuid,
    clave: String,
    entrada: String,
}

impl NuevoTrabajo {
    /// Valida lo que llega de otro módulo: la tarea tiene que ser de la cola, la clave de 1 a [`MAX_CLAVE`] caracteres y la
    /// entrada no vacía ni mayor que [`MAX_BYTES_ENTRADA`]. Que la entrada sea JSON lo comprueba la base al guardarla.
    pub fn validar(
        tarea: TareaIa,
        referencia: Uuid,
        clave: &str,
        entrada: &str,
    ) -> Result<Self, ErrorTrabajo> {
        if !tarea.es_de_cola() {
            return Err(ErrorTrabajo::TareaNoEsDeCola);
        }
        let largo = clave.chars().count();
        if clave.trim().is_empty() || largo > MAX_CLAVE {
            return Err(ErrorTrabajo::ClaveInvalida);
        }
        if entrada.trim().is_empty() || entrada.len() > MAX_BYTES_ENTRADA {
            return Err(ErrorTrabajo::EntradaInvalida);
        }
        Ok(Self {
            tarea,
            referencia,
            clave: clave.to_owned(),
            entrada: entrada.to_owned(),
        })
    }

    pub const fn tarea(&self) -> TareaIa {
        self.tarea
    }

    pub const fn referencia(&self) -> Uuid {
        self.referencia
    }

    pub fn clave(&self) -> &str {
        &self.clave
    }

    pub fn entrada(&self) -> &str {
        &self.entrada
    }
}

/// Lo que pasó al intentar tomar un trabajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toma {
    /// Quedó en curso, arrendado a quien lo tomó.
    Tomado,
    /// Estaba en curso, su arriendo venció y ya se había retomado demasiadas veces: pasó a fallido.
    Abandonado,
}

/// Los datos de un trabajo tal como están guardados.
#[derive(Debug, Clone)]
pub struct DatosTrabajo {
    pub id: TrabajoId,
    pub empresa: EmpresaId,
    pub nuevo: NuevoTrabajo,
    pub estado: EstadoTrabajo,
    pub intentos: i16,
    pub abandonos: i16,
    pub siguiente_intento_en: Option<OffsetDateTime>,
    pub arrendado_hasta: Option<OffsetDateTime>,
    pub resultado: Option<String>,
    pub motivo: Option<MotivoFallo>,
}

/// Un trabajo de la cola. `intentos` sube en cada toma y es el candado: solo quien lo tomó último puede terminarlo,
/// fallarlo o dejarlo esperando cupo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trabajo {
    id: TrabajoId,
    empresa: EmpresaId,
    nuevo: NuevoTrabajo,
    estado: EstadoTrabajo,
    intentos: i16,
    abandonos: i16,
    siguiente_intento_en: Option<OffsetDateTime>,
    arrendado_hasta: Option<OffsetDateTime>,
    resultado: Option<String>,
    motivo: Option<MotivoFallo>,
}

impl Trabajo {
    /// Un trabajo recién encolado: en cola, sin intentos.
    pub fn encolar(id: TrabajoId, empresa: EmpresaId, nuevo: NuevoTrabajo) -> Self {
        Self::cargar(DatosTrabajo {
            id,
            empresa,
            nuevo,
            estado: EstadoTrabajo::EnCola,
            intentos: 0,
            abandonos: 0,
            siguiente_intento_en: None,
            arrendado_hasta: None,
            resultado: None,
            motivo: None,
        })
    }

    /// Arma el trabajo con lo que está guardado (los datos ya se validaron al encolar).
    pub fn cargar(datos: DatosTrabajo) -> Self {
        Self {
            id: datos.id,
            empresa: datos.empresa,
            nuevo: datos.nuevo,
            estado: datos.estado,
            intentos: datos.intentos,
            abandonos: datos.abandonos,
            siguiente_intento_en: datos.siguiente_intento_en,
            arrendado_hasta: datos.arrendado_hasta,
            resultado: datos.resultado,
            motivo: datos.motivo,
        }
    }

    pub const fn id(&self) -> TrabajoId {
        self.id
    }

    pub const fn empresa(&self) -> EmpresaId {
        self.empresa
    }

    pub const fn nuevo(&self) -> &NuevoTrabajo {
        &self.nuevo
    }

    pub const fn estado(&self) -> EstadoTrabajo {
        self.estado
    }

    pub const fn intentos(&self) -> i16 {
        self.intentos
    }

    pub const fn abandonos(&self) -> i16 {
        self.abandonos
    }

    pub const fn siguiente_intento_en(&self) -> Option<OffsetDateTime> {
        self.siguiente_intento_en
    }

    pub const fn arrendado_hasta(&self) -> Option<OffsetDateTime> {
        self.arrendado_hasta
    }

    pub fn resultado(&self) -> Option<&str> {
        self.resultado.as_deref()
    }

    pub const fn motivo(&self) -> Option<MotivoFallo> {
        self.motivo
    }

    /// ¿Se puede tomar ahora? En cola, siempre; esperando cupo, cuando su hora pasó; en curso, solo si su arriendo venció
    /// (quien lo tomó se cayó). Los finales, nunca.
    pub fn esta_listo(&self, ahora: OffsetDateTime) -> bool {
        match self.estado {
            EstadoTrabajo::EnCola => true,
            EstadoTrabajo::EsperaCupo => self.siguiente_intento_en.is_none_or(|hora| hora <= ahora),
            EstadoTrabajo::EnCurso => self.arrendado_hasta.is_none_or(|hasta| hasta <= ahora),
            _ => false,
        }
    }

    /// Lo toma un trabajador: queda en curso, sube `intentos` y se arrienda hasta `ahora + arriendo`. Si estaba en curso
    /// con el arriendo vencido (se cayó quien lo tenía) cuenta un abandono; si ya van `tope_abandonos`, no se retoma:
    /// pasa a fallido con motivo «otro». Pareja de la sentencia `SQL_TOMAR` de `ia-outbound`.
    pub fn tomar(
        &mut self,
        ahora: OffsetDateTime,
        arriendo: Duration,
        tope_abandonos: i16,
    ) -> Result<Toma, ErrorTrabajo> {
        if !self.esta_listo(ahora) {
            return Err(ErrorTrabajo::NoEstaListo);
        }
        let abandonado = self.estado == EstadoTrabajo::EnCurso;
        if abandonado && self.abandonos >= tope_abandonos {
            self.cerrar(EstadoTrabajo::Fallido);
            self.motivo = Some(MotivoFallo::Otro);
            return Ok(Toma::Abandonado);
        }
        if abandonado {
            self.abandonos += 1;
        }
        self.estado = EstadoTrabajo::EnCurso;
        self.intentos += 1;
        self.arrendado_hasta = Some(ahora + arriendo);
        self.siguiente_intento_en = None;
        Ok(Toma::Tomado)
    }

    /// Termina bien con su resultado (JSON en texto). Solo quien lo tiene en curso con ese `intento`.
    pub fn terminar(&mut self, intento: i16, resultado: String) -> Result<(), ErrorTrabajo> {
        self.exigir_en_curso(intento, EstadoTrabajo::Terminado)?;
        self.cerrar(EstadoTrabajo::Terminado);
        self.resultado = Some(resultado);
        Ok(())
    }

    /// Termina mal con su motivo. Solo quien lo tiene en curso con ese `intento`.
    pub fn fallar(&mut self, intento: i16, motivo: MotivoFallo) -> Result<(), ErrorTrabajo> {
        self.exigir_en_curso(intento, EstadoTrabajo::Fallido)?;
        self.cerrar(EstadoTrabajo::Fallido);
        self.motivo = Some(motivo);
        Ok(())
    }

    /// Se acabó el cupo: espera hasta `hasta` y entonces vuelve a estar listo. Solo quien lo tiene en curso con ese
    /// `intento`.
    pub fn esperar_cupo(&mut self, intento: i16, hasta: OffsetDateTime) -> Result<(), ErrorTrabajo> {
        self.exigir_en_curso(intento, EstadoTrabajo::EsperaCupo)?;
        self.estado = EstadoTrabajo::EsperaCupo;
        self.siguiente_intento_en = Some(hasta);
        self.arrendado_hasta = None;
        Ok(())
    }

    /// Lo cancela una persona o el sistema. Vale mientras no haya terminado; si estaba en curso, quien lo tenía ya no puede
    /// registrar su resultado (el estado dejó de coincidir).
    pub fn cancelar(&mut self) -> Result<(), ErrorTrabajo> {
        if self.estado.es_final() {
            return Err(self.transicion(EstadoTrabajo::Cancelado));
        }
        self.cerrar(EstadoTrabajo::Cancelado);
        Ok(())
    }

    /// Comprueba que está en curso y que `intento` es el vigente, antes de pasar a `hacia`.
    fn exigir_en_curso(&self, intento: i16, hacia: EstadoTrabajo) -> Result<(), ErrorTrabajo> {
        if self.estado != EstadoTrabajo::EnCurso {
            return Err(self.transicion(hacia));
        }
        if self.intentos != intento {
            return Err(ErrorTrabajo::IntentoAjeno);
        }
        Ok(())
    }

    /// Pasa a un estado final y suelta el arriendo.
    fn cerrar(&mut self, estado: EstadoTrabajo) {
        self.estado = estado;
        self.arrendado_hasta = None;
        self.siguiente_intento_en = None;
    }

    /// El error de una transición que el estado actual no permite.
    fn transicion(&self, hacia: EstadoTrabajo) -> ErrorTrabajo {
        ErrorTrabajo::Transicion {
            desde: self.estado.como_texto(),
            hacia: hacia.como_texto(),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const AHORA: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;
    const ARRIENDO: Duration = Duration::from_secs(600);

    fn en(segundos: i64) -> OffsetDateTime {
        AHORA + time::Duration::seconds(segundos)
    }

    fn trabajo() -> Trabajo {
        let nuevo = NuevoTrabajo::validar(
            TareaIa::Texto,
            Uuid::from_u128(9),
            "pub-1",
            "{\"formato\":\"carrusel\"}",
        )
        .unwrap();
        Trabajo::encolar(
            TrabajoId::desde(Uuid::from_u128(1)),
            EmpresaId::desde(Uuid::from_u128(2)),
            nuevo,
        )
    }

    #[test]
    fn un_pedido_valido_se_acepta_y_los_invalidos_dicen_por_que() {
        let ok = |t, c: &str, e: &str| NuevoTrabajo::validar(t, Uuid::nil(), c, e);
        assert!(ok(TareaIa::Imagen, "a", "{}").is_ok());
        assert_eq!(
            ok(TareaIa::Chatbot, "a", "{}"),
            Err(ErrorTrabajo::TareaNoEsDeCola)
        );
        assert_eq!(
            ok(TareaIa::Embeddings, "a", "{}"),
            Err(ErrorTrabajo::TareaNoEsDeCola)
        );
        assert_eq!(ok(TareaIa::Texto, "", "{}"), Err(ErrorTrabajo::ClaveInvalida));
        assert_eq!(ok(TareaIa::Texto, "   ", "{}"), Err(ErrorTrabajo::ClaveInvalida));
        assert_eq!(
            ok(TareaIa::Texto, &"c".repeat(MAX_CLAVE + 1), "{}"),
            Err(ErrorTrabajo::ClaveInvalida)
        );
        assert!(ok(TareaIa::Texto, &"c".repeat(MAX_CLAVE), "{}").is_ok());
        assert_eq!(ok(TareaIa::Texto, "a", " "), Err(ErrorTrabajo::EntradaInvalida));
        assert_eq!(
            ok(TareaIa::Texto, "a", &"x".repeat(MAX_BYTES_ENTRADA + 1)),
            Err(ErrorTrabajo::EntradaInvalida)
        );
    }

    #[test]
    fn tomar_lo_pone_en_curso_sube_el_intento_y_lo_arrienda() {
        let mut t = trabajo();
        assert_eq!(t.tomar(AHORA, ARRIENDO, 3), Ok(Toma::Tomado));
        assert_eq!(t.estado(), EstadoTrabajo::EnCurso);
        assert_eq!(t.intentos(), 1);
        assert_eq!(t.arrendado_hasta(), Some(en(600)));
        // Mientras el arriendo no venza, nadie más lo toma.
        assert_eq!(t.tomar(en(599), ARRIENDO, 3), Err(ErrorTrabajo::NoEstaListo));
        assert_eq!(t.intentos(), 1);
    }

    #[test]
    fn un_arriendo_vencido_se_retoma_con_otro_intento_hasta_el_tope_y_luego_falla() {
        let mut t = trabajo();
        t.tomar(AHORA, ARRIENDO, 2).unwrap();
        assert_eq!(t.tomar(en(600), ARRIENDO, 2), Ok(Toma::Tomado));
        assert_eq!((t.intentos(), t.abandonos()), (2, 1));
        assert_eq!(t.tomar(en(1200), ARRIENDO, 2), Ok(Toma::Tomado));
        assert_eq!((t.intentos(), t.abandonos()), (3, 2));
        // Se cayó dos veces: la tercera vez que venza, no se retoma.
        assert_eq!(t.tomar(en(1800), ARRIENDO, 2), Ok(Toma::Abandonado));
        assert_eq!(t.estado(), EstadoTrabajo::Fallido);
        assert_eq!(t.motivo(), Some(MotivoFallo::Otro));
        assert!(!t.esta_listo(en(9999)));
    }

    #[test]
    fn solo_quien_lo_tomo_ultimo_puede_terminarlo() {
        let mut t = trabajo();
        t.tomar(AHORA, ARRIENDO, 3).unwrap();
        t.tomar(en(600), ARRIENDO, 3).unwrap(); // lo retoma otro: intento 2
        assert_eq!(t.terminar(1, "{}".into()), Err(ErrorTrabajo::IntentoAjeno));
        assert_eq!(t.fallar(1, MotivoFallo::Otro), Err(ErrorTrabajo::IntentoAjeno));
        assert_eq!(t.esperar_cupo(1, en(5)), Err(ErrorTrabajo::IntentoAjeno));
        assert_eq!(t.estado(), EstadoTrabajo::EnCurso);
        t.terminar(2, "{\"ok\":true}".into()).unwrap();
        assert_eq!(t.estado(), EstadoTrabajo::Terminado);
        assert_eq!(t.resultado(), Some("{\"ok\":true}"));
        assert_eq!(t.arrendado_hasta(), None);
    }

    #[test]
    fn terminar_fallar_o_esperar_sin_haberlo_tomado_no_se_puede() {
        let mut t = trabajo();
        assert!(matches!(
            t.terminar(0, "{}".into()),
            Err(ErrorTrabajo::Transicion { .. })
        ));
        assert!(matches!(
            t.fallar(0, MotivoFallo::Tiempo),
            Err(ErrorTrabajo::Transicion { .. })
        ));
        assert!(matches!(
            t.esperar_cupo(0, en(1)),
            Err(ErrorTrabajo::Transicion { .. })
        ));
        assert_eq!(t.estado(), EstadoTrabajo::EnCola);
    }

    #[test]
    fn fallar_guarda_el_motivo_y_un_final_no_cambia() {
        let mut t = trabajo();
        t.tomar(AHORA, ARRIENDO, 3).unwrap();
        t.fallar(1, MotivoFallo::SesionVencida).unwrap();
        assert_eq!(t.motivo(), Some(MotivoFallo::SesionVencida));
        assert!(t.terminar(1, "{}".into()).is_err());
        assert!(t.cancelar().is_err());
        assert_eq!(t.tomar(en(5000), ARRIENDO, 3), Err(ErrorTrabajo::NoEstaListo));
        assert_eq!(t.estado(), EstadoTrabajo::Fallido);
    }

    #[test]
    fn esperar_cupo_no_esta_listo_hasta_su_hora_y_entonces_vuelve_a_tomarse() {
        let mut t = trabajo();
        t.tomar(AHORA, ARRIENDO, 3).unwrap();
        t.esperar_cupo(1, en(3600)).unwrap();
        assert_eq!(t.estado(), EstadoTrabajo::EsperaCupo);
        assert_eq!(t.arrendado_hasta(), None);
        assert!(!t.esta_listo(en(3599)));
        assert_eq!(t.tomar(en(3599), ARRIENDO, 3), Err(ErrorTrabajo::NoEstaListo));
        assert!(t.esta_listo(en(3600)));
        assert_eq!(t.tomar(en(3600), ARRIENDO, 3), Ok(Toma::Tomado));
        // Esperar cupo no es un abandono: no cuenta contra el tope.
        assert_eq!((t.intentos(), t.abandonos()), (2, 0));
        assert_eq!(t.siguiente_intento_en(), None);
    }

    #[test]
    fn cancelar_vale_hasta_que_termina_y_corta_a_quien_lo_tenia_en_curso() {
        let mut t = trabajo();
        t.tomar(AHORA, ARRIENDO, 3).unwrap();
        t.cancelar().unwrap();
        assert_eq!(t.estado(), EstadoTrabajo::Cancelado);
        // Quien lo tenía ya no puede registrar nada.
        assert!(t.terminar(1, "{}".into()).is_err());
        assert!(!t.esta_listo(en(9999)));
    }

    #[test]
    fn el_texto_de_cada_estado_va_y_vuelve() {
        for e in [
            EstadoTrabajo::EnCola,
            EstadoTrabajo::EnCurso,
            EstadoTrabajo::EsperaCupo,
            EstadoTrabajo::Terminado,
            EstadoTrabajo::Fallido,
            EstadoTrabajo::Cancelado,
        ] {
            assert_eq!(EstadoTrabajo::desde_texto(e.como_texto()), Some(e));
        }
        assert_eq!(EstadoTrabajo::desde_texto("pendiente"), None);
    }
}
