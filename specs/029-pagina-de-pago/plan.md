# 029 · Plan técnico

**Estado:** aprobado por el dueño el 2026-12-17 (artifact https://claude.ai/artifact/LBXYn7D7qScMHxWnzVic1G), con sus respuestas de spec.md «Aclarado» 1 a 4. Va montado sobre la fase 5.

## 1. Dónde vive
En el módulo `ventas` (spec 020), que ya tiene pedidos, enlaces de pago, pagos y capturas. Sin módulo nuevo. Va después de la
fase 5 y montado sobre su rama mientras no esté en `main`.

## 2. Tablas (regla del dueño: solo las del diseño)
- **El código de la página es un `enlaces_pago`:** el diseño ya lo define como «enlace de cobro enviado» con monto, `url`,
  `id_externo` y `vence_en`. La `url` es la de nuestra página (`https://<dominio>/pagar/{codigo}`); `id_externo` guarda el
  código opaco (o su huella). Sin tabla nueva.
- **Los pagos por pasarela van a `pagos`** con su `via` y su `id_externo`. Hay que ampliar el CHECK de `via` con las pasarelas
  nuevas (diferencia con el diseño, anotada en la migración).
- **Los avisos de las pasarelas van a `webhooks_recibidos`** (del diseño; la crea la 024 en su bloque B1). Si la 029 llega
  antes, la crea ella con la misma forma.
- **Las pasarelas de cada empresa van a `integraciones`** (del diseño): `proveedor` (se amplía el CHECK), `id_externo` (el
  comercio) y `secreto_ref`.
- **Lo que falta y no cabe:** los datos públicos de los medios manuales (el número de Yape, el QR y las cuentas bancarias) y qué
  medios ofrece cada empresa o marca. Ver la pregunta 3.

## 3. Puerto de pasarelas
`ventas-application` define `Pasarela` (iniciar, verificar aviso, consultar, devolver) y `PasarelaManual` para Yape y
transferencia con captura. Cada pasarela real es un adaptador en `ventas-outbound` con su servidor falso para las pruebas y el
E2E. Sus crates (cliente HTTP: `reqwest`, ya aprobado; firmas HMAC: `hmac`, `sha2` y `hex`, aprobados en la 024) se piden por
pasarela si hacen falta más.

## 4. Rutas
- Públicas, sin sesión: `GET /pagar/{codigo}` (la página), `POST /pagar/{codigo}/captura` (cuerpo crudo, como la captura de la
  fase 5), y por pasarela `POST /pagar/{codigo}/{medio}` (iniciar) y `POST /webhooks/pagos/{pasarela}` (avisos).
- Con sesión: `POST …/pedidos/{id}/enlaces` ya existe y genera el enlace a la página; `…/ajustes/cobros` para que el
  Administrador elija los medios.

## 5. Página
La sirve el backend (HTML sencillo con el diseño de la marca), o la arma el frontend en una ruta pública que lee
`GET /v1/pagar/{codigo}`. Ver la pregunta 4. Se le muestra al dueño antes de darla por hecha.

## 6. Bloques
- **B1:** página, código en `enlaces_pago`, medios manuales (Yape y transferencia) con captura desde la página, ajustes de
  cobro, tope público, pruebas y E2E.
- **B2:** Niubiz (tarjeta, Yape con código y CIP) contra un Niubiz falso; con el sandbox real solo con credenciales del dueño.
- **B3 en adelante:** una pasarela por bloque (las que elija el dueño).

## 7. Preguntas para el dueño (recomendada primero)
1. **Medios del primer bloque:** (a) Yape y transferencia con captura desde la página; (b) también efectivo en un agente.
2. **Pasarelas siguientes y orden:** (a) Niubiz primero, porque ya la usa el compañero y cubre tarjeta, Yape y CIP en Perú;
   después Mercado Pago (Latinoamérica) y Stripe o PayPal (internacional); (b) otro orden.
3. **Dónde se guardan los datos de cobro (número de Yape, QR, cuentas bancarias) y qué medios ofrece cada uno:** (a) en
   `integraciones`, sumando una columna `datos jsonb` con lo público y `medios text[]`; (b) en `recursos` (de la 024) como un
   tipo más; (c) una tabla nueva `cuentas_cobro` como la del compañero. ¿Por empresa o por marca?
4. **Quién dibuja la página:** (a) el frontend (`crm-prototipo`), con una ruta pública que lee la API: un solo lugar para el
   diseño; (b) el backend, con HTML propio.
5. **Cuánto dura un enlace de pago:** (a) hasta el límite de pago de la inscripción; (b) 24 horas, como el compañero.
6. **Cuentas de prueba:** ¿tienes afiliación a Niubiz con credenciales de sandbox? Sin ellas, B2 se prueba solo contra un falso.
