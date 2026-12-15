#!/usr/bin/env bash
# E2E: levanta PostgreSQL 18, dos Keycloak de prueba (uno sin variables de Google y otro con variables de mentira) con
# su Mailpit, y otro Mailpit para el correo del CRM; arranca el servicio de verdad y le hace pedidos HTTP reales con
# curl y tokens reales de Keycloak, como lo haría el frontend. Comprueba por la API de Mailpit que el correo del caso real
# (avisar a la persona que agregan a una empresa) llegó. Al final revisa el registro del servicio: un ERROR o un pánico
# hace fallar.
# Nunca apunta a producción. Sale con 0 solo si todo pasa. Deja el registro en target/e2e/servicio.log.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }

BD="crm-bd-e2e-$$"
KC="crm-kc-e2e-$$"
KCG="crm-kcg-e2e-$$"   # el mismo realm, con «Continuar con Google» activo (variables de mentira)
MP="crm-mp-e2e-$$"
REGISTRO=target/e2e/servicio.log
mkdir -p target/e2e
PID=""
limpiar() {
  [[ -n $PID ]] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null
  scripts/bd-prueba.sh borrar "$BD"
  scripts/keycloak-prueba.sh borrar "$KC"
  scripts/keycloak-prueba.sh borrar "$KCG"
  scripts/mailpit-prueba.sh borrar "$MP"
}
trap limpiar EXIT

