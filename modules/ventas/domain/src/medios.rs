//! Los medios con los que una marca cobra sin pasarela: su Yape y sus cuentas bancarias, y cuáles ofrece en su página de pago
//! (spec 029, R3 y R6). Son datos públicos: los ve quien va a pagar. Aquí nunca va un secreto.

use crate::error::ErrorVentas;
use crate::monto::Moneda;
use crate::pago::Via;
use uuid::Uuid;

/// Cuántas cuentas bancarias puede mostrar una marca.
pub const MAX_CUENTAS: usize = 10;
/// El titular o el banco más largo que se acepta, en caracteres.
pub const MAX_TEXTO_COBRO: usize = 120;

/// Un medio que la persona paga por su cuenta y demuestra con una captura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MedioCobro {
    Yape,
    Transferencia,
}

impl MedioCobro {
    /// El texto con que se guarda y viaja por la API; es el mismo de [`Via`].
    pub const fn como_texto(self) -> &'static str {
        self.via().como_texto()
    }

    /// Lee el medio; otro texto es un dato inválido del campo `medio`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::Yape, Self::Transferencia]
            .into_iter()
            .find(|m| m.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("medio", "debe ser yape o transferencia"))
    }

    /// La vía con que queda registrado su pago.
    pub const fn via(self) -> Via {
        match self {
            Self::Yape => Via::Yape,
            Self::Transferencia => Via::Transferencia,
        }
    }
}

/// Valida un texto visible: sin espacios de más, con algo escrito, sin caracteres de control y hasta [`MAX_TEXTO_COBRO`].
fn texto_visible(campo: &'static str, texto: &str) -> Result<String, ErrorVentas> {
    let texto = texto.trim();
    if texto.is_empty() || texto.chars().count() > MAX_TEXTO_COBRO || texto.chars().any(char::is_control) {
        return Err(ErrorVentas::dato(campo, "debe tener entre 1 y 120 caracteres"));
    }
    Ok(texto.to_owned())
}

/// Valida un número de cuenta: se admiten espacios y guiones al escribirlo, pero se guardan solo sus 6 a 34 letras y dígitos.
fn numero_de_cuenta(campo: &'static str, texto: &str) -> Result<String, ErrorVentas> {
    let limpio: String = texto
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if !(6..=34).contains(&limpio.len()) || !limpio.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ErrorVentas::dato(
            campo,
            "debe tener entre 6 y 34 letras o dígitos",
        ));
    }
    Ok(limpio)
}

/// El Yape de una marca: su celular, a nombre de quién está y, si lo subió, el archivo de su QR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaYape {
    celular: String,
    titular: String,
    qr: Option<Uuid>,
}

impl CuentaYape {
    /// Valida el celular peruano (9 dígitos que empiezan en 9; se quitan los espacios) y el titular.
    pub fn nueva(celular: &str, titular: &str, qr: Option<Uuid>) -> Result<Self, ErrorVentas> {
        let celular: String = celular.chars().filter(|c| !c.is_whitespace()).collect();
        if celular.len() != 9 || !celular.starts_with('9') || !celular.chars().all(|c| c.is_ascii_digit()) {
            return Err(ErrorVentas::dato(
                "celular",
                "debe tener 9 dígitos y empezar en 9",
            ));
        }
        Ok(Self {
            celular,
            titular: texto_visible("titular", titular)?,
            qr,
        })
    }

    /// El celular, solo con dígitos.
    pub fn celular(&self) -> &str {
        &self.celular
    }

    /// A nombre de quién está.
    pub fn titular(&self) -> &str {
        &self.titular
    }

    /// El archivo de la imagen del QR, si hay.
    pub const fn qr(&self) -> Option<Uuid> {
        self.qr
    }
}

/// Una cuenta bancaria a la que se transfiere o deposita.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuentaBancaria {
    banco: String,
    moneda: Moneda,
    numero: String,
    interbancario: Option<String>,
    titular: String,
}

