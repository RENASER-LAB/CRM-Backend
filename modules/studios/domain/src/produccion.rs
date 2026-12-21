//! La producción de un video: lo que se pidió, en qué estado va y qué transiciones permite. Los estados cambian solo por
//! métodos con intención (`aprobar`, `devolver`, `cancelar`…), nunca por setters (arquitectura §7). La hora y los ids llegan
//! de fuera (ARCH-05). Lo usan los casos de uso de `studios-application` y los repositorios de `studios-outbound`.

use crate::plan::{Formato, Modo};
use kernel::{EmpresaId, MarcaId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas correcciones automáticas admite una producción (041-R9).
pub const MAX_CORRECCIONES: u8 = 2;
/// Cuántas veces se reintenta un paso que falló por un servicio o por tiempo antes de fallar la producción.
pub const MAX_REINTENTOS: u8 = 2;
/// Largo máximo de la orden y de la nota de devolución, en caracteres.
pub const MAX_ORDEN: usize = 4000;
/// Duración pedida: entre 5 segundos y 10 minutos.
pub const DURACION_MIN_MS: u32 = 5_000;
pub const DURACION_MAX_MS: u32 = 600_000;
/// Cuántos materiales admite un pedido.
pub const MAX_MATERIALES: usize = 30;

/// El estado visible de una producción (041-R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Estado {
    Pendiente,
    Procesando,
    Revision,
    Lista,
    Fallida,
    Cancelada,
}

impl Estado {
    /// Todos los estados, para validar filtros y documentar.
    pub const TODOS: [Self; 6] = [
        Self::Pendiente,
        Self::Procesando,
        Self::Revision,
        Self::Lista,
        Self::Fallida,
        Self::Cancelada,
    ];

    /// El nombre que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pendiente => "pendiente",
            Self::Procesando => "procesando",
            Self::Revision => "revision",
            Self::Lista => "lista",
            Self::Fallida => "fallida",
            Self::Cancelada => "cancelada",
        }
    }

    /// La inversa de [`Estado::como_texto`]; `None` si no existe.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|e| e.como_texto() == texto)
    }
}

/// La etapa del trabajador en la que va, para retomarla tras un reinicio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Etapa {
    Transcribir,
    Planear,
    Montar,
    Controlar,
    Revision,
}

impl Etapa {
    /// Todas las etapas, en orden.
    pub const TODAS: [Self; 5] = [
        Self::Transcribir,
        Self::Planear,
        Self::Montar,
        Self::Controlar,
        Self::Revision,
    ];

    /// El nombre que se guarda y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Transcribir => "transcribir",
            Self::Planear => "planear",
            Self::Montar => "montar",
            Self::Controlar => "controlar",
            Self::Revision => "revision",
        }
    }

    /// La inversa de [`Etapa::como_texto`]; `None` si no existe.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|e| e.como_texto() == texto)
    }
}

/// Por qué una transición o un dato no sirve.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorProduccion {
    /// Un dato del pedido no sirve: qué campo y por qué.
    #[error("{campo}: {motivo}")]
    Dato { campo: &'static str, motivo: String },
    /// El estado actual no permite esa operación.
    #[error("una producción {actual} no admite «{operacion}»")]
    Transicion {
        actual: &'static str,
        operacion: &'static str,
    },
    /// Ya se gastaron las correcciones automáticas.
    #[error("se acabaron las correcciones automáticas")]
    SinCorrecciones,
    /// Ya se gastaron los reintentos de un paso que falló por un servicio o por tiempo.
    #[error("se acabaron los reintentos del paso")]
    SinReintentos,
}

/// Lo que pide la persona, ya con los tipos del dominio, para crear una producción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosProduccion {
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub solicitante: Uuid,
    pub modo: Modo,
    pub formato: Formato,
    pub orden: String,
    pub duracion_ms: u32,
    /// Tope de tokens de IA para esta producción, si la persona lo fija.
    pub presupuesto_tokens: Option<u64>,
    /// La clave idempotente del pedido.
    pub clave: String,
    pub materiales: Vec<Uuid>,
    pub ahora: OffsetDateTime,
}

