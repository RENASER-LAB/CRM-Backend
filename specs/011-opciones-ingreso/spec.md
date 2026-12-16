# Spec 011 · Opciones de ingreso (Google, segundo factor, recuperar contraseña)

**Estado:** en curso · **Fecha:** 2026-12-15 · **Rama:** `feature/opciones-ingreso` (sobre `feature/tema-keycloak`)

## Qué y por qué
El dueño eligió (2026-12-15, tras ver cómo lo hacen las grandes empresas: ingreso central con redirección) cuatro opciones
para el login del realm «crm» de Keycloak. Todo se configura en `deploy/local/keycloak/crm-realm.json` y en el tema
`crm`; el backend y el frontend no cambian. El backend ya enlaza la cuenta con la persona por **correo verificado** y no
crea personas del CRM al vuelo (spec 003): una cuenta de Google cualquiera entra a Keycloak pero no ve nada si su correo
no es el de una persona del CRM.

## Decisiones del dueño
1. **Continuar con Google**, con **cualquier** cuenta de Google (sin limitar dominio). «Trust email» activo. El dueño
   crea el cliente OAuth en Google Cloud (`guia-google.md`); el realm lee el id y el secreto de **variables de entorno**.
   Sin variables, el botón no aparece. Si el correo de Google ya existe como cuenta local: **no se enlaza solo** (la
   documentación oficial lo marca como hueco de seguridad); se pide confirmar y re-autenticarse.
2. **Segundo factor obligatorio** para las cuentas con contraseña: app autenticadora (OTP) con **códigos de respaldo**
   (Recovery Authentication Codes, desde Keycloak 26.3). Quien entra con Google usa el segundo factor de Google.
3. Cuentas con correo y contraseña **creadas por la empresa**: sin registro abierto.
4. **Recuperar contraseña:** la hace Keycloak, no el backend. SMTP leído de variables; en local, a Mailpit sin TLS; en
   producción, TLS obligatorio y credenciales por variables de entorno, nunca en el JSON.
5. Las cuentas de prueba del E2E (también con contraseña) siguen sirviendo: llevan un OTP de prueba conocido.
6. Mejoras del tema que pidió el frontend: formulario arriba en celular, placeholder del correo, errores anunciados por
   el lector de pantalla, y el botón de Google y las pantallas de OTP con el diseño del CRM.

## Requisitos
1. **[011-R1]** El realm tiene el proveedor `google` (`providerId: google`, «Trust email» activo, sin `hostedDomain`: cualquier
   cuenta). `enabled`, `clientId` y `clientSecret` salen de `${CRM_GOOGLE_ACTIVADO:false}`, `${CRM_GOOGLE_CLIENT_ID:sin-configurar}`
   y `${CRM_GOOGLE_CLIENT_SECRET:sin-configurar}`: sin variables el botón «Continuar con Google» no aparece en la página de
   login; con ellas aparece y lleva a `accounts.google.com` con el id de cliente de la variable. El secreto no está escrito en el JSON.
2. **[011-R1b]** Primer ingreso por un proveedor externo con el correo de una cuenta local que ya existe: no se enlaza solo.
   El proveedor usa el flujo `first broker login crm` (copia de `first broker login` con «Verify existing account by Email»
   desactivado y códigos de respaldo como alternativa en su 2FA): Keycloak pide confirmar y re-autenticarse con la
   contraseña de la cuenta (y su segundo factor). Si esa cuenta no tiene OTP, la re-autenticación también obliga a configurarlo (subflujo «first broker login crm Exigir OTP si no tiene»)
   antes de entregar el código. Con un correo sin cuenta local, entra directo y no se le pide el OTP de Keycloak. Si el proveedor manda `email_verified`, Keycloak respeta su valor (con «Trust email» activo), y el backend solo enlaza por correo verificado.
3. **[011-R2]** Toda cuenta con contraseña debe tener segundo factor para entrar: el realm usa el flujo `browser crm` (el
   ejemplo «2FA conditional workflow with OTP default» de la documentación): si la cuenta no tiene ningún segundo factor, el
   ingreso exige configurar el OTP y luego guardar 12 códigos de respaldo; si lo tiene, pide el código de la app y ofrece
   «Pruebe de otra manera» con los códigos de respaldo. Una cuenta nueva con solo la contraseña no recibe el código de
   autorización. La acción «Configure OTP» tiene «agregar códigos de respaldo» activo.