impl CuentaBancaria {
    /// Valida la cuenta. `interbancario` es el CCI en el Perú o su equivalente; puede faltar.
    pub fn nueva(
        banco: &str,
        moneda: Moneda,
        numero: &str,
        interbancario: Option<&str>,
        titular: &str,
    ) -> Result<Self, ErrorVentas> {
        Ok(Self {
            banco: texto_visible("banco", banco)?,
            moneda,
            numero: numero_de_cuenta("numero", numero)?,
            interbancario: interbancario
                .filter(|t| !t.trim().is_empty())
                .map(|t| numero_de_cuenta("interbancario", t))
                .transpose()?,
            titular: texto_visible("titular", titular)?,
        })
    }

    /// El nombre del banco.
    pub fn banco(&self) -> &str {
        &self.banco
    }

    /// La moneda de la cuenta.
    pub const fn moneda(&self) -> Moneda {
        self.moneda
    }

    /// El número, sin espacios ni guiones.
    pub fn numero(&self) -> &str {
        &self.numero
    }

    /// El código interbancario, si lo tiene.
    pub fn interbancario(&self) -> Option<&str> {
        self.interbancario.as_deref()
    }

    /// A nombre de quién está.
    pub fn titular(&self) -> &str {
        &self.titular
    }
}

/// Con qué cobra una marca: sus datos y los medios que ofrece. Nunca ofrece un medio del que faltan los datos.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DatosDeCobro {
    yape: Option<CuentaYape>,
    cuentas: Vec<CuentaBancaria>,
    ofrecidos: Vec<MedioCobro>,
}

impl DatosDeCobro {
    /// Arma los datos de cobro: hasta [`MAX_CUENTAS`] cuentas y cada medio ofrecido una sola vez y con sus datos.
    pub fn nuevos(
        yape: Option<CuentaYape>,
        cuentas: Vec<CuentaBancaria>,
        ofrecidos: Vec<MedioCobro>,
    ) -> Result<Self, ErrorVentas> {
        if cuentas.len() > MAX_CUENTAS {
            return Err(ErrorVentas::dato("cuentas", "son hasta 10"));
        }
        for (i, medio) in ofrecidos.iter().enumerate() {
            if ofrecidos[..i].contains(medio) {
                return Err(ErrorVentas::dato("medios", "no se repiten"));
            }
            match medio {
                MedioCobro::Yape if yape.is_none() => {
                    return Err(ErrorVentas::dato("medios", "para ofrecer Yape falta su celular"));
                }
                MedioCobro::Transferencia if cuentas.is_empty() => {
                    return Err(ErrorVentas::dato(
                        "medios",
                        "para ofrecer transferencia falta una cuenta",
                    ));
                }
                MedioCobro::Yape | MedioCobro::Transferencia => {}
            }
        }
        Ok(Self {
            yape,
            cuentas,
            ofrecidos,
        })
    }

    /// El Yape guardado, se ofrezca o no.
    pub const fn yape(&self) -> Option<&CuentaYape> {
        self.yape.as_ref()
    }

    /// Las cuentas guardadas, se ofrezcan o no.
    pub fn cuentas(&self) -> &[CuentaBancaria] {
        &self.cuentas
    }

    /// Los medios que se ofrecen, en su orden, sirvan o no para una moneda.
    pub fn ofrecidos(&self) -> &[MedioCobro] {
        &self.ofrecidos
    }

    /// Las cuentas en esa moneda: las únicas que se muestran a quien paga en ella.
    pub fn cuentas_en(&self, moneda: Moneda) -> impl Iterator<Item = &CuentaBancaria> {
        self.cuentas.iter().filter(move |c| c.moneda == moneda)
    }

    /// Los medios que sirven para pagar en `moneda`: Yape solo en soles y transferencia solo si hay una cuenta en ella. La usan
    /// la página y la captura, para no aceptar un medio que no se mostró.
    pub fn medios_en(&self, moneda: Moneda) -> Vec<MedioCobro> {
        self.ofrecidos
            .iter()
            .copied()
            .filter(|m| match m {
                MedioCobro::Yape => moneda == Moneda::Pen,
                MedioCobro::Transferencia => self.cuentas_en(moneda).next().is_some(),
            })
            .collect()
    }
}