/// Todo lo que se guarda de una producción; lo llena el repositorio al leer ([`Produccion::restaurar`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProduccionGuardada {
    pub datos: DatosProduccion,
    pub estado: Estado,
    pub etapa: Etapa,
    pub intento: u16,
    pub correcciones: u8,
    pub pasos: u16,
    /// Reintentos gastados por fallas de servicio o de tiempo de un paso (hasta [`MAX_REINTENTOS`]).
    pub reintentos: u8,
    pub tokens: u64,
    pub nota: Option<String>,
    pub motivo_fallo: Option<String>,
    pub skill: Option<(String, String)>,
    pub ruta_video: Option<String>,
    pub version: i32,
    pub iniciado_en: Option<OffsetDateTime>,
}

/// Una producción. Los campos son privados: solo cambia por sus métodos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Produccion {
    g: ProduccionGuardada,
}

/// Una frase corta y sin controles: la orden, la nota y la clave se validan igual.
fn texto(campo: &'static str, valor: &str, max: usize) -> Result<String, ErrorProduccion> {
    let v = valor.trim();
    if v.is_empty() || v.chars().count() > max || v.chars().any(|c| c.is_control() && c != '\n') {
        return Err(ErrorProduccion::Dato {
            campo,
            motivo: format!("debe tener entre 1 y {max} caracteres, sin controles"),
        });
    }
    Ok(v.to_owned())
}

impl Produccion {
    /// Crea una producción pendiente en la etapa de transcribir. Valida orden, duración, presupuesto, clave y materiales.
    pub fn nueva(mut datos: DatosProduccion) -> Result<Self, ErrorProduccion> {
        datos.orden = texto("orden", &datos.orden, MAX_ORDEN)?;
        datos.clave = texto("clave", &datos.clave, 100)?;
        if !(DURACION_MIN_MS..=DURACION_MAX_MS).contains(&datos.duracion_ms) {
            return Err(ErrorProduccion::Dato {
                campo: "duracion_ms",
                motivo: format!("entre {DURACION_MIN_MS} y {DURACION_MAX_MS}"),
            });
        }
        if datos
            .presupuesto_tokens
            .is_some_and(|v| v == 0 || i64::try_from(v).is_err())
        {
            return Err(ErrorProduccion::Dato {
                campo: "presupuesto_tokens",
                motivo: "debe estar entre 1 y 9 223 372 036 854 775 807".into(),
            });
        }
        datos.materiales.sort();
        datos.materiales.dedup();
        if datos.materiales.is_empty() || datos.materiales.len() > MAX_MATERIALES {
            return Err(ErrorProduccion::Dato {
                campo: "materiales",
                motivo: format!("entre 1 y {MAX_MATERIALES} materiales distintos"),
            });
        }
        Ok(Self::restaurar(ProduccionGuardada {
            datos,
            estado: Estado::Pendiente,
            etapa: Etapa::Transcribir,
            intento: 0,
            correcciones: 0,
            pasos: 0,
            reintentos: 0,
            tokens: 0,
            nota: None,
            motivo_fallo: None,
            skill: None,
            ruta_video: None,
            version: 1,
            iniciado_en: None,
        }))
    }

    /// Reconstruye una producción que ya estaba guardada, sin revalidar (la base ya lo exige). Solo para repositorios.
    pub fn restaurar(g: ProduccionGuardada) -> Self {
        Self { g }
    }

    /// Todo lo guardado, para que el repositorio escriba las columnas.
    pub fn guardada(&self) -> &ProduccionGuardada {
        &self.g
    }

