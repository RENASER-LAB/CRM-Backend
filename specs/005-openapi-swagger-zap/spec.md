# Especificación: Contrato OpenAPI, Swagger y escáner de seguridad ZAP

**Rama**: `feature/openapi-swagger-zap` (sale de `feature/login-keycloak`)

**Creada**: 2026-12-15

**Estado**: Decidida por el dueño (2026-12-15)

**Pedido**: el dueño quiere (1) documentar los endpoints con Swagger y (2) un escáner de seguridad que pruebe la API.
Decisiones suyas, ya tomadas:
- El contrato OpenAPI se **escribe a mano**, sin crates nuevos (utoipa no). Va en JSON (`docs/api/openapi.json`,
  OpenAPI 3.1) porque `serde_json` ya está aprobado y no hay crate de YAML aprobado.
- Swagger UI corre como contenedor Docker en `deploy/local/compose.yaml`, con la imagen oficial `swaggerapi/swagger-ui`
  en versión fija, solo en `127.0.0.1` y en un puerto propio. El servicio también sirve el contrato en
  `GET /openapi.json`, sin token y fuera de `/v1` (el contrato no es secreto).
- El escáner es OWASP ZAP (`ghcr.io/zaproxy/zaproxy:2.17.1`, `zap-api-scan.py -f openapi`, escaneo activo), **solo**
  contra el servicio local de prueba, nunca producción. Alertas de riesgo medio o alto hacen fallar; las bajas quedan
  en el reporte.

## Requisitos

1. **Contrato.** `docs/api/openapi.json` describe las 13 rutas protegidas de empresas y usuarios, más `GET /salud`,
   `GET /listo` y `GET /openapi.json`: parámetros, cuerpos, respuestas con sus códigos reales (200, 201 con `Location`,
   204, 400, 401, 403, 404, 409, 413, 415, 422, 500 y 503), seguridad `bearer` y el error común
   `{"error": {"codigo", "mensaje", "campo"}}` (`platform/src/http.rs`). Las tres rutas de servicio llevan `security: []`.
2. **El contrato y el código no se separan.** Una prueba (`apps/api/tests/contrato.rs`) falla si una operación del
   contrato no existe en el servicio (sin token, las de `/v1` responden 401 y `salud`, `listo` y `openapi.json`
   responden 2xx; nunca 404 ni 405) o si un `.route(` del código no está en el contrato. Falla también si el contrato
   tiene un `$ref` roto.
3. **`GET /openapi.json`** responde, sin token, exactamente el archivo `docs/api/openapi.json` (embebido con
   `include_str!`), con `content-type: application/json`.
4. **Swagger UI** (`deploy/local/compose.yaml`, servicio `swagger-ui`) muestra el contrato en `127.0.0.1:18460`.
   El puerto es nuevo: otros proyectos usan 5433, 5434, 8080, 4200, 15450 y 18450.
5. **ZAP.** `scripts/seguridad.sh <url-base> <token-admin> [<empresa-id> <usuario-id> <rol-id>]` corre ZAP en Docker contra el contrato, con la cabecera
   `Authorization: Bearer <token>` en todos los pedidos, y sale distinto de 0 si hay alertas de riesgo medio o alto.
   Deja los reportes (HTML y JSON) en `target/seguridad/` y muestra cuántas alertas hay por riesgo. No usa reglas de
   «ignorar»: si encuentra algo real, se arregla o se reporta. Solo escanea `127.0.0.1` o `localhost`. Los ids son
   opcionales: con ellos ZAP usa una empresa, una persona y un rol que existen en vez de los ejemplos del contrato (con
   los de ejemplo casi todo sería 404 y el escaneo no probaría nada); el contrato lleva ejemplos de UUID válidos para
   que ZAP no mande el nombre del parámetro como valor (400 en todo).
6. **`scripts/e2e.sh`** llama a `scripts/seguridad.sh` con el servicio arriba, un token nuevo del usuario `plataforma` y
   una empresa, una persona y un rol creados solo para ZAP; así el CI lo corre solo. Falla si el token deja de servir
   durante el escaneo (los pedidos siguientes serían 401 y no probarían nada). Después de ZAP, el E2E sigue revisando que el registro del servicio no tenga `ERROR` ni pánicos.
