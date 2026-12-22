//! La inscripción: su estado (registrada → confirmada, y cancelada desde cualquiera de las dos si la persona no llegó),
//! los acompañantes, el check-in en la puerta y el grupo de WhatsApp. Porta `resultadoCheckin`, `marcarLlegada`, `deshacerLlegada` y `porAgregarAlGrupo` de `pagos/reglas.ts`. No
//! conoce a `ventas`: si la persona debe algo llega como [`Deuda`]. La hora entra como dato (ARCH-05).

use crate::{codigo::CodigoEntrada, error::ErrorEventos};
use time::OffsetDateTime;

/// En qué paso va una inscripción. Solo avanza por [`Inscripcion::confirmar`], [`Inscripcion::cancelar`] y
/// [`Inscripcion::cancelar_por_pedido`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoInscripcion {
    Registrada,
    Confirmada,
    Cancelada,
}

impl EstadoInscripcion {
    /// El texto estable que se guarda en la base (`registrada`, `confirmada`, `cancelada`).
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Registrada => "registrada",
            Self::Confirmada => "confirmada",
            Self::Cancelada => "cancelada",
        }
    }

    /// Lee un estado por su texto exacto; otra cosa es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorEventos> {
        [Self::Registrada, Self::Confirmada, Self::Cancelada]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorEventos::dato("estado", "debe ser registrada, confirmada o cancelada"))
    }
}

/// Cuántos vienen con la persona (entran con la misma entrada): 0 o más, como la columna `smallint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Acompanantes(u16);

impl Acompanantes {
    /// Un número negativo no se construye.
    pub fn nuevo(cuantos: i16) -> Result<Self, ErrorEventos> {
        u16::try_from(cuantos)
            .map(Self)
            .map_err(|_| ErrorEventos::dato("acompanantes", "no puede ser negativo"))
    }

    /// Los acompañantes como número (para guardarlos).
    pub const fn cuantos(self) -> u16 {
        self.0
    }

    /// Los cupos que ocupa la entrada: la persona más sus acompañantes.
    pub const fn personas(self) -> u32 {
        1 + self.0 as u32
    }
}

/// Si la persona debe dinero de su inscripción. Lo calcula `ventas` (saldo > 0); aquí es solo un dato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deuda {
    Saldada,
    Pendiente,
}

/// Qué pasa en la puerta al leer una entrada: pasa, debe (pasa y se le cobra ahí) o ya ingresó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoCheckin {
    Pasa,
    Debe,
    YaIngreso,
}

impl ResultadoCheckin {
    /// El texto estable que viaja por la API (`pasa`, `debe`, `ya-ingreso`).
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Pasa => "pasa",
            Self::Debe => "debe",
            Self::YaIngreso => "ya-ingreso",
        }
    }
}

/// Lo que hace falta para inscribir a alguien. `gratuita` es que no hay pedido (el evento no cuesta).
#[derive(Debug, Clone)]
pub struct NuevaInscripcion {
    pub codigo: CodigoEntrada,
    pub acompanantes: Acompanantes,
    pub limite_pago: Option<OffsetDateTime>,
    pub gratuita: bool,
    pub ahora: OffsetDateTime,
}

/// Una inscripción tal como está guardada, para volver a armarla desde la base.
#[derive(Debug, Clone)]
pub struct InscripcionGuardada {
    pub codigo: CodigoEntrada,
    pub estado: EstadoInscripcion,
    pub acompanantes: Acompanantes,
    pub limite_pago: Option<OffsetDateTime>,
    pub registrada_en: OffsetDateTime,
    pub llegada_en: Option<OffsetDateTime>,
    pub en_grupo_en: Option<OffsetDateTime>,
}

/// Quién se inscribió a una fecha, con su entrada y su llegada. Los campos son privados: se cambia por métodos con intención.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inscripcion {
    codigo: CodigoEntrada,
    estado: EstadoInscripcion,
    acompanantes: Acompanantes,
    limite_pago: Option<OffsetDateTime>,
    registrada_en: OffsetDateTime,
    llegada_en: Option<OffsetDateTime>,
    en_grupo_en: Option<OffsetDateTime>,
}

impl Inscripcion {
    /// Registra a alguien: nace «registrada», y la gratuita nace «confirmada» (no hay pago que esperar).
    pub fn registrar(datos: NuevaInscripcion) -> Self {
        let estado = if datos.gratuita {
            EstadoInscripcion::Confirmada
        } else {
            EstadoInscripcion::Registrada
        };
        Self {
            codigo: datos.codigo,
            estado,
            acompanantes: datos.acompanantes,
            limite_pago: datos.limite_pago,
            registrada_en: datos.ahora,
            llegada_en: None,
            en_grupo_en: None,
        }
    }

    /// Vuelve a armar una inscripción guardada (lo que dice la base ya se validó al guardarse).
    pub fn restaurar(g: InscripcionGuardada) -> Self {
        Self {
            codigo: g.codigo,
            estado: g.estado,
            acompanantes: g.acompanantes,
            limite_pago: g.limite_pago,
            registrada_en: g.registrada_en,
            llegada_en: g.llegada_en,
            en_grupo_en: g.en_grupo_en,
        }
    }