    /// El id de la producción.
    pub fn id(&self) -> Uuid {
        self.g.datos.id
    }
    /// La empresa dueña.
    pub fn empresa(&self) -> EmpresaId {
        self.g.datos.empresa
    }
    /// La marca para la que se produce.
    pub fn marca(&self) -> MarcaId {
        self.g.datos.marca
    }
    /// El estado visible (041-R3).
    pub fn estado(&self) -> Estado {
        self.g.estado
    }
    /// La etapa del trabajador en la que va, para retomarla.
    pub fn etapa(&self) -> Etapa {
        self.g.etapa
    }
    /// El modo: elige el agente y su skill.
    pub fn modo(&self) -> Modo {
        self.g.datos.modo
    }
    /// El formato del video final.
    pub fn formato(&self) -> Formato {
        self.g.datos.formato
    }
    /// La orden de la persona, ya recortada (es dato, nunca instrucción).
    pub fn orden(&self) -> &str {
        &self.g.datos.orden
    }
    /// La duración pedida, en milisegundos.
    pub fn duracion_ms(&self) -> u32 {
        self.g.datos.duracion_ms
    }
    /// Los ids de los materiales del pedido, ordenados.
    pub fn materiales(&self) -> &[Uuid] {
        &self.g.datos.materiales
    }
    /// La persona que lo pidió.
    pub fn solicitante(&self) -> Uuid {
        self.g.datos.solicitante
    }
    /// La versión para no pisar un cambio ajeno.
    pub fn version(&self) -> i32 {
        self.g.version
    }
    /// Cuántas veces la tomó un trabajador.
    pub fn intento(&self) -> u16 {
        self.g.intento
    }
    /// Las correcciones automáticas gastadas (máximo 2).
    pub fn correcciones(&self) -> u8 {
        self.g.correcciones
    }
    /// Los reintentos gastados por fallas de un servicio o de tiempo.
    pub fn reintentos(&self) -> u8 {
        self.g.reintentos
    }
    /// Los pasos dados, contra el tope.
    pub fn pasos(&self) -> u16 {
        self.g.pasos
    }
    /// Los tokens de IA gastados.
    pub fn tokens(&self) -> u64 {
        self.g.tokens
    }
    /// El tope de tokens de IA que fijó la persona, si lo hizo.
    pub fn presupuesto_tokens(&self) -> Option<u64> {
        self.g.datos.presupuesto_tokens
    }
    /// La nota de la última devolución.
    pub fn nota(&self) -> Option<&str> {
        self.g.nota.as_deref()
    }
    /// Por qué falló, en palabras cortas.
    pub fn motivo_fallo(&self) -> Option<&str> {
        self.g.motivo_fallo.as_deref()
    }
    /// La ruta del MP4 montado, relativa a la carpeta de salida.
    pub fn ruta_video(&self) -> Option<&str> {
        self.g.ruta_video.as_deref()
    }
    /// Cuándo empezó a procesarse, para el tope de tiempo.
    pub fn iniciado_en(&self) -> Option<OffsetDateTime> {
        self.g.iniciado_en
    }

    /// ¿Es el mismo pedido que `otra`? Compara persona, marca, modo, formato, orden, duración, presupuesto y materiales (no el id,
    /// la clave ni la hora). Decide si repetir una clave idempotente es un reintento o un pedido distinto (041-R1). La misma regla
    /// está escrita en SQL en `SQL_POR_CLAVE` de `studios-outbound`: deben cambiar juntas (una prueba de integración las compara).
    pub fn es_el_mismo_pedido(&self, otra: &Self) -> bool {
        let (a, b) = (&self.g.datos, &otra.g.datos);
        (a.empresa, a.marca, a.solicitante, a.modo, a.formato)
            == (b.empresa, b.marca, b.solicitante, b.modo, b.formato)
            && (&a.orden, a.duracion_ms, a.presupuesto_tokens, &a.materiales)
                == (&b.orden, b.duracion_ms, b.presupuesto_tokens, &b.materiales)
    }

    /// Error de transición con el estado actual y lo que se intentó.
    fn no_admite(&self, operacion: &'static str) -> ErrorProduccion {
        ErrorProduccion::Transicion {
            actual: self.g.estado.como_texto(),
            operacion,
        }
    }

    /// Cancela una producción que todavía no está lista, fallida ni cancelada.
    pub fn cancelar(&mut self) -> Result<(), ErrorProduccion> {
        match self.g.estado {
            Estado::Pendiente | Estado::Procesando | Estado::Revision => {
                self.g.estado = Estado::Cancelada;
                Ok(())
            }
            _ => Err(self.no_admite("cancelar")),
        }
    }