4. **[011-R3]** `registrationAllowed: false`: la página de login no ofrece registrarse y la página de registro no se muestra.
5. **[011-R4]** `resetPasswordAllowed: true` con SMTP leído de `${CRM_SMTP_HOST}`, `${CRM_SMTP_PUERTO:587}`, `${CRM_SMTP_DE}`,
   `${CRM_SMTP_SSL:false}`, `${CRM_SMTP_STARTTLS:true}`, `${CRM_SMTP_AUTH:true}`, `${CRM_SMTP_USUARIO}` y `${CRM_SMTP_CLAVE}`
   (siempre con valor por defecto: una variable sin definir y sin valor por defecto queda escrita como `${...}`). Por defecto
   exige TLS: STARTTLS en el 587, y Keycloak 26.8.2 pone `mail.smtp.starttls.required` (no baja a texto plano). Para SMTPS en
   el 465 se define `CRM_SMTP_SSL=true`, `CRM_SMTP_STARTTLS=false` y el puerto. Solo el compose y `keycloak-prueba.sh` lo
   apagan, hacia Mailpit. «¿Olvidaste tu contraseña?» es visible, el correo llega a Mailpit y se lee por su API y el enlace
   pide un OTP nuevo y la contraseña nueva. Esto vale también para una cuenta que no tiene OTP: el flujo
   `reset credentials` suma «Reset - Exigir OTP si no tiene» (OTP Form obligatorio si «Reset - Conditional OTP» no se ejecutó),
   así el correo no da entrada sin segundo factor. «Reset OTP» usa «Remove all»: tras recuperar queda UN solo OTP, el
   nuevo (se comprueba por la API de administración). Los códigos de respaldo viejos no se quitan.
6. **[011-R5]** Las cuentas `plataforma`, `rosa`, `juan` y `sinverificar` llevan una credencial OTP de prueba
   (`GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ`, el secreto de la prueba del RFC 4226, apéndice D). El realm usa el flujo `direct grant crm`:
   el password grant del cliente `crm-pruebas` pide ese código en el parámetro `totp` y a una cuenta SIN OTP le niega el
   acceso (401, sin token; con «OTP Form» REQUIRED Keycloak 26.8.2 daba un 500). `admin-cli` no tiene password grant en el
   realm «crm» (la administración va por el realm master). `crm-pruebas` y las cuentas de prueba son solo para local y el E2E.
   `scripts/e2e.sh` calcula el código con `python3 -I` y la biblioteca estándar. `sinverificar` sigue con el correo sin verificar.
   El realm activa la protección contra fuerza bruta (bloqueo temporal tras 5 fallos, espera de 1 min que crece hasta 15 min):
   el E2E comprueba que una cuenta con malos intentos queda bloqueada aunque después use la contraseña buena.
7. **[011-R6]** Tema `crm`: (a) en celular el formulario queda arriba, justo bajo el encabezado, y se centra desde 992 px;
   (b) el campo del correo trae `placeholder="Tu correo"` (sin dominio, por decisión del dueño, para probar en local); (c) el error de un campo va en `role="alert"`;
   (d) subtítulo bajo el título («Entra con tu correo de la empresa», o «Entra con Google o con tu correo de la empresa»
   si el realm tiene Google activo); (e) el botón «Continuar con Google», «Pruebe de otra manera», la lista de métodos, las
   pantallas de configurar el OTP (con QR), de ingresar el código y de códigos de respaldo, y los avisos, con el diseño
   del CRM, en claro y oscuro, sin recursos externos y sin barra de desplazamiento horizontal en celular;
   (f) todo el texto en tuteo, español de Perú (regla del dueño): `messages_es.properties` del tema `login` sobrescribe cada clave de
   Keycloak que use «usted» en las pantallas del realm, y el tema `email` «crm» (`emailTheme`, solo mensajes) hace lo mismo con los
   correos; «código de barras» pasa a «código QR» y «aplicación de identificación móvil» a «app autenticadora». El E2E comprueba
   varios de estos textos y que ninguna página ni correo recorridos diga «usted», «su cuenta», «Introduzca», «haga clic» ni «Pruebe»
   (se demostró fallando con un texto en usted).
8. **[011-R7]** `deploy/local/compose.yaml` suma Mailpit (`axllent/mailpit:v1.35.1`, buzón y API en `127.0.0.1:18470`) y pasa
   a Keycloak las variables del realm; `scripts/keycloak-prueba.sh` levanta Keycloak con su Mailpit en una red propia,
   acepta `VAR=valor` extra y se borra completo.
9. **[011-R8]** `guia-google.md` explica, paso a paso, cómo el dueño crea el cliente OAuth en Google Cloud (con las URL de
   retorno exactas para local) y cómo pasa las variables.

