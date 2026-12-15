//! La auditoría común (spec 013, pieza C): qué se anota cuando alguien o algo cambia datos y cómo se lee después. Cada
//! módulo tiene su propia tabla `<esquema>.auditoria` con esta misma forma; este archivo es lo único que comparten.
//!
//! - Para escribir: [`EventoAuditoria`], que se arma con [`Autor`] y [`Cambios`] y se guarda en la MISMA transacción que
//!   el cambio (lo hace el adaptador de salida de cada módulo) o suelto con [`RegistrarAuditoria`].
//! - Para leer: [`RegistroAuditoria`], [`CursorAuditoria`] y [`ConsultaAuditoria`], que `apps/api` junta entre módulos.
//!
//! Los campos son privados: un evento solo se arma con métodos con intención, así no existe uno inválido (la herramienta
//! solo con IA, la IA siempre en nombre de una persona, sin secretos en `cambios`).

use crate::{Actor, EmpresaId, ErrorAlmacen, Limite, UsuarioId};
use serde_json::{Value, json};
use std::fmt;
use std::future::Future;
use std::str::FromStr;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántos caracteres admite el nombre de una herramienta de IA.
const MAXIMO_HERRAMIENTA: usize = 80;

/// Pedazos que delatan un secreto en el nombre de un campo de `cambios`. Es una red de seguridad: la defensa real es que
/// cada adaptador arma `cambios` con los campos que él escoge, nunca con una fila entera.
const CLAVES_SECRETAS: [&str; 6] = [
    "token",
    "secret",
    "password",
    "contrasena",
    "contraseña",
    "api_key",
];

/// Por qué no se pudo armar un evento o un cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAuditoria {
    #[error("la herramienta debe tener entre 1 y {MAXIMO_HERRAMIENTA} caracteres")]
    HerramientaInvalida,
    #[error("`cambios` no puede llevar el campo «{0}»: parece un secreto")]
    CambiosConSecreto(String),
    #[error("`cambios` solo admite objetos (o nulo) en `antes` y `despues`")]
    CambiosNoSonObjeto,
    #[error("el cursor de la auditoría no es válido")]
    CursorInvalido,
}

/// Quién originó el cambio. Es la columna `actor_tipo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorTipo {
    Equipo,
    Ia,
    Sistema,
}

impl ActorTipo {
    /// El texto que se guarda y viaja por la API.
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Equipo => "equipo",
            Self::Ia => "ia",
            Self::Sistema => "sistema",
        }
    }

    /// Lo inverso de [`ActorTipo::codigo`]; `None` si el texto no es de la lista.
    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        [Self::Equipo, Self::Ia, Self::Sistema]
            .into_iter()
            .find(|t| t.codigo() == codigo)
    }
}

/// Si se hizo lo pedido o se negó. Es la columna `resultado`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    Hecho,
    Negado,
}

impl Resultado {
    /// El texto que se guarda y viaja por la API.
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Hecho => "hecho",
            Self::Negado => "negado",
        }
    }

    /// Lo inverso de [`Resultado::codigo`]; `None` si el texto no es de la lista.
    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        [Self::Hecho, Self::Negado]
            .into_iter()
            .find(|r| r.codigo() == codigo)
    }
}

/// Quién originó el cambio y en nombre de quién: lo que va en `actor_tipo`, `usuario_id` y `herramienta`. Se arma con
/// [`Autor::equipo`], [`Autor::ia`] o [`Autor::sistema`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Autor {
    tipo: ActorTipo,
    usuario: Option<UsuarioId>,
    herramienta: Option<String>,
}

impl Autor {
    /// Una persona del equipo: la del actor. Si el actor no está enlazado a una persona (admin-plataforma sin
    /// membresías), `usuario` queda vacío. Los casos de uso lo arman con el actor del pedido.
    pub fn equipo(actor: &Actor) -> Self {
        Self {
            tipo: ActorTipo::Equipo,
            usuario: actor.usuario,
            herramienta: None,
        }
    }

