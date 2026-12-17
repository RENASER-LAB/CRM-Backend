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
- Lo que estaba en `docs/bd/modelo.txt` se usa tal cual; **no se inventan tablas**: lo que no cabe se anota como pregunta.

## Firmas (API pública)
```rust
// kernel: CampanaId, LeadId y PreguntaId (OportunidadId ya existía), con el patrón de ContactoId.

// seguimiento-api
pub enum ViaLead { Landing, FormularioMeta }
pub struct RegistroLanding {
    pub id_externo: String,                 // idempotencia: 1 a 200 caracteres, sin controles
    pub via: ViaLead,                       // landing | formulario_meta (el origen del lead)
    pub marca_id: MarcaId,
    pub campana_id: Option<CampanaId>,
    pub producto_id: Option<Uuid>,
    pub codigo_campana: Option<String>,
    pub nombre: String, pub telefono: String, pub correo: Option<String>,
    pub consentimiento: ConsentimientoLanding, // { version, texto, ip: Option<IpAddr>, otorgado }
    pub origen: OrigenLanding,              // utm_source/medium/campaign/content, ctwa_clid, fbclid, fbp, fbc
    pub respuestas: Vec<RespuestaLanding>,  // { pregunta_id: PreguntaId, valores: Vec<String> }
    pub calificado: Option<bool>, pub puntaje: Option<i32>,
}
pub struct LeadRegistrado { pub contacto: ContactoId, pub lead: LeadId, pub oportunidad: OportunidadId, pub nuevo: bool }
pub enum ErrorRegistro { SinConsentimiento, DatoInvalido { campo: &'static str }, EmpresaNoDisponible, Almacen(ErrorAlmacen) }
pub trait RegistrarDesdeLanding: Send + Sync {
    fn registrar(&self, empresa: EmpresaId, registro: RegistroLanding)
        -> impl Future<Output = Result<LeadRegistrado, ErrorRegistro>> + Send;
}

// contactos-api (operación nueva, sin actor)
pub struct AceptacionDeLanding { pub nombre: Option<String>, pub correo: Option<String>, pub version: String, pub texto: String, pub ip: Option<IpAddr> }
pub enum ErrorAceptacion { DatoInvalido { campo: &'static str }, ContactoNoExiste, EmpresaNoExiste, EmpresaSuspendida, Almacen(ErrorAlmacen) }
pub trait RegistrarAceptacionDeLanding: Send + Sync {
    fn registrar_aceptacion_de_landing(&self, empresa: EmpresaId, contacto: ContactoId, aceptacion: AceptacionDeLanding)
        -> impl Future<Output = Result<(), ErrorAceptacion>> + Send;
}
```
**`nuevo`** es `true` si esta llamada creó el lead y `false` si es la repetición de un `id_externo` ya registrado (también el que perdió
una carrera). La oportunidad puede ser una reusada aunque `nuevo` sea `true`.

## Requisitos
- **027-R1** `registrar` valida primero todo lo que recibe y no toca nada si algo falla: `id_externo`, nombre (2 a 120), correo
  válido, versión (1 a 40) y texto (1 a 2 000) del consentimiento, hasta 50 respuestas sin repetir pregunta, hasta 20 valores por respuesta (se cuentan antes de recorrerlos) y valores de 1 a 2 000 caracteres sin controles; el
  teléfono E.164 lo valida contactos. Falla con `DatoInvalido{campo}`.
- **027-R2** Sin `otorgado` el registro es `SinConsentimiento`: no se crea ni el contacto.
- **027-R3** Busca o crea el contacto por teléfono (`contactos-api`) y registra la aceptación con versión, texto, IP y la hora del
  servidor (finalidad `promociones`, canal `whatsapp`, fuente `landing`; la misma versión, texto e IP ya vigentes no se repiten). Si el
  último consentimiento de ese par es una baja, la aceptación es una fila nueva y la baja no se toca. Rellena el nombre solo si el contacto no tenía y
  suma el correo si no es de otro contacto; nunca pisa lo que ya había.
- **027-R4** Crea el lead (`origen` = la vía, `id_externo`, `campana_id`, `calificado`, `puntaje`, y en `datos_originales` el origen
  de la publicidad y el código de campaña, sin datos personales) con sus respuestas en `lead_respuestas` (una fila por pregunta; una
  opción múltiple va una por línea).
- **027-R5** Crea la oportunidad en `nuevo`, sin asesor y con su cadencia de cuatro tareas, o **reusa la abierta** de ese contacto
  y esa marca (sin duplicar su cadencia). Con otra marca, o con la anterior cerrada, crea otra.