7. **[005-R7]** Toda respuesta del servicio lleva `X-Content-Type-Options: nosniff` (issue #8): las buenas, los errores, el 404 y el
   405, los que ponen las capas (tiempo, tope de cuerpo, pánico, JSON roto), `/v1/bot`, `salud`, `listo`, `openapi.json` y el
   preflight de CORS. Lo pone `plataforma::http::con_capas` (y `con_cors` por fuera de CORS) con `SetResponseHeaderLayer` de
   `tower-http`, activando su `feature` `set-header`, que no trae dependencias nuevas (`set-header = []` en tower-http 0.7.1). El E2E
   lo comprueba con `curl` y ZAP deja de dar la alerta «X-Content-Type-Options Header Missing».

## Fuera de alcance
- Probar la API con «Try it out» desde Swagger UI: pedir desde otro origen necesita CORS y el servicio no lo tiene
  (no está decidido). Swagger UI queda como documentación.
- ZAP contra producción, o contra el frontend.
- Generar código cliente desde el contrato.

## Cómo se comprueba

| Requisito | Comando | Qué debe pasar |
|---|---|---|
| 1, 2 y 3 | `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` | `cargo test` corre `contrato.rs` (contra PostgreSQL de prueba) y todo sale en 0 |
| 4 | `docker compose -f deploy/local/compose.yaml up -d swagger-ui` y `curl -s http://127.0.0.1:18460/` | la página de Swagger UI responde 200 y carga `openapi.json` |
| 5 y 6 | `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh` | el paso «Seguridad (ZAP)» sale en 0, hay reporte en `target/seguridad/` y el E2E termina en 0 |

## Documentación oficial usada (no inventar)
- OpenAPI 3.1.0: https://spec.openapis.org/oas/v3.1.0
- Swagger UI en Docker (imagen, `SWAGGER_JSON`, `PORT`): https://github.com/swagger-api/swagger-ui/blob/master/docs/usage/installation.md
  Imagen `swaggerapi/swagger-ui:v5.36.0` (Docker Hub; también `docker.swagger.io/swaggerapi/swagger-ui`).
- ZAP, escaneo de API (opciones `-t`, `-f`, `-J`, `-r`, `-I`, `-O`, `-z`, códigos de salida): https://www.zaproxy.org/docs/docker/api-scan/
- ZAP en Docker (`-v $(pwd):/zap/wrk/:rw`, imágenes): https://www.zaproxy.org/docs/docker/about/
- ZAP Replacer (agregar una cabecera a todos los pedidos; tipo «Request Header»): https://www.zaproxy.org/docs/desktop/addons/replacer/
  Las claves `replacer.full_list(N).description|enabled|matchtype|matchstr|regex|replacement` salen de
  https://github.com/zaproxy/zap-extensions/blob/main/addOns/replacer/src/main/java/org/zaproxy/zap/extension/replacer/ReplacerParam.java
  (`matchtype` se lee con `MatchType.valueOf`, p. ej. `REQ_HEADER`).
- `-z` se parte con `shlex.split` en `zap_common.py` de la imagen 2.17.1 (`add_zap_options`): un valor entre comillas
  simples dentro de `-z` llega entero a ZAP.

## Decisiones del agente por confirmar con el dueño
- Puerto de Swagger UI: 18460.
- El contrato sale con `servers: http://127.0.0.1:3700` (el puerto por defecto de `CRM_DIRECCION`); ZAP lo reemplaza con
  `-O <url-base>`.
- El token se pasa a ZAP por línea de comandos (`-z`): es un token de la cuenta de prueba, de 5 minutos, del Keycloak
  desechable del E2E. El escaneo dura cerca de un minuto; `seguridad.sh` comprueba que el token siga sirviendo al final.
- ZAP corre con `-silent` (no busca ni instala complementos al arrancar): así el escaneo depende solo de la imagen
  fijada 2.17.1 y no de lo que publiquen ese día. Y con `--network host` para ver el `127.0.0.1` de la máquina.
- El criterio «medio o alto falla» lo aplica `seguridad.sh` leyendo el JSON de ZAP (`riskcode` 2 o 3), no un archivo de
  reglas de ZAP: así no hay una lista de reglas puestas en «ignorar» ni en «avisar».