    /// La IA, que nunca ejecuta por su cuenta: pide con una `herramienta` en nombre de la `usuario` que la activó, y el
    /// sistema ejecuta con los permisos de esa persona. La herramienta tiene que tener entre 1 y 80 caracteres.
    pub fn ia(usuario: UsuarioId, herramienta: &str) -> Result<Self, ErrorAuditoria> {
        let herramienta = herramienta.trim();
        if herramienta.is_empty() || herramienta.chars().count() > MAXIMO_HERRAMIENTA {
            return Err(ErrorAuditoria::HerramientaInvalida);
        }
        Ok(Self {
            tipo: ActorTipo::Ia,
            usuario: Some(usuario),
            herramienta: Some(herramienta.to_owned()),
        })
    }

    /// El propio sistema (una tarea de fondo), sin persona detrás.
    pub const fn sistema() -> Self {
        Self {
            tipo: ActorTipo::Sistema,
            usuario: None,
            herramienta: None,
        }
    }

    /// Si es del equipo, de la IA o del sistema.
    pub const fn tipo(&self) -> ActorTipo {
        self.tipo
    }

    /// La persona que actuó o en cuyo nombre pidió la IA.
    pub const fn usuario(&self) -> Option<UsuarioId> {
        self.usuario
    }

    /// La herramienta que pidió; solo hay una si es la IA.
    pub fn herramienta(&self) -> Option<&str> {
        self.herramienta.as_deref()
    }
}

/// Lo que cambió: `antes` y `despues` con solo los campos que cambiaron (`null` si no había nada antes, como al crear).
/// Nunca lleva secretos ni tokens: [`Cambios::nuevo`] lo comprueba.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cambios {
    antes: Value,
    despues: Value,
}

/// ¿El nombre de un campo parece un secreto? Sin distinguir mayúsculas.
fn clave_secreta(clave: &str) -> bool {
    let clave = clave.to_lowercase();
    CLAVES_SECRETAS.iter().any(|s| clave.contains(s))
}

/// Revisa que ninguna clave, a ninguna profundidad (también dentro de arreglos), parezca un secreto. Los valores que no
/// son objetos ni arreglos no tienen claves: pasan.
fn claves_sin_secretos(valor: &Value) -> Result<(), ErrorAuditoria> {
    match valor {
        Value::Object(campos) => campos.iter().try_for_each(|(clave, v)| {
            if clave_secreta(clave) {
                Err(ErrorAuditoria::CambiosConSecreto(clave.clone()))
            } else {
                claves_sin_secretos(v)
            }
        }),
        Value::Array(elementos) => elementos.iter().try_for_each(claves_sin_secretos),
        _ => Ok(()),
    }
}

/// Revisa que el valor sea un objeto (o nulo) y que ninguna de sus claves parezca un secreto, con
/// [`claves_sin_secretos`].
fn sin_secretos(valor: &Value) -> Result<(), ErrorAuditoria> {
    match valor {
        Value::Null => Ok(()),
        Value::Object(_) => claves_sin_secretos(valor),
        _ => Err(ErrorAuditoria::CambiosNoSonObjeto),
    }
}

impl Cambios {
    /// Arma los cambios; falla si `antes` o `despues` no son objetos (ni nulo) o si algún campo parece un secreto.
    pub fn nuevo(antes: Value, despues: Value) -> Result<Self, ErrorAuditoria> {
        sin_secretos(&antes)?;
        sin_secretos(&despues)?;
        Ok(Self { antes, despues })
    }

    /// Lo que cambió entre dos estados: de cada campo `(nombre, antes, despues)` se queda solo con los que de verdad
    /// cambiaron. Si ninguno cambió, `antes` y `despues` quedan como objetos vacíos. Es lo que usan los adaptadores al
    /// editar, para no anotar lo que no se tocó.
    pub fn diferencias(
        campos: impl IntoIterator<Item = (&'static str, Value, Value)>,
    ) -> Result<Self, ErrorAuditoria> {
        let (mut antes, mut despues) = (serde_json::Map::new(), serde_json::Map::new());
        for (campo, a, d) in campos.into_iter().filter(|(_, a, d)| a != d) {
            antes.insert(campo.to_owned(), a);
            despues.insert(campo.to_owned(), d);
        }
        Self::nuevo(Value::Object(antes), Value::Object(despues))
    }

    /// ¿No cambió ningún campo? Es cuando `antes` y `despues` no traen ninguno (como deja [`Cambios::diferencias`] una
    /// edición que no tocó nada): los adaptadores no anotan una fila sin cambios.
    pub fn es_vacio(&self) -> bool {
        let sin_campos = |v: &Value| v.is_null() || v.as_object().is_some_and(serde_json::Map::is_empty);
        sin_campos(&self.antes) && sin_campos(&self.despues)
    }

    /// Cómo era antes.
    pub const fn antes(&self) -> &Value {
        &self.antes
    }

    /// Cómo quedó.
    pub const fn despues(&self) -> &Value {
        &self.despues
    }

    /// El JSON que se guarda en la columna `cambios`: `{"antes": …, "despues": …}`.
    pub fn a_json(&self) -> Value {
        json!({"antes": self.antes, "despues": self.despues})
    }
}

/// Una fila de auditoría por escribir. Lo arma cada módulo (o la IA) y su adaptador de salida lo inserta en la misma
/// transacción que el cambio. Empieza «hecho» y sin cambios; los métodos con intención lo completan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventoAuditoria {
    empresa: EmpresaId,
    autor: Autor,
    accion: &'static str,
    entidad: &'static str,
    entidad_id: Option<Uuid>,
    cambios: Option<Cambios>,
    resultado: Resultado,
    id_pedido: Option<String>,
}