- **027-R6** Idempotente por `(empresa, vía, id_externo)`: repetir devuelve lo mismo con `nuevo = false` y no crea contacto,
  consentimiento, lead, respuestas ni tareas de más, también con pedidos a la vez.
- **027-R7** Una empresa que no existe o está suspendida es `EmpresaNoDisponible`. Una empresa no ve ni toca lo de otra (seguridad
  por fila): el mismo teléfono en otra empresa es otro contacto.
- **027-R8** Todo lo de seguimiento (lead, respuestas, oportunidad, historial, cadencia y auditoría) se guarda en una sola
  transacción. Deja auditoría con actor `sistema` y sin nombre, teléfono, correo, IP, texto del consentimiento ni respuestas.

## Escenarios de aceptación
1. **[027-A1]** Dado un registro completo de una persona nueva, entonces queda su contacto (nombre y correo), su consentimiento con versión,
   texto e IP, su lead con origen `landing`, `calificado`, `puntaje` y respuestas, y una oportunidad `nuevo` con 4 tareas; `nuevo` es `true`.
2. **[027-A2]** Dado un registro sin `otorgado`, entonces `SinConsentimiento` y no existe ni el contacto.
3. **[027-A3]** Dado un contacto que se dio de baja (promociones por WhatsApp), cuando se registra otra vez por la landing, entonces queda aceptado otra vez: hay una
   fila nueva en su historial de consentimientos (la baja anterior no se toca) y el lead se guarda.
4. **[027-A4]** Dado el mismo `id_externo` dos veces, entonces la segunda devuelve lo mismo con `nuevo = false` y hay una sola fila de cada
   cosa; con ocho pedidos a la vez, también.
5. **[027-A5]** Dado un contacto con una oportunidad abierta en la marca, cuando se registra con otro `id_externo`, entonces se reusa la
   oportunidad (dos leads, 4 tareas); con otra marca o con la anterior cerrada, se crea otra; ocho a la vez dejan una sola abierta.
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
    la marca de la propia empresa sí se acepta.

## Preguntas abiertas para el dueño (no se inventó ninguna regla)
1. **Interesados necesita tablas que `docs/bd/modelo.txt` no tiene.** Una fila por contacto y evento (`etapa` datos o dia, `dia`, `clave` de la
   visita, `campana_codigo`, versión/texto/IP del consentimiento, UTM, los 7 estados `esperando, ofrecido, inscrito, descartado, retirado,
   suprimido, vencido`, `ultima_actividad`) y una por mensaje de interés (`estado`, `solicitud`, `intentos`, `debido_en`). Propuesta:
   `seguimiento.interesados` y `seguimiento.interes_mensajes`, con la forma de la V54 de Java. Tampoco existe `eventos` en `main` (spec 020).
2. **`calificado`, `puntaje` y `marca_id`** no tienen columna en `leads`. Se agregaron (migración 0006; `marca_id` es para que repetir un
   registro encuentre la oportunidad que alimentó aunque haya sido una que ya estaba abierta). Falta reflejarlo en `docs/bd/modelo.txt`,
   que es del dueño. La prueba del consentimiento también agrega `version_texto`, `texto` e `ip` a `contactos.consentimientos` (0004).
3. **Opción múltiple:** `lead_respuestas` tiene una fila por pregunta. Se guarda una opción por línea (los valores no pueden traer saltos de
   línea, así que no hay ambigüedad). Alternativa: cambiar la clave primaria para una fila por opción.
5. **Finalidad y canal:** la aceptación de la landing se guarda como `promociones` por `whatsapp`. ¿También `email`, o `recordatorios`?
6. **Oportunidad reusada:** hoy no deja una nota en su línea de tiempo cuando una persona se vuelve a registrar. ¿Se quiere?
7. **Asesor:** la oportunidad nace sin asesor (la toma quien maneje seguimiento, como en 018). ¿Se reparte por turno?
8. La idempotencia es por `(empresa, vía, id_externo)`, que es la restricción que ya tiene `leads`; no por `(empresa, id_externo)` a secas.

## Terminado
`scripts/verificar.sh` en 0, `scripts/e2e.sh` en 0, `aceptacion.sh` y `aceptacion.sh --seguridad` en 0; pruebas de los cinco tipos; las de
seguridad y las reglas, demostradas fallando; revisor (otro modelo) y verificador independiente.