## Terminado
- `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` en 0.
- `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh` en 0. Su sección «Opciones de ingreso» (`scripts/e2e-ingreso.py`,
  solo biblioteca estándar) recorre Keycloak 26.8.2 real como un navegador y Mailpit v1.35.1 real, con una cuenta nueva
  creada por la API de administración: sin registro; Google ausente sin variables y presente con variables de mentira;
  OTP obligatorio y 12 códigos de respaldo; ingreso con el código de la app, un código malo y un código de respaldo;
  recuperar contraseña con el correo leído de la API de Mailpit; el primer ingreso por un proveedor externo falso (otro
  realm del mismo Keycloak, colgado del flujo `first broker login crm`) pide confirmar y re-autenticarse (contraseña y OTP)
  antes de enlazar, y una cuenta externa nueva entra sin OTP de Keycloak; una cuenta SIN OTP que recupera su contraseña por
  correo debe configurar el OTP antes de recibir el código de autorización; tras recuperar queda un solo OTP; el password
  grant niega a una cuenta sin OTP; `admin-cli` no tiene password grant; la fuerza bruta bloquea una cuenta con malos intentos.
- Capturas del login y de las pantallas de OTP, claro y oscuro, escritorio y celular, en `target/opciones-ingreso/`
  (Chromium sin cabeza de Playwright).

## Decisiones tomadas por el agente (el dueño las confirma)
- **Segundo factor por flujo, no por «acción por defecto».** Una acción requerida por defecto también se le pondría a una
  cuenta creada por Google al crearse en Keycloak y le pediría el OTP de Keycloak. El flujo solo se aplica a quien escribe
  contraseña.
- **Variable `CRM_GOOGLE_ACTIVADO`** además del id y el secreto: los placeholders no pueden decidir un `enabled`; sin el `true`
  explícito el botón no aparece aunque haya id y secreto.
- **Sin verificación por correo para enlazar** (solo re-autenticación): lo pidió el dueño («confirmar y re-autenticarse»).
  El flujo por defecto ofrece el correo como alternativa cuando hay SMTP; aquí se desactivó para que siempre sea la contraseña.
- **«Reset OTP» = quitar todos** (`action_on_otp_reset_flag: Remove all`). Por defecto es «Remove none» (el OTP viejo seguía
  valiendo junto al nuevo): la prueba falla con ese valor (se probó).
- **Fuerza bruta activa** con bloqueo temporal (no permanente): un atacante no puede dejar fuera para siempre a una persona.
  Valores: 5 fallos, +1 min por vez, máximo 15 min, reinicio a las 12 h.
- **Placeholder «Tu correo»**, sin dominio (decisión del dueño, 2026-12-15, para probar en local).
- **SMTP por defecto con STARTTLS obligatorio** (puerto 587) y credenciales vacías: en producción hay que definir `CRM_SMTP_HOST`,
  `CRM_SMTP_DE`, `CRM_SMTP_USUARIO` y `CRM_SMTP_CLAVE`; sin ellas el envío falla (el host por defecto es `smtp.invalid`).
  **Ojo:** el realm no puede impedir que alguien ponga `CRM_SMTP_SSL=false` y `CRM_SMTP_STARTTLS=false` a la vez (por ejemplo en el
  587 sin TLS): las credenciales irían en claro. Solo el compose y `keycloak-prueba.sh` lo hacen, hacia Mailpit.
- **Plantillas FreeMarker copiadas** en el tema: solo `field.ftl` (placeholder y `role="alert"`) y `login.ftl` (subtítulo), con
  el cambio anotado en su cabecera. La spec 009 decidió no copiar ninguna; estos dos cambios no se pueden hacer con CSS.
  Al subir de versión de Keycloak hay que recopiarlas (ver «Pendientes»).

## Límites conocidos (revisión de la 3.ª ronda, ninguno bloquea)
- **Enlace con Google antes del OTP:** Keycloak guarda el enlace antes de la acción «configurar OTP». Si alguien con la
  contraseña y un Google con ese correo abandona ese paso, la vez siguiente entra solo con Google. Es coherente con lo
  decidido: quien entra con Google usa el segundo factor de Google.
- **«Enviar correo de acciones» del administrador de Keycloak:** da una sesión sin pasar por los flujos. El CRM no la
  usa; no usarla desde la consola para las cuentas con contraseña.
- **Llaves de acceso (passkeys):** no están activadas ni registradas; si un día se activan, cuentan como segundo factor.
  Fijar explícitamente su política en el realm queda para cuando el dueño decida sobre passkeys.
- **Incidente I-001 del arnés en esta tarea:** la prueba «el OTP viejo ya no sirve» no podía fallar y pasó el
  verificador; la encontró el revisor. Mejora: regla en AGENTS.md, toda prueba de seguridad se demuestra fallando.