impl EventoAuditoria {
    /// Un evento hecho en `empresa` por `autor`. `accion` es el verbo del caso de uso (`crear`, `cambiar_rol`…) y
    /// `entidad` lo que cambió (`empresa`, `membresia`…): nombres fijos del código, por eso `&'static str`.
    pub const fn nuevo(
        empresa: EmpresaId,
        autor: Autor,
        accion: &'static str,
        entidad: &'static str,
    ) -> Self {
        Self {
            empresa,
            autor,
            accion,
            entidad,
            entidad_id: None,
            cambios: None,
            resultado: Resultado::Hecho,
            id_pedido: None,
        }
    }

    /// Dice sobre qué registro fue.
    #[must_use]
    pub const fn sobre(mut self, entidad_id: Uuid) -> Self {
        self.entidad_id = Some(entidad_id);
        self
    }

    /// Anota lo que cambió. Llámalo antes de [`EventoAuditoria::negado`]: lo negado no cambió nada.
    #[must_use]
    pub fn con_cambios(mut self, cambios: Cambios) -> Self {
        self.cambios = Some(cambios);
        self
    }

    /// Marca que se negó lo pedido (por ejemplo, una herramienta de IA sin permiso). Lo negado no cambió nada, así que
    /// descarta los cambios.
    #[must_use]
    pub fn negado(mut self) -> Self {
        self.resultado = Resultado::Negado;
        self.cambios = None;
        self
    }

    /// Fija el id del pedido. Si no se fija, el adaptador usa el del pedido en curso (`x-request-id`).
    #[must_use]
    pub fn en_pedido(mut self, id: impl Into<String>) -> Self {
        self.id_pedido = Some(id.into());
        self
    }

    /// La empresa de la que es la fila (seguridad por fila).
    pub const fn empresa(&self) -> EmpresaId {
        self.empresa
    }

    /// Quién originó el cambio.
    pub const fn autor(&self) -> &Autor {
        &self.autor
    }

    /// El verbo del caso de uso.
    pub const fn accion(&self) -> &'static str {
        self.accion
    }

    /// Lo que cambió: `empresa`, `membresia`…
    pub const fn entidad(&self) -> &'static str {
        self.entidad
    }

    /// El registro que cambió, si se dijo.
    pub const fn entidad_id(&self) -> Option<Uuid> {
        self.entidad_id
    }

    /// Los campos que cambiaron, si los hay.
    pub const fn cambios(&self) -> Option<&Cambios> {
        self.cambios.as_ref()
    }

    /// Si se hizo o se negó.
    pub const fn resultado(&self) -> Resultado {
        self.resultado
    }

    /// El id del pedido, si se fijó con [`EventoAuditoria::en_pedido`].
    pub fn id_pedido(&self) -> Option<&str> {
        self.id_pedido.as_deref()
    }
}

/// Una fila de auditoría ya guardada, tal como se lee. Es una vista de lectura, sin reglas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistroAuditoria {
    pub id: Uuid,
    pub empresa: EmpresaId,
    pub actor_tipo: ActorTipo,
    pub usuario: Option<UsuarioId>,
    pub accion: String,
    pub entidad: String,
    pub entidad_id: Option<Uuid>,
    pub cambios: Option<Value>,
    pub herramienta: Option<String>,
    pub resultado: Resultado,
    pub id_pedido: Option<String>,
    pub creado_en: OffsetDateTime,
}