    /// Confirma la inscripción con el primer pago aprobado: solo desde «registrada». Ventas la llama en la misma transacción.
    pub fn confirmar(&mut self) -> Result<(), ErrorEventos> {
        self.pasar_a(EstadoInscripcion::Confirmada, &[EstadoInscripcion::Registrada])
    }

    /// Cancela la inscripción desde «registrada» o «confirmada» (aclarado 15 de la spec 020: cancelar sin pagar libera el cupo). A
    /// quien ya llegó no: primero se deshace su llegada con [`Self::deshacer_llegada`] (aclarado 28).
    pub fn cancelar(&mut self) -> Result<(), ErrorEventos> {
        if self.llegada_en.is_some() && self.estado != EstadoInscripcion::Cancelada {
            return Err(ErrorEventos::YaIngreso);
        }
        self.cancelar_por_pedido()
    }

    /// Cancela porque se anuló su pedido, haya llegado o no: el dueño no ha decidido otra cosa para ese camino. Mismos estados que
    /// [`Self::cancelar`], que la usa.
    pub fn cancelar_por_pedido(&mut self) -> Result<(), ErrorEventos> {
        self.pasar_a(
            EstadoInscripcion::Cancelada,
            &[EstadoInscripcion::Registrada, EstadoInscripcion::Confirmada],
        )
    }

    /// Cambia de estado si el actual es uno de `desde`; cualquier otra transición falla y deja la inscripción como estaba.
    fn pasar_a(&mut self, a: EstadoInscripcion, desde: &[EstadoInscripcion]) -> Result<(), ErrorEventos> {
        if !desde.contains(&self.estado) {
            return Err(ErrorEventos::Transicion {
                desde: self.estado.como_texto(),
                a: a.como_texto(),
            });
        }
        self.estado = a;
        Ok(())
    }

    /// Lee la entrada en la puerta: «ya ingresó» si ya llegó (sin tocar su hora); si no, registra la llegada y dice si pasa o
    /// debe (pasa y se le cobra ahí). Una cancelada no entra. Idempotente: repetirlo no cambia `llegada_en`.
    pub fn registrar_llegada(
        &mut self,
        ahora: OffsetDateTime,
        deuda: Deuda,
    ) -> Result<ResultadoCheckin, ErrorEventos> {
        if self.estado == EstadoInscripcion::Cancelada {
            return Err(ErrorEventos::InscripcionCancelada);
        }
        if self.llegada_en.is_some() {
            return Ok(ResultadoCheckin::YaIngreso);
        }
        self.llegada_en = Some(ahora);
        Ok(match deuda {
            Deuda::Saldada => ResultadoCheckin::Pasa,
            Deuda::Pendiente => ResultadoCheckin::Debe,
        })
    }

    /// Deshace una llegada registrada por error. Si no había llegado, no pasa nada.
    pub fn deshacer_llegada(&mut self) {
        self.llegada_en = None;
    }

    /// ¿Falta meterla al grupo de WhatsApp? Sí si pagó todo, no está en el grupo y no está cancelada.
    pub fn falta_en_grupo(&self, deuda: Deuda) -> bool {
        self.en_grupo_en.is_none() && deuda == Deuda::Saldada && self.estado != EstadoInscripcion::Cancelada
    }

    /// Anota que ya está en el grupo: solo si pagó todo y no estaba. Repetirlo conserva la primera hora.
    pub fn agregar_al_grupo(&mut self, ahora: OffsetDateTime, deuda: Deuda) -> Result<(), ErrorEventos> {
        if self.estado == EstadoInscripcion::Cancelada {
            return Err(ErrorEventos::InscripcionCancelada);
        }
        if deuda == Deuda::Pendiente {
            return Err(ErrorEventos::ConDeuda);
        }
        self.en_grupo_en.get_or_insert(ahora);
        Ok(())
    }

    /// Los cupos que ocupa: 1 + acompañantes, o 0 si está cancelada (la base de [`crate::cupos_libres`]).
    pub const fn ocupa(&self) -> u32 {
        match self.estado {
            EstadoInscripcion::Cancelada => 0,
            _ => self.acompanantes.personas(),
        }
    }

    /// El código de su entrada.
    pub const fn codigo(&self) -> &CodigoEntrada {
        &self.codigo
    }
    /// El estado actual.
    pub const fn estado(&self) -> EstadoInscripcion {
        self.estado
    }
    /// Cuántos vienen con ella.
    pub const fn acompanantes(&self) -> Acompanantes {
        self.acompanantes
    }
    /// Hasta cuándo tiene para pagar, si hay fecha.
    pub const fn limite_pago(&self) -> Option<OffsetDateTime> {
        self.limite_pago
    }
    /// Cuándo se registró.
    pub const fn registrada_en(&self) -> OffsetDateTime {
        self.registrada_en
    }
    /// Cuándo llegó: con valor es que asistió.
    pub const fn llegada_en(&self) -> Option<OffsetDateTime> {
        self.llegada_en
    }
    /// Cuándo entró al grupo de WhatsApp.
    pub const fn en_grupo_en(&self) -> Option<OffsetDateTime> {
        self.en_grupo_en
    }
}