## Pendientes del dueño
- **Placeholder del correo con el dominio real:** hoy dice «Tu correo» (sin dominio). Con el dominio real se decide al ir a producción
  (`usernamePlaceholder` en `messages_es.properties`).
- **Orden del botón de Google** (hoy debajo del formulario, tras el divisor «o»): queda pendiente hasta producción.
- **Subtítulo de la pantalla de ingreso:** texto neutro puesto por el agente («Entra con Google o con tu correo de la
  empresa»); el exacto lo decide el dueño (`loginSubtitle` y `loginSubtitleSocial` en `messages_es.properties`).
- **Crear el cliente OAuth en Google Cloud** y ponerlo en las variables (`guia-google.md`). Para producción, URL de retorno
  de su dominio con HTTPS.
- **DECIDIDO por el dueño (2026-12-15): se queda así.** Quien controla el correo controla la cuenta: recuperar la
  contraseña por correo (SMTP, ya armado) reemplaza también el OTP (decisión: el
  correo es el último recurso, como en el flujo estándar de Keycloak). El reinicio **no quita los códigos de respaldo viejos**: si
  alguien los tenía anotados, siguen valiendo. Alternativas: exigir siempre el segundo factor (quitar «Reset - Conditional OTP»;
  entonces quien pierde el teléfono solo se recupera con los códigos) o que el administrador reinicie los códigos.
- **Sesiones abiertas antes de activar el 2FA:** una sesión SSO que ya existía entra sin OTP hasta que caduca (la cookie de
  sesión se acepta antes del flujo de contraseña). Al activar el 2FA en un realm con uso, cerrar las sesiones desde la
  consola de Keycloak.
- **Al subir de versión de Keycloak:** regenerar los flujos copiados del realm (`browser crm`, `first broker login crm`,
  `direct grant crm`, y los cambios en `reset credentials`: se copiaron de los flujos de 26.8.2) y recopiar las
  plantillas `field.ftl` y `login.ftl` del tema; la prueba E2E avisa si algo se rompe.
- **Keycloak en producción:** el realm importado trae `crm-pruebas` (password grant) y las cuentas de prueba: es solo para
  local, y no hay que desplegarlo con ellos.

## Nota de la ronda de arreglos
- Dejar «Reset OTP» como REQUIRED sin la condición (arreglo propuesto por el revisor) **no sirve**: para una cuenta sin OTP Keycloak
  responde «se requiere configuración de credencial» y la persona no puede ni recuperar la contraseña. Lo que funciona es el
  patrón de la documentación (ejemplo 3 de `conditions.adoc`): un subflujo condicional «sub-flow executed / not-executed» con
  el «OTP Form» obligatorio, que sí agrega «Configure OTP».
- `ResetOTP` (26.8.2, `services/.../authenticators/resetcred/ResetOTP.java`): `authenticate` siempre agrega `CONFIGURE_TOTP`; con
  «Remove all» borra los OTP guardados. `ValidateOTP` del direct grant (`.../directgrant/ValidateOTP.java`): usa siempre la
  credencial OTP por defecto y, con el paso obligatorio y sin OTP, lanza `AuthenticationFlowException` (500).

## Tuteo: de dónde salen los textos
Los textos por defecto son los de `theme/base/login/messages/messages_es.properties` y `theme/base/email/messages/messages_es.properties` de
Keycloak 26.8.2 (dentro de `org.keycloak.keycloak-themes-26.8.2.jar`; en el repositorio oficial, `themes/src/main/resources-community/...`).
Se sobrescribieron las claves que usan «usted» y están en las pantallas del realm: login, Google y su enlace, configurar e ingresar
el OTP, códigos de respaldo, «Prueba de otra manera», olvidé mi contraseña, cambiar contraseña, cuenta bloqueada, acceso denegado y errores.
Las claves de pantallas que el realm no usa (passkeys, dispositivos OAuth, organizaciones, borrar cuenta, Kerberos, consola) no se tocaron.

## Nota de la 3.ª ronda: otros caminos con contraseña
Se revisaron todos los autenticadores del realm que aceptan una contraseña: `auth-username-password-form` (flujo `browser crm`, con
su OTP obligatorio), `idp-username-password-form` (re-autenticación del primer ingreso externo: tenía el hueco, ya cerrado),
`reset-password` (flujo de recuperar: cerrado en la 2.ª ronda), `direct-grant-validate-*` (`direct grant crm`, siempre con OTP),
y `registration-password-action` (registro desactivado). Quedan `http-basic-authenticator` (flujo `saml ecp`) y
`docker-http-basic-authenticator` (flujo `docker auth`): solo los usan clientes SAML ECP o Docker, y el realm no tiene ninguno.
Las pruebas de seguridad de esta ronda se demostraron fallando: sin el subflujo, la cuenta sin OTP recibe el código de
autorización tras enlazar; con `bruteForceProtected: false`, una cuenta con contraseña y OTP buenos entra tras 6 intentos malos.