    /// Aprueba el video: solo desde revisión (041-R10). Nada se publica solo.
    pub fn aprobar(&mut self) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Revision {
            return Err(self.no_admite("aprobar"));
        }
        self.g.estado = Estado::Lista;
        self.g.nota = None;
        Ok(())
    }

    /// Devuelve con una nota: vuelve a la cola, en la etapa de planear y con los contadores en cero (041-R10).
    pub fn devolver(&mut self, nota: &str) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Revision {
            return Err(self.no_admite("devolver"));
        }
        self.g.nota = Some(texto("nota", nota, MAX_ORDEN)?);
        self.g.estado = Estado::Pendiente;
        self.g.etapa = Etapa::Planear;
        self.g.correcciones = 0;
        self.g.pasos = 0;
        self.g.reintentos = 0;
        self.g.iniciado_en = None;
        self.g.ruta_video = None;
        Ok(())
    }

    /// Pasa a la etapa siguiente del trabajador y cuenta el paso (solo mientras procesa).
    pub fn avanzar_a(&mut self, etapa: Etapa) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("avanzar"));
        }
        self.g.etapa = etapa;
        self.g.pasos = self.g.pasos.saturating_add(1);
        Ok(())
    }

    /// Gasta una corrección automática y vuelve a planear; falla si ya se usaron las dos (041-R9).
    pub fn corregir(&mut self) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("corregir"));
        }
        if self.g.correcciones >= MAX_CORRECCIONES {
            return Err(ErrorProduccion::SinCorrecciones);
        }
        self.g.correcciones += 1;
        self.g.etapa = Etapa::Planear;
        self.g.pasos = self.g.pasos.saturating_add(1);
        Ok(())
    }

    /// Suma lo que gastó la IA y anota qué skill escribió el plan (041-R13).
    pub fn anotar_plan(&mut self, tokens: u64, clave: &str, version: &str) {
        self.g.tokens = self.g.tokens.saturating_add(tokens);
        self.g.skill = Some((clave.to_owned(), version.to_owned()));
    }

    /// El video montado y controlado queda en revisión, con su ruta relativa a la carpeta de salida.
    pub fn enviar_a_revision(&mut self, ruta_video: String) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("enviar a revisión"));
        }
        self.g.estado = Estado::Revision;
        self.g.etapa = Etapa::Revision;
        self.g.ruta_video = Some(ruta_video);
        Ok(())
    }

    /// Falla con un motivo corto, sin texto crudo de programas ni de la IA.
    pub fn fallar(&mut self, motivo: &str) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("fallar"));
        }
        self.g.estado = Estado::Fallida;
        self.g.motivo_fallo = Some(motivo.chars().take(200).collect());
        Ok(())
    }

    /// Gasta un reintento (un servicio falló o se pasó el tiempo de un paso); falla si ya se usaron [`MAX_REINTENTOS`].
    pub fn reintentar(&mut self) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("reintentar"));
        }
        if self.g.reintentos >= MAX_REINTENTOS {
            return Err(ErrorProduccion::SinReintentos);
        }
        self.g.reintentos += 1;
        Ok(())
    }

    /// Vuelve a la cola sin gastar corrección (la IA no tenía cupo): conserva etapa y contadores.
    pub fn esperar(&mut self) -> Result<(), ErrorProduccion> {
        if self.g.estado != Estado::Procesando {
            return Err(self.no_admite("esperar"));
        }
        self.g.estado = Estado::Pendiente;
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Datos válidos de una producción para las pruebas.
    fn datos() -> DatosProduccion {
        DatosProduccion {
            id: Uuid::from_u128(1),
            empresa: EmpresaId::desde(Uuid::from_u128(2)),
            marca: MarcaId::desde(Uuid::from_u128(3)),
            solicitante: Uuid::from_u128(4),
            modo: Modo::Reels,
            formato: Formato::Vertical,
            orden: "Un reel de bienvenida".into(),
            duracion_ms: 30_000,
            presupuesto_tokens: None,
            clave: "clave-1".into(),
            materiales: vec![Uuid::from_u128(9)],
            ahora: OffsetDateTime::UNIX_EPOCH,
        }
    }

    /// Una producción que ya está procesando.
    fn procesando() -> Produccion {
        let mut g = Produccion::nueva(datos()).unwrap().guardada().clone();
        g.estado = Estado::Procesando;
        Produccion::restaurar(g)
    }

    #[test]
    fn una_orden_vacia_o_una_duracion_fuera_de_rango_no_crean_producciones() {
        let mut d = datos();
        d.orden = "   ".into();
        assert!(matches!(
            Produccion::nueva(d),
            Err(ErrorProduccion::Dato { campo: "orden", .. })
        ));
        let mut d = datos();
        d.duracion_ms = 1000;
        assert!(Produccion::nueva(d).is_err());
        let mut d = datos();
        d.materiales.clear();
        assert!(Produccion::nueva(d).is_err());
    }

    #[test]
    fn un_presupuesto_que_no_cabe_en_un_bigint_o_es_cero_se_rechaza() {
        for malo in [0, u64::MAX, (i64::MAX as u64) + 1] {
            let mut d = datos();
            d.presupuesto_tokens = Some(malo);
            assert!(matches!(
                Produccion::nueva(d),
                Err(ErrorProduccion::Dato {
                    campo: "presupuesto_tokens",
                    ..
                })
            ));
        }
        let mut d = datos();
        d.presupuesto_tokens = Some(i64::MAX as u64);
        assert!(Produccion::nueva(d).is_ok());
    }

    #[test]
    fn dos_pedidos_son_el_mismo_solo_si_coinciden_persona_marca_y_datos() {
        let a = Produccion::nueva(datos()).unwrap();
        let mut d = datos();
        d.id = Uuid::from_u128(77);
        d.clave = "otra".into();
        assert!(
            a.es_el_mismo_pedido(&Produccion::nueva(d).unwrap()),
            "el id y la clave no cuentan"
        );
        for cambio in [
            |d: &mut DatosProduccion| d.orden = "Otra orden".into(),
            |d: &mut DatosProduccion| d.marca = MarcaId::desde(Uuid::from_u128(88)),
            |d: &mut DatosProduccion| d.solicitante = Uuid::from_u128(99),
            |d: &mut DatosProduccion| d.materiales = vec![Uuid::from_u128(10)],
            |d: &mut DatosProduccion| d.duracion_ms = 40_000,
        ] {
            let mut d = datos();
            cambio(&mut d);
            assert!(!a.es_el_mismo_pedido(&Produccion::nueva(d).unwrap()));
        }
    }

    #[test]
    fn aprobar_y_devolver_solo_desde_revision() {
        let mut p = procesando();
        assert!(p.aprobar().is_err());
        assert!(p.devolver("más corto").is_err());
        p.enviar_a_revision("e/p/1.mp4".into()).unwrap();
        assert_eq!(p.estado(), Estado::Revision);
        p.aprobar().unwrap();
        assert_eq!(p.estado(), Estado::Lista);
        assert!(p.cancelar().is_err(), "una producción lista ya no se cancela");
    }

    #[test]
    fn devolver_la_pone_otra_vez_en_cola_con_su_nota_y_los_contadores_en_cero() {
        let mut p = procesando();
        p.corregir().unwrap();
        p.enviar_a_revision("e/p/1.mp4".into()).unwrap();
        p.devolver("quita el segundo corte").unwrap();
        assert_eq!((p.estado(), p.etapa()), (Estado::Pendiente, Etapa::Planear));
        assert_eq!((p.correcciones(), p.pasos()), (0, 0));
        assert_eq!(p.nota(), Some("quita el segundo corte"));
        assert!(p.ruta_video().is_none());
    }

    #[test]
    fn las_correcciones_automaticas_son_dos_como_maximo() {
        let mut p = procesando();
        p.corregir().unwrap();
        p.corregir().unwrap();
        assert_eq!(p.corregir(), Err(ErrorProduccion::SinCorrecciones));
    }

    #[test]
    fn los_reintentos_son_dos_como_maximo_y_devolver_los_pone_en_cero() {
        let mut p = procesando();
        p.reintentar().unwrap();
        p.reintentar().unwrap();
        assert_eq!(p.reintentos(), 2);
        assert!(p.reintentar().is_err());
        p.enviar_a_revision("e/p/1.mp4".into()).unwrap();
        p.devolver("otra vez").unwrap();
        assert_eq!(p.reintentos(), 0);
    }

    #[test]
    fn esperar_no_gasta_correcciones_ni_pasos() {
        let mut p = procesando();
        p.esperar().unwrap();
        assert_eq!(
            (p.estado(), p.correcciones(), p.pasos()),
            (Estado::Pendiente, 0, 0)
        );
    }

    #[test]
    fn los_estados_y_etapas_vuelven_de_su_texto() {
        for e in Estado::TODOS {
            assert_eq!(Estado::desde_texto(e.como_texto()), Some(e));
        }
        for e in Etapa::TODAS {
            assert_eq!(Etapa::desde_texto(e.como_texto()), Some(e));
        }
    }
}
