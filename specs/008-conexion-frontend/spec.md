# Spec 008 · Conexión del frontend (CORS y cliente de Keycloak)

**Estado:** implementada · **Fecha:** 2026-12-15 · **Rama:** `feature/conexion-frontend`

## Qué y por qué
El frontend (`../crm-prototipo`, Next.js) deja sus datos de prueba y llama a esta API desde el navegador. Decidido por
el dueño (en la sesión del frontend): `oidc-client-ts`, cliente público con Authorization Code + PKCE, origen
`http://localhost:3000`, y login en la página de Keycloak con el diseño del CRM (tema del realm: pendiente, aparte).
Elegido aquí: CORS en el backend (no proxy de Next), porque con `oidc-client-ts` el token vive en el navegador y este
llama directo a la API.

## Requisitos
1. **[008-R1]** El preflight `OPTIONS` desde un origen de `CRM_ORIGENES_CORS` se responde con permiso, antes de exigir
   sesión; los métodos son los del contrato `docs/api/openapi.json` (GET, POST, PUT, PATCH y DELETE; issue #57) y las
   cabeceras `authorization`, `content-type` y `x-request-id`. Esta última identifica los reintentos de un pedido de publicaciones (#106).
2. **[008-R2]** Un origen que no está en la lista no recibe permiso; sin la variable, ninguno (se niega por defecto).
3. **[008-R3]** El navegador puede leer `Location` y `x-request-id`.
4. **[008-R4]** `CRM_ORIGENES_CORS` rechaza `*`, comodines, barras finales y lo que no sea `http(s)://` al arrancar.
5. **[008-R5]** El realm tiene el cliente público `crm-frontend`: solo flujo de código con PKCE S256 obligatorio,
   redirect `http://localhost:3000/auth/callback`, sin password grant y con el mapper de audiencia a `crm-backend`.

6. **[008-R6]** `GET /v1/yo` dice quién entró (`usuario_id`, `null` si la cuenta no es persona del CRM), si es
   admin-plataforma y sus membresías (`empresa_id`, `rol`, `activa`), para que el frontend mande a cada persona a su
   espacio. Sale del actor de la sesión, sin consultar la base; sin sesión, 401. Lo pidió el frontend. Las membresías
   van ordenadas por empresa. `activa` es el estado de la membresía, no el de la empresa: una empresa suspendida con
   membresía activa aparece igual, y sus rutas responden 404.

## Terminado
`scripts/verificar.sh` en 0 (`platform/tests/cors.rs`, la configuración y la prueba de integración de `/v1/yo`) y
`scripts/e2e.sh` en 0 (preflight real del frontend y de un origen ajeno, y `/v1/yo` con el token real de Rosa). 008-R5 probado contra Keycloak 26.8.2 real: con PKCE responde 200, sin PKCE lo
rechaza, un redirect ajeno da 400 y el password grant da `unauthorized_client`.

## Plan y tarea de la corrección #106

El responsable de la rama `fix/106-cors-id-pedido` reproduce el POST de publicaciones con `OPTIONS` en
`platform/tests/cors.rs` y `scripts/e2e.sh`. Amplía solo la lista de cabeceras de
[CorsLayer::allow_headers](https://docs.rs/tower-http/0.7.1/tower_http/cors/struct.CorsLayer.html#method.allow_headers).
Se exige la lista exacta de 008-R1, conservando las negativas de 008-R2 y la lectura de 008-R3.
Aplican las dos comprobaciones de «Terminado».

## Referencias
- tower-http 0.7.1, `cors` (feature sin dependencias: `cors = []`): `~/.cargo/registry/src/.../tower-http-0.7.1/src/cors/`.
- Atributos del cliente (`pkce.code.challenge.method`, `post.logout.redirect.uris`) leídos del cliente
  `security-admin-console` de Keycloak 26.8.2 por su API de administración.