/// Dónde quedó una página: la fecha y el id de la última fila que se devolvió. Las filas van de la más nueva a la más
/// vieja y la siguiente página empieza después de este punto. Viaja como `<microsegundos>_<uuid>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CursorAuditoria {
    pub creado_en: OffsetDateTime,
    pub id: Uuid,
}

impl CursorAuditoria {
    /// El cursor que apunta a esta fila.
    pub const fn de(registro: &RegistroAuditoria) -> Self {
        Self {
            creado_en: registro.creado_en,
            id: registro.id,
        }
    }
}

impl fmt::Display for CursorAuditoria {
    /// `<microsegundos desde 1970>_<uuid>`: PostgreSQL guarda microsegundos, así que no se pierde nada.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", self.creado_en.unix_timestamp_nanos() / 1000, self.id)
    }
}

impl FromStr for CursorAuditoria {
    type Err = ErrorAuditoria;

    /// Lee lo que escribe [`fmt::Display`]; cualquier otra cosa es [`ErrorAuditoria::CursorInvalido`].
    fn from_str(texto: &str) -> Result<Self, Self::Err> {
        let (micros, id) = texto.split_once('_').ok_or(ErrorAuditoria::CursorInvalido)?;
        let micros: i128 = micros.parse().map_err(|_| ErrorAuditoria::CursorInvalido)?;
        let id = Uuid::parse_str(id).map_err(|_| ErrorAuditoria::CursorInvalido)?;
        let creado_en = micros
            .checked_mul(1000)
            .and_then(|n| OffsetDateTime::from_unix_timestamp_nanos(n).ok())
            .ok_or(ErrorAuditoria::CursorInvalido)?;
        Ok(Self { creado_en, id })
    }
}

/// Escribir un evento suelto, en su propia transacción: lo que no va junto a un cambio, como lo que la IA pidió y se
/// negó. Los cambios de los comandos NO pasan por aquí: los adaptadores de escritura insertan la fila dentro de la
/// transacción del cambio. Lo implementa el adaptador de salida de cada módulo sobre su propia tabla.
pub trait RegistrarAuditoria: Send + Sync {
    fn registrar(&self, evento: &EventoAuditoria) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Leer la auditoría de una empresa en un módulo: es lo que cada módulo ofrece a los demás (ARCH-04). No decide
/// permisos: quien la llama (`apps/api`) ya los comprobó. Es una consulta: no escribe.
pub trait ConsultaAuditoria: Send + Sync {
    /// Hasta `limite + 1` filas de la empresa, de la más nueva a la más vieja (por `creado_en` y luego `id`), después de
    /// `despues`: la de más indica que hay otra página.
    fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<RegistroAuditoria>, ErrorAlmacen>> + Send;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
    const PERSONA: UsuarioId = UsuarioId::desde(Uuid::from_u128(7));

    fn actor(usuario: Option<UsuarioId>) -> Actor {
        Actor {
            usuario,
            admin_plataforma: false,
            membresias: vec![],
        }
    }

    #[test]
    fn los_codigos_de_tipo_y_resultado_van_y_vuelven() {
        for t in [ActorTipo::Equipo, ActorTipo::Ia, ActorTipo::Sistema] {
            assert_eq!(ActorTipo::desde_codigo(t.codigo()), Some(t));
        }
        for r in [Resultado::Hecho, Resultado::Negado] {
            assert_eq!(Resultado::desde_codigo(r.codigo()), Some(r));
        }
        assert_eq!(ActorTipo::desde_codigo("robot"), None);
        assert_eq!(Resultado::desde_codigo("quizás"), None);
    }

    #[test]
    fn el_autor_del_equipo_toma_la_persona_del_actor_y_no_lleva_herramienta() {
        let a = Autor::equipo(&actor(Some(PERSONA)));
        assert_eq!(
            (a.tipo(), a.usuario(), a.herramienta()),
            (ActorTipo::Equipo, Some(PERSONA), None)
        );
        // Un admin-plataforma sin persona enlazada actúa sin `usuario`.
        assert_eq!(Autor::equipo(&actor(None)).usuario(), None);
    }