{ read -r URL_BD; read -r URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
{ read -r SMTP_PUERTO; read -r MAILPIT; } < <(scripts/mailpit-prueba.sh levantar "$MP")
SALIDA_KC=$(scripts/keycloak-prueba.sh levantar "$KC")
REALM=${SALIDA_KC%%$'\n'*}; BUZON=${SALIDA_KC##*$'\n'}
SALIDA_KCG=$(scripts/keycloak-prueba.sh levantar "$KCG" CRM_GOOGLE_ACTIVADO=true CRM_GOOGLE_CLIENT_ID=id-de-mentira.apps.googleusercontent.com CRM_GOOGLE_CLIENT_SECRET=secreto-de-mentira)
REALM_GOOGLE=${SALIDA_KCG%%$'\n'*}
OIDC=$REALM/protocol/openid-connect
PUERTO=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
cargo build -q --locked -p crm-api
# El correo va a Mailpit, sin TLS: es el modo «local», que solo acepta un host de loopback.
CORREO=(CRM_SMTP_MODO=local CRM_SMTP_HOST=127.0.0.1 CRM_SMTP_PUERTO="$SMTP_PUERTO" CRM_SMTP_REMITENTE="CRM Renaser <crm@renaser.pe>")
# El servicio no arranca con un correo mal configurado: modo local con un host que no es de esta máquina.
if env DATABASE_URL=$URL_BD DATABASE_URL_MIGRACIONES=$URL_MIGRACIONES CRM_DIRECCION=127.0.0.1:0 RUST_LOG=info \
  KEYCLOAK_EMISOR=$REALM KEYCLOAK_INTROSPECCION=$OIDC/token/introspect KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=x \
  "${CORREO[@]}" CRM_SMTP_HOST=smtp.ejemplo.pe ./target/debug/crm-api >target/e2e/arranque-malo.log 2>&1; then
  ARRANQUE_MALO=0
else
  ARRANQUE_MALO=1
fi
env DATABASE_URL=$URL_BD DATABASE_URL_MIGRACIONES=$URL_MIGRACIONES CRM_DIRECCION=127.0.0.1:$PUERTO RUST_LOG=info \
  KEYCLOAK_EMISOR=$REALM KEYCLOAK_INTROSPECCION=$OIDC/token/introspect \
  KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=solo-desarrollo-crm-backend CRM_ORIGENES_CORS=http://localhost:3000 "${CORREO[@]}" \
  ./target/debug/crm-api >"$REGISTRO" 2>&1 &
PID=$!
API=http://127.0.0.1:$PUERTO
for _ in $(seq 1 60); do curl -sf "$API/listo" -o /dev/null && break; sleep 0.5; done

FALLAS=0
# Segundo factor de las cuentas de prueba del realm (RFC 4226, apéndice D). Keycloak no deja usar dos veces el mismo código
# de la ventana de 30 s: scripts/e2e-ingreso.py usa la ventana siguiente (+1) con la cuenta «juan».
# codigo_otp [DESFASE] → código TOTP de las cuentas de prueba (lo calcula scripts/codigo-otp.sh)
codigo_otp() { scripts/codigo-otp.sh "${1:-0}"; }
# sesion USUARIO VARIABLE → pide un token real a Keycloak (cliente de pruebas «crm-pruebas», con la clave y el código
# OTP de la cuenta, que es obligatorio) y lo deja en VARIABLE; el refresh queda en VARIABLE_REFRESCO, para cerrar la sesión.
sesion() {
  local r; r=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d "username=$1" -d password=solo-pruebas -d "totp=$(codigo_otp)" "$OIDC/token")
  printf -v "$2" '%s' "$(jq -r .access_token <<<"$r")"
  printf -v "${2}_REFRESCO" '%s' "$(jq -r .refresh_token <<<"$r")"
}
# pedir_como TOKEN MÉTODO RUTA [JSON] → deja el estado en $ESTADO y el cuerpo en $CUERPO; TOKEN vacío = sin token
pedir_como() {
  local token=$1; shift
  local args=(-s -o target/e2e/cuerpo.json -w '%{http_code}' -X "$1" "$API$2")
  [[ -n $token ]] && args+=(-H "authorization: Bearer $token")
  [[ $# -ge 3 ]] && args+=(-H 'content-type: application/json' -d "$3")
  ESTADO=$(curl "${args[@]}"); CUERPO=$(cat target/e2e/cuerpo.json)
}
# pedir MÉTODO RUTA [JSON] → como admin-plataforma
pedir() { pedir_como "$ADMIN" "$@"; }
sesion plataforma ADMIN
esperar() { # esperar DESCRIPCIÓN ESTADO_ESPERADO [FILTRO_JQ VALOR_ESPERADO]
  local ok=1
  [[ $ESTADO == "$2" ]] || ok=0
  if [[ $# -ge 4 && $ok -eq 1 ]]; then [[ $(jq -r "$3" <<<"$CUERPO") == "$4" ]] || ok=0; fi
  if [[ $ok -eq 1 ]]; then echo "  ✔ $1"; else echo "  ✘ $1 (estado $ESTADO, cuerpo $CUERPO)"; FALLAS=$((FALLAS+1)); fi
}

# correos_para DIRECCIÓN [ESPERA_S] → deja en $CORREOS el JSON de los correos que Mailpit recibió para esa dirección. Espera
# hasta ESPERA_S segundos (20 por defecto) a que llegue al menos uno: el trabajador revisa la cola cada pocos segundos.
correos_para() {
  local espera=${2:-20} n=0
  for _ in $(seq 1 "$espera"); do
    CORREOS=$(curl -s -G --data-urlencode "query=to:$1" "$MAILPIT/api/v1/search")
    n=$(jq -r '.messages_count' <<<"$CORREOS")
    [[ $n -ge 1 ]] && return
    sleep 1
  done
}

echo "Arranque"
[[ $ARRANQUE_MALO -eq 1 ]] && grep -q "loopback" target/e2e/arranque-malo.log \
  && echo "  ✔ modo local con un host que no es de esta máquina: no arranca" \
  || { echo "  ✘ el modo local aceptó un host que no es de loopback"; FALLAS=$((FALLAS+1)); }
echo "Empresas"
pedir GET /salud; esperar "salud responde" 204
SLUG="e2e-$RANDOM$RANDOM"
pedir POST /v1/empresas "{\"nombre\":\"Escuela Renaser\",\"slug\":\"$SLUG\",\"ruc\":\"20$(printf %09d $RANDOM$RANDOM | cut -c1-9)\"}"
esperar "crear empresa (activa, Lima, versión 1)" 201 '"\(.estado) \(.zona_horaria) \(.version)"' "activa America/Lima 1"
EMP=$(jq -r .id <<<"$CUERPO")
pedir POST /v1/empresas "{\"nombre\":\"Otra\",\"slug\":\"$SLUG\"}"; esperar "slug repetido es 409" 409 .error.codigo ya_existe
pedir POST /v1/empresas '{"nombre":"X","slug":"ab"}'; esperar "dato inválido dice el campo" 422 .error.campo nombre
pedir PATCH "/v1/empresas/$EMP" '{"version":1,"nombre":"Escuela Renaser SAC"}'; esperar "editar sube la versión" 200 .version 2
pedir PATCH "/v1/empresas/$EMP" '{"version":1,"nombre":"Otra vez"}'; esperar "versión vieja es conflicto" 409 .error.codigo conflicto_version
pedir GET "/v1/empresas?limite=1"; esperar "lista por páginas" 200 '.datos | length' 1
echo "Usuarios"
pedir GET "/v1/empresas/$EMP/roles"; esperar "5 roles base" 200 'length' 5
ROL=$(jq -r '.[] | select(.nombre=="Marketing") | .id' <<<"$CUERPO")
OTRO=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"Ana.Torres@Renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$ROL\"}"
esperar "agregar persona (correo en minúsculas)" 201 .correo ana.torres@renaser.pe
USU=$(jq -r .usuario_id <<<"$CUERPO")
echo "Correo (Mailpit)"
correos_para ana.torres@renaser.pe
ID_CORREO=$(jq -r '.messages[0].ID' <<<"$CORREOS")
MENSAJE=$(curl -s "$MAILPIT/api/v1/message/$ID_CORREO")
[[ $(jq -r '.messages_count' <<<"$CORREOS") == 1 ]] && echo "  ✔ a la persona agregada le llegó un correo" || { echo "  ✘ no llegó el correo a ana.torres@renaser.pe: $CORREOS"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.Subject' <<<"$MENSAJE") == "Te agregaron a Escuela Renaser SAC en el CRM de Renaser" ]] && echo "  ✔ el asunto nombra a la empresa" || { echo "  ✘ asunto inesperado: $(jq -r '.Subject' <<<"$MENSAJE")"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.From.Address' <<<"$MENSAJE") == crm@renaser.pe && $(jq -r '.To[0].Address' <<<"$MENSAJE") == ana.torres@renaser.pe ]] && echo "  ✔ del remitente configurado a la persona" || { echo "  ✘ remitente o destinatario inesperados"; FALLAS=$((FALLAS+1)); }
jq -e '.Text | contains("Hola Ana Torres") and contains("Marketing")' <<<"$MENSAJE" >/dev/null && echo "  ✔ el texto saluda por el nombre y dice el rol" || { echo "  ✘ texto inesperado: $(jq -r '.Text' <<<"$MENSAJE")"; FALLAS=$((FALLAS+1)); }
echo "Usuarios (sigue)"
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"ana.torres@renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$ROL\"}"
esperar "dos veces en la misma empresa es 409" 409 .error.codigo ya_existe
pedir PATCH "/v1/empresas/$EMP/usuarios/$USU" "{\"version\":1,\"rol_id\":\"$OTRO\"}"; esperar "cambiar rol" 200 .rol.nombre Gerencia
pedir POST "/v1/empresas/$EMP/usuarios/$USU/suspender"; esperar "suspender membresía" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios/$USU/activar"; esperar "reactivar membresía" 200 .estado activa
pedir POST "/v1/empresas/$EMP/suspender"; esperar "suspender empresa" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"luis@renaser.pe\",\"nombre\":\"Luis Paredes\",\"rol_id\":\"$ROL\"}"
esperar "empresa suspendida no acepta cambios" 409 .error.codigo empresa_suspendida
pedir GET "/v1/empresas/$EMP/usuarios"; esperar "pero se puede leer" 200 '.datos | length' 1

echo "Login con Keycloak"
pedir_como "" GET /v1/empresas; esperar "sin token es 401" 401 .error.codigo no_autenticado
pedir_como "no-es-un-token" GET /v1/empresas; esperar "token falso es 401" 401 .error.codigo no_autenticado
pedir_como "" GET /salud; esperar "salud no pide token" 204
pedir POST /v1/empresas "{\"nombre\":\"Consultora Renaser\",\"slug\":\"e2e-login-$RANDOM$RANDOM\"}"; esperar "admin-plataforma crea empresa" 201
LOG=$(jq -r .id <<<"$CUERPO")
pedir POST /v1/empresas "{\"nombre\":\"Ajena\",\"slug\":\"e2e-ajena-$RANDOM$RANDOM\"}"; AJENA=$(jq -r .id <<<"$CUERPO")
pedir GET "/v1/empresas/$LOG/roles"
ADM=$(jq -r '.[] | select(.nombre=="Administrador") | .id' <<<"$CUERPO")
GER=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"rosa@renaser.pe\",\"nombre\":\"Rosa Quispe\",\"rol_id\":\"$ADM\"}"; esperar "agrega a su primer Administrador" 201
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"juan@renaser.pe\",\"nombre\":\"Juan Pérez\",\"rol_id\":\"$GER\"}"; esperar "y a alguien de Gerencia" 201
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"sinverificar@renaser.pe\",\"nombre\":\"Sin Verificar\",\"rol_id\":\"$ADM\"}"; esperar "y a alguien sin correo verificado" 201
sesion rosa ROSA; sesion juan JUAN; sesion sinverificar SINV
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "Rosa entra y ve su empresa" 200 .id "$LOG"
pedir_como "$ROSA" GET /v1/yo; esperar "yo: Rosa es Administrador de su empresa" 200 '.membresias[] | select(.empresa_id=="'"$LOG"'") | .rol' Administrador
pedir_como "$ROSA" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"luis@renaser.pe\",\"nombre\":\"Luis Paredes\",\"rol_id\":\"$GER\"}"
esperar "el Administrador agrega personas" 201
pedir_como "$ROSA" GET /v1/empresas; esperar "listar todas las empresas es 403" 403 .error.codigo sin_permiso
pedir_como "$ROSA" GET "/v1/empresas/$AJENA"; esperar "una empresa ajena es 404" 404
pedir_como "$JUAN" GET "/v1/empresas/$LOG/usuarios"; esperar "Gerencia ve a las personas" 200 '.datos | length' 4
pedir_como "$JUAN" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"eva@renaser.pe\",\"nombre\":\"Eva Ríos\",\"rol_id\":\"$GER\"}"
esperar "Gerencia no agrega personas (403)" 403 .error.codigo sin_permiso
pedir_como "$SINV" GET "/v1/empresas/$LOG"; esperar "sin correo verificado no se enlaza (404)" 404
curl -s -o /dev/null -d client_id=crm-pruebas -d "refresh_token=$ROSA_REFRESCO" "$OIDC/logout"
sleep 16
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "sesión cerrada en Keycloak deja de servir en menos de 30 s" 401

echo "Correo: sin duplicados"
sleep 7  # dos vueltas del trabajador: si hubiera un envío de más, ya habría llegado
TOTAL=$(curl -s "$MAILPIT/api/v1/messages" | jq -r .messages_count)
[[ $TOTAL -eq 5 ]] && echo "  ✔ cinco personas agregadas, cinco correos (los 409 y los 403 no mandaron nada)" || { echo "  ✘ se esperaban 5 correos y hay $TOTAL"; FALLAS=$((FALLAS+1)); }
REPETIDOS=$(curl -s "$MAILPIT/api/v1/messages" | jq -r '[.messages[].To[0].Address] | group_by(.) | map(select(length > 1)) | length')
[[ $REPETIDOS -eq 0 ]] && echo "  ✔ ninguna persona recibió el aviso dos veces" || { echo "  ✘ hay personas con el aviso repetido"; FALLAS=$((FALLAS+1)); }

echo "Frontend (CORS)"
cors() { # cors ORIGEN → cabecera Access-Control-Allow-Origin del preflight (vacía si no hay permiso)
  curl -s -o /dev/null -D - -X OPTIONS "$API/v1/empresas" -H "origin: $1" -H 'access-control-request-method: GET' \
    -H 'access-control-request-headers: authorization' | tr -d '\r' | sed -n 's/^access-control-allow-origin: //Ip'
}
[[ $(cors http://localhost:3000) == "http://localhost:3000" ]] && echo "  ✔ el frontend recibe permiso del navegador" || { echo "  ✘ el frontend no recibe permiso"; FALLAS=$((FALLAS+1)); }
[[ -z $(cors http://malicioso.example) ]] && echo "  ✔ un origen ajeno no recibe permiso" || { echo "  ✘ un origen ajeno recibió permiso"; FALLAS=$((FALLAS+1)); }

echo "Tema de login (spec 009)"
# La página de login del cliente crm-frontend, pedida con PKCE como lo hace el frontend, debe traer el tema «crm».
RETO=$(printf %s "$(head -c 48 /dev/urandom | base64 | tr -d '=+/' | head -c 43)" | openssl dgst -sha256 -binary | base64 | tr '+/' '-_' | tr -d '=')
curl -s -o target/e2e/login.html -w '%{http_code}' "$OIDC/auth?client_id=crm-frontend&response_type=code&scope=openid&redirect_uri=http%3A%2F%2Flocalhost%3A3000%2Fauth%2Fcallback&code_challenge=$RETO&code_challenge_method=S256&state=e2e&nonce=e2e" >target/e2e/login.estado
TEXTOS_OK=1; for texto in 'Ingresa a tu cuenta' 'Correo' 'Contraseña' 'Ingresar' '¿Olvidaste tu contraseña?'; do grep -qF "$texto" target/e2e/login.html || TEXTOS_OK=0; done
[[ $(cat target/e2e/login.estado) == 200 ]] && grep -q 'login/crm/css/crm.css' target/e2e/login.html && [[ $TEXTOS_OK == 1 ]] \
  && echo "  ✔ la página de login responde 200 y enlaza el CSS del tema" || { echo "  ✘ la página de login no trae el tema (estado $(cat target/e2e/login.estado))"; FALLAS=$((FALLAS+1)); }
CSS=$(sed -n 's/.*href="\([^"]*login\/crm\/css\/crm.css\)".*/\1/p' target/e2e/login.html | head -1)
[[ -n $CSS && $(curl -s -o /dev/null -w '%{http_code} %{content_type}' "${REALM%/realms/crm}$CSS") == "200 text/css"* ]] \
  && echo "  ✔ Keycloak sirve el CSS del tema" || { echo "  ✘ Keycloak no sirve el CSS del tema"; FALLAS=$((FALLAS+1)); }
LOGO=${CSS%css/crm.css}img/logo-renaser.png
[[ -n $CSS && $(curl -s -o /dev/null -w '%{http_code} %{content_type}' "${REALM%/realms/crm}$LOGO") == "200 image/png"* ]] \
  && echo "  ✔ Keycloak sirve el logo del tema" || { echo "  ✘ Keycloak no sirve el logo del tema"; FALLAS=$((FALLAS+1)); }
# Seguridad: el tema no carga nada de fuera (privacidad y funcionar sin internet).
! grep -rqE 'https?://|@import|<script' deploy/local/keycloak/themes/crm \
  && echo "  ✔ el tema no pide recursos externos" || { echo "  ✘ el tema pide recursos externos"; FALLAS=$((FALLAS+1)); }

echo "Opciones de ingreso (spec 011)"
# Estáticas: nada secreto en el JSON del realm y los valores por defecto son los seguros.
REALM_JSON=deploy/local/keycloak/crm-realm.json
[[ $(jq -r '.registrationAllowed' $REALM_JSON) == false ]] && echo "  ✔ el realm no permite registrarse" || { echo "  ✘ el realm permite registrarse"; FALLAS=$((FALLAS+1)); }
# SMTP: por defecto STARTTLS obligatorio (Keycloak 26.8.2 pone mail.smtp.starttls.required) y la clave sale del entorno.
[[ $(jq -r '.smtpServer.starttls' $REALM_JSON) == '${CRM_SMTP_STARTTLS:true}' && $(jq -r '.smtpServer.ssl' $REALM_JSON) == '${CRM_SMTP_SSL:false}' && $(jq -r '.smtpServer.password' $REALM_JSON) == '${CRM_SMTP_CLAVE:}' ]] \
  && echo "  ✔ el SMTP del realm exige TLS por defecto (STARTTLS) y su clave sale del entorno" || { echo "  ✘ el SMTP del realm no exige TLS por defecto o trae su clave escrita"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.identityProviders[0].enabled' $REALM_JSON) == '${CRM_GOOGLE_ACTIVADO:false}' && $(jq -r '.identityProviders[0].config.clientSecret' $REALM_JSON) == '${CRM_GOOGLE_CLIENT_SECRET:sin-configurar}' ]] \
  && echo "  ✔ Google viene apagado y su secreto sale del entorno" || { echo "  ✘ Google no viene apagado o trae su secreto escrito"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.bruteForceProtected' $REALM_JSON) == true && $(jq -r '.directGrantFlow' $REALM_JSON) == 'direct grant crm' ]] \
  && echo "  ✔ el realm trae la fuerza bruta activa y el password grant propio (siempre con OTP)" || { echo "  ✘ el realm no trae la fuerza bruta activa o el password grant propio"; FALLAS=$((FALLAS+1)); }
# Reales: contra Keycloak 26.8.2 y Mailpit, recorriendo las páginas como un navegador.
RESULTADO=0; python3 -I scripts/e2e-ingreso.py "$REALM" "$BUZON" "$REALM_GOOGLE" || RESULTADO=$?
FALLAS=$((FALLAS+RESULTADO))

echo "Apagado ordenado y registro"
kill -TERM "$PID"; wait "$PID" 2>/dev/null || true; PID=""
grep -q "crm-backend apagado" "$REGISTRO" && echo "  ✔ se apagó ordenadamente" || { echo "  ✘ no registró el apagado"; FALLAS=$((FALLAS+1)); }
NEGADOS=$(grep -c "acceso negado" "$REGISTRO" || true)
if [[ $NEGADOS -ge 4 ]] && ! grep -E "eyJ|solo-desarrollo" "$REGISTRO" >/dev/null; then
  echo "  ✔ cada negación quedó en el registro ($NEGADOS) sin tokens ni secretos"
else
  echo "  ✘ faltan negaciones en el registro ($NEGADOS) o hay un token o secreto"; FALLAS=$((FALLAS+1))
fi
ENVIADOS=$(grep -c "correo enviado" "$REGISTRO" || true)
if [[ $ENVIADOS -eq 5 ]] && ! grep -E "@renaser\.pe" "$REGISTRO" >/dev/null; then
  echo "  ✔ el registro dice que se enviaron los $ENVIADOS correos y no lleva ninguna dirección"
else
  echo "  ✘ el registro debía decir 5 correos enviados sin direcciones (dice $ENVIADOS)"; FALLAS=$((FALLAS+1))
fi
if grep -E "ERROR|panicked" "$REGISTRO" >/dev/null; then
  echo "  ✘ el registro tiene errores:"; grep -E "ERROR|panicked" "$REGISTRO" | head -5; FALLAS=$((FALLAS+1))
else
  echo "  ✔ el registro no tiene ERROR ni pánicos"
fi
[[ $FALLAS -eq 0 ]] && echo "✔ E2E: todo pasó" || echo "✘ E2E: $FALLAS fallas"
exit "$FALLAS"