## Observaciones (no cambian lo anterior)
- Las cuentas que entran por Google quedan como usuarios de Keycloak aunque no sean personas del CRM; el backend no les da
  acceso, pero se acumulan. Limpiarlas o limitar el dominio es decisión del dueño.
- Tras recuperar la contraseña, Keycloak ofrece primero los códigos de respaldo (su credencial es más vieja que el OTP nuevo)
  y hay que usar «Pruebe de otra manera».
- La página del OTP (`login-config-totp.ftl`) tiene sus propios errores con `aria-live="polite"` y los avisos de página
  (`template.ftl`) no llevan `role`: no se copiaron más plantillas.
- El password grant de una cuenta sin OTP responde 401 con una página HTML («Acceso denegado»), no un JSON de OAuth: es el
  comportamiento de «Deny Access» en 26.8.2 y solo afecta al cliente de pruebas.
- No probado: Google real (sin cuenta de Google Cloud, no se puede), TLS real contra un SMTP real, y escanear el QR con una
  app autenticadora real (la prueba calcula el código del secreto que muestra la misma página).

## Referencias
Documentación oficial de Keycloak 26.8.2 (la web keycloak.org no se lee de forma automática: se leyó del repositorio oficial, en la etiqueta 26.8.2):
- Google como proveedor: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/identity-broker/social/google.adoc
- Primer ingreso por un proveedor (enlazar automático = hueco de seguridad; confirmar y re-autenticar): https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/identity-broker/first-login-flow.adoc
- Segundo factor obligatorio («Conditional 2FA sub-flow with OTP default»): https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/authentication/conditions.adoc
- Flujo `browser` y sus requisitos: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/authentication/flows.adoc
- Códigos de recuperación («Add recovery codes»): https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/authentication/recovery-codes.adoc
- Política OTP: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/authentication/otp-policies.adoc
- SMTP: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/realms/email.adoc
- Olvidé mi contraseña y «Reset - Conditional OTP»: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/login-settings/forgot-password.adoc
- Registro de usuarios: https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/users/con-user-registration.adoc
- Variables `${VAR}` en el JSON del realm: https://github.com/keycloak/keycloak/blob/26.8.2/docs/guides/server/importExport.adoc («Using Environment Variables within the Realm Configuration Files»). Comprobado: `${VAR:valor}` funciona y una variable sin valor por defecto queda escrita tal cual.
- Temas, plantillas y mensajes: https://github.com/keycloak/keycloak/blob/26.8.2/docs/guides/ui-customization/themes.adoc
- Código: formato de la credencial OTP en un realm importado (`secretData`, `credentialData`, `secretEncoding: BASE32`): https://github.com/keycloak/keycloak/blob/26.8.2/server-spi/src/main/java/org/keycloak/models/credential/OTPCredentialModel.java ; «Trust email» respeta `email_verified`: https://github.com/keycloak/keycloak/blob/26.8.2/services/src/main/java/org/keycloak/broker/oidc/OIDCIdentityProvider.java (`setEmailVerified`).
- Nombres reales de campos (`add-recovery-codes`, `flow_to_check`, `check_result`, `action_on_otp_reset_flag`, `smtpServer`, proveedor `google`) leídos de un Keycloak 26.8.2 desechable por su API de administración (`config-description`).
- Plantillas padre (`field.ftl`, `login.ftl`, `social-providers.ftl`, `select-authenticator.ftl`): dentro de `org.keycloak.keycloak-themes-26.8.2.jar` de la imagen `quay.io/keycloak/keycloak:26.8.2`.

Otras:
- Mailpit v1.35.1 (SMTP 1025, buzón 8025, API `/api/v1/messages`, `/api/v1/search`, `/api/v1/message/{id}`): https://github.com/axllent/mailpit/tree/v1.35.1 (`server/apiv1/routes.go`).
- Google, reglas de las URL de retorno: https://developers.google.com/identity/protocols/oauth2/web-server ; audiencia y estado de publicación: https://support.google.com/cloud/answer/15549945 ; clientes OAuth: https://support.google.com/cloud/answer/15549257
- TOTP: RFC 4226 (apéndice D, secreto de prueba) y RFC 6238.