    #[test]
    fn la_ia_siempre_pide_en_nombre_de_una_persona_y_con_una_herramienta() {
        let a = Autor::ia(PERSONA, "  crear_publicacion ").unwrap();
        assert_eq!(
            (a.tipo(), a.usuario(), a.herramienta()),
            (ActorTipo::Ia, Some(PERSONA), Some("crear_publicacion"))
        );
    }

    #[test]
    fn la_ia_sin_herramienta_o_con_una_demasiado_larga_no_se_puede_armar() {
        assert_eq!(
            Autor::ia(PERSONA, "   "),
            Err(ErrorAuditoria::HerramientaInvalida)
        );
        let larga = "h".repeat(MAXIMO_HERRAMIENTA + 1);
        assert_eq!(
            Autor::ia(PERSONA, &larga),
            Err(ErrorAuditoria::HerramientaInvalida)
        );
        assert!(Autor::ia(PERSONA, &"h".repeat(MAXIMO_HERRAMIENTA)).is_ok());
    }

    #[test]
    fn el_sistema_no_tiene_persona_ni_herramienta() {
        let a = Autor::sistema();
        assert_eq!(
            (a.tipo(), a.usuario(), a.herramienta()),
            (ActorTipo::Sistema, None, None)
        );
    }

    #[test]
    fn los_cambios_guardan_antes_y_despues_en_un_solo_json() {
        let c = Cambios::nuevo(json!({"estado": "activa"}), json!({"estado": "suspendida"})).unwrap();
        assert_eq!(
            c.a_json(),
            json!({"antes": {"estado": "activa"}, "despues": {"estado": "suspendida"}})
        );
        // Al crear no había nada antes.
        assert!(Cambios::nuevo(Value::Null, json!({"nombre": "Renaser"})).is_ok());
    }

    #[test]
    fn las_diferencias_dejan_solo_los_campos_que_cambiaron() {
        let c = Cambios::diferencias([
            ("nombre", json!("Renaser"), json!("Renaser SAC")),
            ("ruc", json!("20601234567"), json!("20601234567")),
            ("ruc_nuevo", Value::Null, json!("20999999999")),
        ])
        .unwrap();
        assert_eq!(
            c.a_json(),
            json!({
                "antes": {"nombre": "Renaser", "ruc_nuevo": null},
                "despues": {"nombre": "Renaser SAC", "ruc_nuevo": "20999999999"}
            })
        );
    }

    #[test]
    fn solo_los_cambios_sin_ningun_campo_son_vacios() {
        let vacio = Cambios::diferencias([("estado", json!("activa"), json!("activa"))]).unwrap();
        assert!(vacio.es_vacio());
        assert!(Cambios::nuevo(Value::Null, json!({})).unwrap().es_vacio());
        let con_uno = Cambios::diferencias([("estado", json!("activa"), json!("suspendida"))]).unwrap();
        assert!(!con_uno.es_vacio());
        // Crear no tiene «antes», pero sí campos «despues».
        assert!(
            !Cambios::nuevo(Value::Null, json!({"nombre": "x"}))
                .unwrap()
                .es_vacio()
        );
    }

    #[test]
    fn sin_diferencias_los_cambios_quedan_vacios_y_un_secreto_igual_se_rechaza() {
        let c = Cambios::diferencias([("estado", json!("activa"), json!("activa"))]).unwrap();
        assert_eq!(c.a_json(), json!({"antes": {}, "despues": {}}));
        let r = Cambios::diferencias([("token", json!("a"), json!("b"))]);
        assert_eq!(r, Err(ErrorAuditoria::CambiosConSecreto("token".into())));
    }

