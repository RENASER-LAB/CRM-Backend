# Guía: crear el cliente OAuth de Google para «Continuar con Google»

Lo hace el dueño, una sola vez (spec 011-R1 y 011-R8). Al final se tienen tres cosas: el **id de cliente**, el **secreto** y
el aviso de que el botón está activo. El realm «crm» las lee de variables de entorno; el JSON no guarda ningún secreto.

> La consola de Google cambia de nombre y de lugar con frecuencia (hoy se llama *Google Auth Platform*). Si algo no coincide,
> la ayuda oficial está en https://support.google.com/cloud/answer/15549257 (clientes OAuth) y
> https://support.google.com/cloud/answer/15549945 (audiencia y publicación).

## 1. Proyecto y pantalla de consentimiento
1. Entra a https://console.cloud.google.com/ con la cuenta de Google de la empresa y crea un proyecto (por ejemplo «Renaser CRM»).
2. Abre **Google Auth Platform** (menú de la izquierda) y completa «Comenzar»: nombre de la aplicación, correo de soporte,
   **Audiencia: Externo** (así entra cualquier cuenta de Google; «Interno» solo deja entrar a un Google Workspace propio)
   y un correo de contacto.
3. Los permisos (scopes) son solo `openid`, `email` y `profile`: son los que Keycloak pide por defecto. Con solo esos tres,
   según la ayuda oficial de Google (*Manage App Audience*), las cuentas **no** tienen que estar en la lista de usuarios de
   prueba, no ven el aviso de «aplicación no verificada» y su autorización no caduca a los 7 días. No hace falta pasar la
   verificación de Google.

## 2. Crear el cliente
1. En **Google Auth Platform → Clientes → Crear cliente**.
2. **Tipo de aplicación: Aplicación web.** Nombre: «Keycloak CRM (local)».
3. **URI de redireccionamiento autorizados** (la URL de retorno exacta; Keycloak la arma con el proveedor `google` del realm `crm`):

   | Dónde | URI |
   |---|---|
   | Local (compose, puerto 18450) | `http://127.0.0.1:18450/realms/crm/broker/google/endpoint` |
   | Local, si abres Keycloak como `localhost` | `http://localhost:18450/realms/crm/broker/google/endpoint` |
   | Producción | `https://<tu-dominio-de-keycloak>/realms/crm/broker/google/endpoint` (HTTPS obligatorio) |

   Google exige HTTPS salvo en `localhost` y `127.0.0.1`, que están exentos (reglas de validación:
   https://developers.google.com/identity/protocols/oauth2/web-server). La URI debe coincidir letra por letra.
   Conviene un cliente distinto para producción.
4. **Crear.** Google muestra el **ID de cliente** (termina en `.apps.googleusercontent.com`) y el **secreto**. El secreto se
   muestra solo al crearlo: guárdalo en un gestor de contraseñas. No va a Git, ni al chat, ni al JSON del realm.

## 3. Pasarlos a Keycloak
Se leen del entorno de quien levanta Keycloak. En local, con Docker Compose, crea `deploy/local/.env` (el `.gitignore` ya
ignora `.env*`; no se sube):

```
CRM_GOOGLE_ACTIVADO=true
CRM_GOOGLE_CLIENT_ID=<el id de cliente>.apps.googleusercontent.com
CRM_GOOGLE_CLIENT_SECRET=<el secreto>
```

y levanta (o vuelve a crear) Keycloak. **El realm se importa solo la primera vez**, así que si ya estaba levantado hay que
borrar su contenedor antes: `docker compose -f deploy/local/compose.yaml up -d --force-recreate keycloak`.

- Sin `CRM_GOOGLE_ACTIVADO=true` el botón **no aparece** (aunque haya id y secreto). Es el estado por defecto.
- Con las tres variables, la página de login muestra «Continuar con Google».
- Se comprueba con `curl` a la página de login del cliente `crm-frontend` (debe contener `id="social-google"`) y, entrando con una cuenta
  de Google, con el correo de una persona del CRM (el backend enlaza por correo verificado). Una cuenta de Google cuyo correo
  no es de una persona del CRM entra a Keycloak pero el backend no le da acceso.

## 4. Qué pasa al entrar
- **Cuenta de Google nueva en el realm:** entra directo (no se le pide el OTP de Keycloak: usa el segundo factor de Google).
- **El correo de Google ya existe como cuenta con contraseña en el realm:** Keycloak **no** la enlaza solo. Pide confirmar y
  volver a escribir la contraseña de esa cuenta (y su código de la app). Es la defensa que la documentación oficial pide
  contra el enlace automático.
- La vez siguiente entra directo con Google.

## 5. Producción
Las mismas tres variables en el entorno del contenedor o del servicio de Keycloak (secretos del orquestador, no un archivo
en el repositorio), la URI de retorno de producción en el cliente de Google, y el SMTP con TLS (`CRM_SMTP_*`, ver la spec).
