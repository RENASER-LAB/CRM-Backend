# Spec 027 · Registro desde la landing (la parte de seguimiento y contactos del plan 024)

**Estado:** plan 024 aprobado por el dueño el 2026-12-16 (https://claude.ai/artifact/AZGPfz4CyxZeMNuzXaZpEW); esta pieza es el reparto
de «seguimiento y contactos». **Rama:** `feature/registro-landing`, sobre `main`. El receptor HTTP (`captacion`) y las campañas son de la
spec 024 (otra sesión): aquí no hay ruta HTTP, solo API pública entre módulos.

## Qué y por qué
Quien llena una landing o un formulario de Meta tiene que llegar a seguimiento como una persona con su consentimiento guardado, su
lead (con lo que respondió) y una oportunidad con su cadencia, sin duplicar nada si el pedido se repite. Esta spec pone esa puerta
(`seguimiento_api::RegistrarDesdeLanding`) y la prueba. El registro **parcial** («interesados»: dejó nombre y celular y no terminó) no se
implementa aquí: queda diseñado, sin tablas nuevas, en «Decisiones del dueño» y va en otra pieza, cuando existan campañas y eventos.

## Decisiones del dueño que mandan (no se vuelven a preguntar)
- **D8 (spec 018):** un contacto no tiene dos oportunidades abiertas en la misma marca. Aquí **se reusa la abierta**, no se da 409.
- **Idempotencia** por empresa e `id_externo`; **actor `sistema`** en la auditoría; **sin datos personales** en la auditoría.
- **Cobertura de la aceptación (dueño, 2026-12-16):** la aceptación cubre lo que diga el texto de cada landing. `ConsentimientoLanding.cubre` es una lista de
  `CoberturaConsentimiento { finalidad, canal }` (los valores de `contactos.consentimientos`; los tipos viven en `kernel`, compartidos por contactos y seguimiento).
  Se guarda una fila por cobertura, todas con la misma versión, texto e IP y en la misma transacción. Lista vacía: `DatoInvalido{campo: "cubre"}`; repetidas: una vez.
- **Oportunidad sin asesor (dueño, 2026-12-16):** la oportunidad de landing nace sin asesor y la toma quien esté libre; sin reparto por turno.
- **Interesados (dueño, 2026-12-16): sin tablas nuevas**; va en otra pieza, cuando existan campañas y eventos. El mapa sobre las tablas del diseño: nombre y
  celular, en `contactos`; casilla, versión, texto e IP, en `consentimientos`; la visita, en `leads` (la clave de visita es su `id_externo`); el evento, en la campaña
  del lead (`campanas` apunta al producto y el evento es un producto); el estado, en la etapa de la oportunidad o en la baja de `consentimientos`; el mensaje de
  interés, en `mensajes`, con la `clave` de `EncolarPlantilla` para no repetirlo. Se quitó de esta rama lo que se había preparado (reglas puras y `EncolarInteres`).
- **IDs sin tabla:** `campana_id` y `producto_id` todavía no tienen tabla: no se comprueban y son precondición de quien llama (la API lo dice). `marca_id` sí se
  comprueba contra la API de empresas.
- **Quien se dio de baja y vuelve a aceptar en una landing queda aceptado otra vez** (dueño, 2026-12-16): fila nueva en el historial; la baja
  anterior no se toca. No existe `Suprimido` ni `Retirado`.
- **Marca archivada (dueño, 2026-12-17):** el registro se acepta y el lead se guarda; solo se rechaza una marca inexistente o de otra empresa.
- **Persona que vuelve a registrarse (dueño, 2026-12-17):** si ya tenía una oportunidad abierta de esa marca, queda una nota del sistema en su historial.
- Lo que estaba en `docs/bd/modelo.txt` se usa tal cual; **no se inventan tablas**: lo que no cabe se anota como pregunta.

## Firmas (API pública)
```rust
// kernel: CampanaId, LeadId y PreguntaId (OportunidadId ya existía), con el patrón de ContactoId; y FinalidadConsentimiento,
// CanalConsentimiento y CoberturaConsentimiento { finalidad, canal } (los valores de contactos.consentimientos).

// seguimiento-api
pub enum ViaLead { Landing, FormularioMeta }
pub struct RegistroLanding {
    pub id_externo: String,                 // idempotencia: 1 a 200 caracteres, sin controles
    pub via: ViaLead,                       // landing | formulario_meta (el origen del lead)
    pub marca_id: MarcaId,                  // debe ser de la empresa (se comprueba)
    pub campana_id: Option<CampanaId>,      // precondición de quien llama: sin tabla todavía
    pub producto_id: Option<Uuid>,          // precondición de quien llama: sin tabla todavía
    pub codigo_campana: Option<String>,
    pub nombre: String, pub telefono: String, pub correo: Option<String>,
    pub consentimiento: ConsentimientoLanding, // { version, texto, ip: Option<IpAddr>, otorgado, cubre: Vec<CoberturaConsentimiento> }
    pub origen: OrigenLanding,              // utm_source/medium/campaign/content/term, ctwa_clid, fbclid, fbp, fbc
    pub respuestas: Vec<RespuestaLanding>,  // { pregunta_id: PreguntaId, valores: Vec<String> }
    pub calificado: Option<bool>, pub puntaje: Option<i32>,
    pub completo: bool,                     // false = dejó sus datos y no terminó el formulario (FormularioMeta siempre es completo)
}
pub enum ResultadoRegistro { Creado { completo: bool }, Completado, SinCambios }   // + fn quedo_completo(self) -> bool
pub struct LeadRegistrado { pub contacto: ContactoId, pub lead: LeadId, pub oportunidad: OportunidadId, pub resultado: ResultadoRegistro }
pub enum ErrorRegistro {
    SinConsentimiento, DatoInvalido { campo: &'static str }, EmpresaNoDisponible,
    IdExternoDeOtroRegistro, Almacen(ErrorAlmacen),
}
pub trait RegistrarDesdeLanding: Send + Sync {
    fn registrar(&self, empresa: EmpresaId, registro: RegistroLanding)
        -> impl Future<Output = Result<LeadRegistrado, ErrorRegistro>> + Send;
}

// contactos-api (operación nueva, sin actor)
pub struct AceptacionDeLanding {
    pub nombre: Option<String>, pub correo: Option<String>, pub version: String, pub texto: String, pub ip: Option<IpAddr>,
    pub cubre: Vec<CoberturaConsentimiento>,         // al menos una; las repetidas se guardan una vez
    pub contacto_esperado: Option<ContactoId>,       // si el teléfono es de otro contacto: ContactoDistinto y no se guarda nada
}
pub enum ErrorAceptacion { DatoInvalido { campo: &'static str }, TelefonoInvalido, ContactoDistinto, EmpresaNoExiste, EmpresaSuspendida, Almacen(ErrorAlmacen) }
pub trait RegistrarAceptacionDeLanding: Send + Sync {
    // Busca o crea el contacto por teléfono Y registra la aceptación en UNA transacción; devuelve el ContactoId.
    fn registrar_aceptacion_de_landing(&self, empresa: EmpresaId, telefono: &str, aceptacion: AceptacionDeLanding)
        -> impl Future<Output = Result<ContactoId, ErrorAceptacion>> + Send;
}
```
**`resultado`** dice qué hizo esta llamada: `Creado { completo }` si creó el lead (con su contacto, consentimiento, oportunidad y cadencia; `completo` dice si nació
terminado o incompleto), `Completado` si completó el lead incompleto que ya había con ese `id_externo` y `SinCambios` si no tocó nada (repetición de un registro ya
completo, o un incompleto que llegó tarde). **Quien llama manda la inscripción, el aviso a Meta y la confirmación UNA sola vez, cuando el lead queda completo**
(`resultado.quedo_completo()`: `Creado { completo: true }` o `Completado`); aun con pedidos a la vez, de los que traen el mismo `id_externo` exactamente uno lo dice.
`LeadRegistrado` lleva siempre contacto, lead y oportunidad, también con `SinCambios` (los del lead que ya existía). La oportunidad puede ser una reusada aunque el
resultado sea `Creado`. Repetir un `id_externo` ya registrado devuelve el lead anterior con `SinCambios`. Sumar un correo al contacto sube la versión del contacto
(la de su edición con control de versión).

## Requisitos
- **027-R1** `registrar` valida primero todo lo que recibe y no toca nada si algo falla: `id_externo`, nombre (2 a 120), correo
  válido, versión (1 a 40) y texto (1 a 2 000) del consentimiento, hasta 50 respuestas sin repetir pregunta, hasta 20 valores por respuesta (se cuentan antes de recorrerlos) y valores de 1 a 2 000 caracteres sin controles; el
  teléfono E.164 lo valida contactos. Falla con `DatoInvalido{campo}`.
- **027-R2** Sin `otorgado` el registro es `SinConsentimiento`: no se crea ni el contacto.
- **027-R3** Busca o crea el contacto por teléfono y registra la aceptación en UNA transacción de `contactos-api` (nunca queda un contacto sin su aceptación): una fila por
  cobertura de `cubre` con versión, texto, IP y la hora del servidor (fuente `landing`; la misma versión, texto e IP ya vigentes de una cobertura no se repiten). Si el
  último consentimiento de ese par es una baja, la aceptación es una fila nueva y la baja no se toca. Rellena el nombre solo si el contacto no tenía y
  suma el correo si no es de otro contacto; nunca pisa lo que ya había.
- **027-R4** Crea el lead (`origen` = la vía, `id_externo`, `campana_id`, `calificado`, `puntaje`, y en `datos_originales` el origen
  de la publicidad y el código de campaña, sin datos personales) con sus respuestas en `lead_respuestas` (una fila por pregunta; una
  opción múltiple va una por línea).
- **027-R10** El lead puede nacer **incompleto** (`completo: false`, `completado_en` nulo): quien dejó sus datos y no terminó el formulario ya es un lead, con
  su contacto, consentimiento, respuestas que haya, oportunidad y cadencia. El mismo `id_externo` puede llegar después completo: **completa el MISMO lead** (agrega
  respuestas, y si una ya estaba vale la última; `calificado`, `puntaje` y `completado_en`; suma nombre o correo con las reglas de R3 y registra la cobertura si
  cambió), sin otro lead, otra oportunidad ni otra cadencia: `Completado`. Un completo repetido, o un incompleto que llega tarde, es `SinCambios`. Los leads ya
  existentes y los de `FormularioMeta` nacen completos. Auditoría: una fila al crear y otra al completar, sin datos personales.
- **027-R11** Si el segundo envío trae OTRO teléfono u otra marca que el primero, no se completa ese lead (ya es de otro contacto o marca): `IdExternoDeOtroRegistro`,
  sin guardar nada, ni un contacto nuevo; el receptor responde el conflicto y la página genera otro id. Con un completo repetido (`SinCambios`) solo se compara la marca, porque no se
  toca nada. Con pedidos a la vez (incompleto y completo, o varios completos) queda un lead, una oportunidad y exactamente UN resultado «quedó completo».
  **Límite conocido:** si los dos envíos con el mismo `id_externo` y distinto teléfono o marca llegan en el mismo instante, el segundo ya pudo guardar su contacto y su
  aceptación (contactos confirma antes que seguimiento, ARCH-06): es un dato cierto de quien aceptó, y no deja lead ni oportunidad. Un lead completo ya no cambia ni
  se reabre: lo asegura la base (política `solo_completar`).
- **027-R5** Crea la oportunidad en `nuevo`, sin asesor y con su cadencia de cuatro tareas, o **reusa la abierta** de ese contacto
  y esa marca (sin duplicar su cadencia) y le deja una nota del sistema: «Se volvió a registrar desde una landing» (o «desde un formulario de Meta»). La nota no
  cuenta como atención, y repetir el mismo `id_externo` no deja otra. Con otra marca, o con la anterior cerrada, crea otra.
- **027-R6** Idempotente por `(empresa, vía, id_externo)`: repetir devuelve el lead anterior con `SinCambios` y no crea contacto,
  consentimiento, lead, respuestas ni tareas de más, también con pedidos a la vez.
- **027-R7** Una empresa que no existe o está suspendida es `EmpresaNoDisponible`. Una empresa no ve ni toca lo de otra (seguridad
  por fila): el mismo teléfono en otra empresa es otro contacto.
- **027-R8** Todo lo de seguimiento (lead, respuestas, oportunidad, historial, cadencia y auditoría) se guarda en una sola
  transacción. Deja auditoría con actor `sistema` y sin nombre, teléfono, correo, IP, texto del consentimiento ni respuestas.

## Escenarios de aceptación
1. **[027-A1]** Dado un registro completo de una persona nueva, entonces queda su contacto (nombre y correo), su consentimiento con versión,
   texto e IP, su lead con origen `landing`, `calificado`, `puntaje` y respuestas, y una oportunidad `nuevo` con 4 tareas; el resultado es `Creado { completo: true }`.
2. **[027-A2]** Dado un registro sin `otorgado`, entonces `SinConsentimiento` y no existe ni el contacto.
3. **[027-A3]** Dado un contacto que se dio de baja (promociones por WhatsApp), cuando se registra otra vez por la landing, entonces queda aceptado otra vez: hay una
   fila nueva en su historial de consentimientos (la baja anterior no se toca) y el lead se guarda.
4. **[027-A4]** Dado el mismo `id_externo` dos veces, entonces la segunda devuelve el lead anterior con `SinCambios` y hay una sola fila de cada
   cosa; con ocho pedidos a la vez, también.
5. **[027-A5]** Dado un contacto con una oportunidad abierta en la marca, cuando se registra con otro `id_externo`, entonces se reusa la
   oportunidad (dos leads, 4 tareas) y queda una nota del sistema por cada registro nuevo, sin marcarla como atendida; con otra marca o con la anterior cerrada (aunque se cierre mientras llega el registro), se crea otra; ocho a la vez dejan una sola abierta.
6. **[027-A6]** Dadas dos empresas, entonces el mismo teléfono son dos contactos, `crm_app` de una no ve ni escribe el lead de la otra y una
   empresa inexistente o suspendida es `EmpresaNoDisponible`.
7. **[027-A7]** Dados datos inválidos (teléfono sin `+`, nombre de una letra, correo roto, `id_externo` vacío o larguísimo, pregunta repetida,
   valor con control, texto hostil), entonces `DatoInvalido` con su campo y no queda nada.
8. **[027-A8]** Dado un registro, entonces la auditoría de seguimiento y la de contactos tienen sus filas con actor `sistema` y ninguna trae
   el nombre, el teléfono, el correo, la IP, el texto del consentimiento ni las respuestas.
9. **[027-A9]** Dado un contacto con nombre, cuando la landing trae otro nombre, entonces no se pisa; un correo que es de otro contacto se ignora
   sin error y sin revelar de quién es.
10. **[027-A10]** Dado `crm_app` directo en la base, entonces no puede borrar ni corregir leads, respuestas ni consentimientos.
13. **[027-A13]** Dada una aceptación (o una baja) en curso sobre un contacto, cuando llega otra escritura de su historial de consentimientos, entonces
    espera el candado de la fila del contacto: la baja manual y la aceptación de una landing toman el mismo, y el historial queda en el orden en que se decidió.
14. **[027-A14]** Dada una aceptación que cubre varias finalidades y canales (lo que diga el texto de esa landing), entonces contactos guarda una fila del historial por
    cobertura, todas con la misma versión, texto e IP; las repetidas se guardan una vez, la misma prueba otra vez no repite filas y una lista vacía es
    `DatoInvalido{campo: "cubre"}` sin guardar nada, ni el contacto.
15. **[027-A15]** Dado un registro nuevo, entonces contactos busca o crea el contacto y guarda la aceptación en UNA sola transacción: si la aceptación falla no queda ni el
    contacto nuevo; y si contactos termina pero falla el guardado del lead, repetir con el mismo `id_externo` completa el registro sin duplicar contacto,
    aceptación, lead ni oportunidad.
16. **[027-A16]** Dado un registro con una marca de otra empresa o que no existe, entonces `DatoInvalido{campo: "marca_id"}` y no se guarda nada (ni el contacto);
    la marca de la propia empresa sí se acepta, también si está archivada. Además la base misma rechaza (clave foránea `leads_marca`) un lead con una marca inexistente o de otra empresa.
17. **[027-A17]** Dado un registro incompleto de una persona nueva, entonces queda su contacto, consentimiento, lead sin `completado_en`, oportunidad y cadencia
    (`Creado { completo: false }`); un formulario de Meta es siempre completo.
18. **[027-A18]** Dado un lead incompleto y el mismo `id_externo` completo, entonces se completa el mismo lead (`Completado`): respuestas nuevas (la última vale),
    `calificado`, `puntaje`, `completado_en`, nombre y correo sumados, cobertura nueva registrada, sin otro lead, oportunidad ni cadencia; un completo repetido o un
    incompleto tardío es `SinCambios`; y con OTRO teléfono u otra marca es `IdExternoDeOtroRegistro` sin guardar nada.
19. **[027-A19]** Dados un incompleto y un completo a la vez, o varios completos a la vez, entonces hay un lead, una oportunidad y exactamente un resultado que dice
    «quedó completo».
20. **[027-A20]** Dada la auditoría de un lead que nació incompleto y se completó, entonces hay una fila al crear y otra al completar, con actor `sistema` y sin datos
    personales; y `crm_app` solo puede cambiar `completado_en`, `calificado`, `puntaje` de un lead incompleto, y solo para completarlo, y `respuesta` de
    `lead_respuestas`.
21. **[027-A21]** Dado un registro, una aceptación o un lead impresos con `{:?}` (una traza o un error), entonces no aparecen el nombre, el teléfono, el correo, la IP, el
    texto del consentimiento, las respuestas, el id externo ni los identificadores de clic.
22. **[027-A22]** Dada una base con leads anteriores a la migración 0006, entonces quedan completos con la hora en que llegaron, no con la de la migración.

## Pendiente
- La ficha y la bandeja de seguimiento todavía no dicen si el lead de una oportunidad está incompleto: mostrarlo cambia sus DTO y el contrato OpenAPI, y no es solo aditivo
  y barato en esta pieza. Queda para una pieza aparte.
- `POST …/seguimiento/oportunidades` (crear a mano) acepta un `marca_id` sin comprobar que sea de la empresa: issue #51.

## Preguntas abiertas para el dueño (no se inventó ninguna regla)
1. **`calificado`, `puntaje`, `marca_id` y `completado_en`** no tenían columna en `leads` (migración 0006; `marca_id` es para que repetir un registro encuentre la oportunidad que
   alimentó). Ya están en `docs/bd/modelo.txt`, igual que `version_texto`, `texto` e `ip` de `consentimientos` (0004).
2. **Opción múltiple:** `lead_respuestas` tiene una fila por pregunta. Se guarda una opción por línea (los valores no pueden traer saltos de
   línea, así que no hay ambigüedad). Alternativa: cambiar la clave primaria para una fila por opción.
3. La idempotencia es por `(empresa, vía, id_externo)`, que es la restricción que ya tiene `leads`; no por `(empresa, id_externo)` a secas.

## Terminado
`scripts/verificar.sh` en 0, `scripts/e2e.sh` en 0, `aceptacion.sh` y `aceptacion.sh --seguridad` en 0; pruebas de los cinco tipos; las de
seguridad y las reglas, demostradas fallando; revisor (otro modelo) y verificador independiente.