    #[test]
    fn los_cambios_rechazan_campos_que_parecen_secretos_a_cualquier_profundidad() {
        for clave in [
            "token",
            "Access_Token",
            "client_secret",
            "password",
            "contraseña",
            "api_key",
        ] {
            let r = Cambios::nuevo(Value::Null, json!({ clave: "x" }));
            assert_eq!(r, Err(ErrorAuditoria::CambiosConSecreto(clave.into())), "{clave}");
        }
        let hondo = Cambios::nuevo(json!({"a": {"b": {"refresh_token": "x"}}}), Value::Null);
        assert_eq!(
            hondo,
            Err(ErrorAuditoria::CambiosConSecreto("refresh_token".into()))
        );
        // También dentro de arreglos, a cualquier profundidad.
        let en_arreglo = Cambios::nuevo(
            Value::Null,
            json!({"canales": [{"nombre": "a"}, {"credencial": {"token": "x"}}]}),
        );
        assert_eq!(en_arreglo, Err(ErrorAuditoria::CambiosConSecreto("token".into())));
        let arreglos_anidados = Cambios::nuevo(json!({"m": [[{"api_key": "x"}]]}), Value::Null);
        assert_eq!(
            arreglos_anidados,
            Err(ErrorAuditoria::CambiosConSecreto("api_key".into()))
        );
        assert!(Cambios::nuevo(Value::Null, json!({"canales": [{"nombre": "a"}], "n": [1, [2]]})).is_ok());
        // Un campo común sí pasa.
        assert!(Cambios::nuevo(Value::Null, json!({"hashtags": ["a"], "rol_id": "1"})).is_ok());
    }

    #[test]
    fn los_cambios_rechazan_lo_que_no_es_un_objeto() {
        for malo in [json!("texto"), json!(3), json!([1, 2]), json!(true)] {
            assert_eq!(
                Cambios::nuevo(malo.clone(), Value::Null),
                Err(ErrorAuditoria::CambiosNoSonObjeto)
            );
            assert_eq!(
                Cambios::nuevo(Value::Null, malo),
                Err(ErrorAuditoria::CambiosNoSonObjeto)
            );
        }
    }

    #[test]
    fn un_evento_nuevo_esta_hecho_y_sin_cambios() {
        let e = EventoAuditoria::nuevo(EMPRESA, Autor::sistema(), "crear", "empresa");
        assert_eq!(
            (e.empresa(), e.accion(), e.entidad(), e.resultado()),
            (EMPRESA, "crear", "empresa", Resultado::Hecho)
        );
        assert_eq!((e.entidad_id(), e.cambios(), e.id_pedido()), (None, None, None));
    }

    #[test]
    fn el_evento_lleva_lo_que_se_le_agrega() {
        let id = Uuid::from_u128(5);
        let c = Cambios::nuevo(Value::Null, json!({"nombre": "Renaser"})).unwrap();
        let e = EventoAuditoria::nuevo(EMPRESA, Autor::equipo(&actor(Some(PERSONA))), "crear", "empresa")
            .sobre(id)
            .con_cambios(c.clone())
            .en_pedido("pedido-1");
        assert_eq!(e.entidad_id(), Some(id));
        assert_eq!(e.cambios(), Some(&c));
        assert_eq!(e.id_pedido(), Some("pedido-1"));
        assert_eq!(e.autor().usuario(), Some(PERSONA));
    }

    #[test]
    fn lo_negado_no_lleva_cambios() {
        let c = Cambios::nuevo(Value::Null, json!({"nombre": "x"})).unwrap();
        let e = EventoAuditoria::nuevo(
            EMPRESA,
            Autor::ia(PERSONA, "editar_empresa").unwrap(),
            "editar",
            "empresa",
        )
        .con_cambios(c)
        .negado();
        assert_eq!((e.resultado(), e.cambios()), (Resultado::Negado, None));
    }

    #[test]
    fn el_cursor_va_y_vuelve_sin_perder_microsegundos() {
        let c = CursorAuditoria {
            creado_en: OffsetDateTime::from_unix_timestamp_nanos(1_765_000_000_123_456_000).unwrap(),
            id: Uuid::from_u128(0xabc),
        };
        assert_eq!(c.to_string().parse::<CursorAuditoria>(), Ok(c));
        assert!(c.to_string().starts_with("1765000000123456_"));
    }

    #[test]
    fn un_cursor_mal_formado_es_invalido() {
        for malo in [
            "",
            "123",
            "abc_def",
            "1_no-es-uuid",
            "_00000000-0000-0000-0000-000000000001",
        ] {
            assert_eq!(
                malo.parse::<CursorAuditoria>(),
                Err(ErrorAuditoria::CursorInvalido),
                "{malo}"
            );
        }
        let enorme = format!("{}_{}", i128::MAX, Uuid::nil());
        assert_eq!(
            enorme.parse::<CursorAuditoria>(),
            Err(ErrorAuditoria::CursorInvalido)
        );
    }
}
