#!/usr/bin/env bash
# E2E: levanta PostgreSQL 18, dos Keycloak de prueba (uno sin variables de Google y otro con variables de mentira) con
# su Mailpit, y otro Mailpit para el correo del CRM; arranca el servicio de verdad y le hace pedidos HTTP reales con
# curl y tokens reales de Keycloak, como lo haría el frontend. Comprueba por la API de Mailpit que el correo del caso real
# (avisar a la persona que agregan a una empresa) llegó. Prueba también los contactos (spec 015) y su auditoría, y el
# agente de publicaciones (spec 012, T10) contra el servicio real con el puente de imágenes, `render` y el backend de texto
# de ChatGPT en falso (modules/ia/outbound/examples/servicios_falsos.rs): sin red externa ni cuota. Prueba los documentos de la
# IA (spec 025) con los embeddings de OpenAI en falso, en el mismo ejemplo. Prueba también que, si la IA
# se queda sin cupo, a Coordinación le llega el aviso por correo, una sola vez (spec 022). Después lo escanea con
# OWASP ZAP (scripts/seguridad.sh) y al final revisa el registro del servicio, ataques incluidos: un ERROR o un pánico
# hace fallar, y el token del puente no puede estar en él.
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
PID_FALSOS=""
PID_PAGINAS=""
PID_META=""
limpiar() {
  # Si la corrida se corta con el servicio congelado (scripts/e2e/aviso_ia.sh), se descongela y se apaga lo que esa sección levantó.
  ! declare -F limpiar_aviso_ia >/dev/null || limpiar_aviso_ia
  [[ -n $PID ]] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null
  # `wait` devuelve el 143 del proceso que se mató: sin el `|| true`, el errexit del trap cambiaría el código de salida.
  [[ -n $PID_FALSOS ]] && { kill "$PID_FALSOS" 2>/dev/null; wait "$PID_FALSOS" 2>/dev/null; } || true
  [[ -n $PID_PAGINAS ]] && { kill "$PID_PAGINAS" 2>/dev/null; wait "$PID_PAGINAS" 2>/dev/null; } || true
  [[ -n $PID_META ]] && { kill "$PID_META" 2>/dev/null; wait "$PID_META" 2>/dev/null; } || true
  scripts/bd-prueba.sh borrar "$BD"
  scripts/keycloak-prueba.sh borrar "$KC"
  scripts/keycloak-prueba.sh borrar "$KCG"
  scripts/mailpit-prueba.sh borrar "$MP"
}
trap limpiar EXIT
# Un Ctrl+C o un SIGTERM salen por el mismo `limpiar` del EXIT (una sola vez): así no queda el servicio congelado ni el
# E2E colgado. Un kill -9 no se puede atrapar.
trap 'exit 130' INT
trap 'exit 143' TERM

{ read -r URL_BD; read -r URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
{ read -r SMTP_PUERTO; read -r MAILPIT; } < <(scripts/mailpit-prueba.sh levantar "$MP")
SALIDA_KC=$(scripts/keycloak-prueba.sh levantar "$KC")
REALM=${SALIDA_KC%%$'\n'*}; BUZON=${SALIDA_KC##*$'\n'}
SALIDA_KCG=$(scripts/keycloak-prueba.sh levantar "$KCG" CRM_GOOGLE_ACTIVADO=true CRM_GOOGLE_CLIENT_ID=id-de-mentira.apps.googleusercontent.com CRM_GOOGLE_CLIENT_SECRET=secreto-de-mentira)
REALM_GOOGLE=${SALIDA_KCG%%$'\n'*}
OIDC=$REALM/protocol/openid-connect
PUERTO=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
cargo build -q --locked -p crm-api
cargo build -q --locked -p crm-api --example recibir_mensaje --example render_paginas
cargo build -q --locked -p ia-outbound --example servicios_falsos
# Agente de publicaciones: puente, render y texto de ChatGPT falsos en 127.0.0.1 y puertos al azar. El token del puente se
# inventa en cada corrida; el falso lo exige y el servicio real lo manda, y al final se busca que no esté en su registro.
TOKEN_PUENTE="e2e-puente-$RANDOM$RANDOM$RANDOM"
# La clave de API de los embeddings (spec 025): inventada en cada corrida, en un archivo de la carpeta de claves que lee el
# servicio. El falso la exige; al final se busca que no esté en el registro. Nunca se llama a OpenAI.
CLAVE_EMBEDDINGS="sk-e2e-$RANDOM$RANDOM$RANDOM"
SESION_TEXTO="tok-e2e-texto-$RANDOM$RANDOM$RANDOM"
SESION_REFRESCO="ref-e2e-texto-$RANDOM$RANDOM$RANDOM"
# El doble de revisión 036 se comparte con las pruebas de integración. La prueba con Chromium va aparte.
PAGINAS=target/e2e/paginas.salida
: >"$PAGINAS"
./target/debug/examples/render_paginas >"$PAGINAS" 2>target/e2e/paginas.log &
PID_PAGINAS=$!
for _ in $(seq 1 60); do [[ -s "$PAGINAS" ]] && break; sleep 0.5; done
FALSO_PAGINAS=$(cat "$PAGINAS")
[[ $FALSO_PAGINAS =~ ^http://127\.0\.0\.1:[0-9]+$ ]] || { echo "no arrancó el doble local de páginas" >&2; exit 1; }

FALSOS=target/e2e/falsos.salida
FALSOS_ERR=target/e2e/falsos.log
: >"$FALSOS"
FALSO_PUENTE_TOKEN=$TOKEN_PUENTE FALSO_EMBEDDINGS_CLAVE=$CLAVE_EMBEDDINGS ./target/debug/examples/servicios_falsos >"$FALSOS" 2>"$FALSOS_ERR" &
PID_FALSOS=$!
for _ in $(seq 1 60); do [[ $(grep -c '^[a-z]*=http://127.0.0.1:' "$FALSOS") -ge 4 ]] && break; sleep 0.5; done
FALSO_PUENTE=$(sed -n 's/^puente=//p' "$FALSOS"); FALSO_RENDER=$(sed -n 's/^render=//p' "$FALSOS")
FALSO_TEXTO=$(sed -n 's/^texto=//p' "$FALSOS"); FALSO_EMBEDDINGS=$(sed -n 's/^embeddings=//p' "$FALSOS")
[[ -n $FALSO_PUENTE && -n $FALSO_RENDER && -n $FALSO_TEXTO && -n $FALSO_EMBEDDINGS ]] || { echo "los servicios falsos no levantaron" >&2; cat "$FALSOS_ERR" >&2; exit 1; }
# Archivos y sesiones del agente, en carpetas nuevas de esta corrida. La sesión de ChatGPT es de mentira: un token que solo
# el falso conoce, con la forma que guarda Rig (`<carpeta>/<referencia>/chatgpt.json`).
ARCHIVOS_E2E=$PWD/target/e2e/archivos
SESIONES_E2E=$PWD/target/e2e/sesiones
rm -rf "$ARCHIVOS_E2E" "$SESIONES_E2E"
mkdir -p "$ARCHIVOS_E2E" "$SESIONES_E2E/e2e-chatgpt"
chmod 700 "$SESIONES_E2E" "$SESIONES_E2E/e2e-chatgpt"
printf '{"access_token":"%s","refresh_token":"%s","expires_at":%d,"account_id":"cuenta-e2e"}' \
  "$SESION_TEXTO" "$SESION_REFRESCO" "$(( $(date +%s) + 3600 ))" >"$SESIONES_E2E/e2e-chatgpt/chatgpt.json"
chmod 600 "$SESIONES_E2E/e2e-chatgpt/chatgpt.json"
CLAVES_E2E=$PWD/target/e2e/claves-ia
rm -rf "$CLAVES_E2E"; mkdir -p "$CLAVES_E2E"; chmod 700 "$CLAVES_E2E"
printf '%s' "$CLAVE_EMBEDDINGS" >"$CLAVES_E2E/e2e-openai"; chmod 600 "$CLAVES_E2E/e2e-openai"
# El agente encendido, con la cola mirada cada 300 ms para que la prueba no espere de más.
AGENTE=(CRM_AGENTE_ENCENDIDO=true CRM_AGENTE_INTERVALO_MS=300 CRM_PUENTE_CHATGPT_URL="$FALSO_PUENTE"
  CRM_PUENTE_CHATGPT_TOKEN="$TOKEN_PUENTE" CRM_RENDER_URL="$FALSO_RENDER" CRM_TEXTO_CHATGPT_URL="$FALSO_TEXTO"
  CRM_ARCHIVOS_DIR="$ARCHIVOS_E2E" CRM_SESIONES_CHATGPT_DIR="$SESIONES_E2E"
  CRM_EMBEDDINGS_ENCENDIDO=true CRM_IA_CLAVES="$CLAVES_E2E" CRM_EMBEDDINGS_URL="$FALSO_EMBEDDINGS/v1")
# Studios (spec 041): el trabajador encendido con FFmpeg real, un Whisper de mentira (un script que escribe cuatro palabras) y la
# IA simulada de los servicios falsos; carpetas nuevas de esta corrida.
STUDIOS_ENTRADA=$PWD/target/e2e/studios/entrada
rm -rf "$PWD/target/e2e/studios"
mkdir -p "$STUDIOS_ENTRADA" "$PWD/target/e2e/studios/salida" "$PWD/target/e2e/studios/trabajo"
cat >"$PWD/target/e2e/studios/words_falso.py" <<'PY'
import json, sys
palabras = [("Hola", 0.0, 0.4), ("bienvenidos", 0.5, 1.1), ("a", 1.2, 1.3), ("Renaser", 1.4, 2.0)]
open(sys.argv[2], "w").write(json.dumps([{"text": t, "start": a, "end": b} for t, a, b in palabras]))
PY
STUDIOS=(CRM_STUDIOS_ENCENDIDO=true CRM_STUDIOS_INTERVALO_MS=300 CRM_STUDIOS_DIR_ENTRADA="$STUDIOS_ENTRADA"
  CRM_STUDIOS_DIR_SALIDA="$PWD/target/e2e/studios/salida" CRM_STUDIOS_DIR_TRABAJO="$PWD/target/e2e/studios/trabajo"
  CRM_STUDIOS_WHISPER_PYTHON="$(command -v python3)" CRM_STUDIOS_WHISPER_SCRIPT="$PWD/target/e2e/studios/words_falso.py")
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
# Aprobar y publicar (spec 023): el trabajador publica en el simulador local (nunca en Meta ni TikTok), con las fallas provocadas
# que define scripts/e2e/aprobar_publicar.sh para dos cuentas.
source scripts/e2e/aprobar_publicar.sh
PUBLICAR=(CRM_PUBLICAR_MODO=simulado CRM_PUBLICAR_INTERVALO_MS=500 CRM_PUBLICAR_ESPERA_VERIFICAR_S=1
  CRM_PUBLICAR_FALLAS_SIMULADAS="$FALLAS_DE_PUBLICAR")
# Proveedor de campañas efímero. El reloj periódico se desactiva para medir exactamente la lectura manual.
TOKEN_META=$(cat /proc/sys/kernel/random/uuid)
FIRMA_META=$(cat /proc/sys/kernel/random/uuid)
RETO_META=$(cat /proc/sys/kernel/random/uuid)
PUERTO_META=target/e2e/meta.puerto
: >"$PUERTO_META"
CRM_META_TOKEN_LOCAL="$TOKEN_META" python3 -I scripts/e2e/meta_local.py >"$PUERTO_META" 2>target/e2e/meta.log &
PID_META=$!
for _ in {1..100}; do [[ -s $PUERTO_META ]] && break; sleep 0.1; done
read -r META_PUERTO <"$PUERTO_META"
META=(CRM_META_PUERTO_LOCAL="$META_PUERTO" CRM_META_TOKEN_LOCAL="$TOKEN_META" CRM_META_LECTURA_S=-
      CRM_META_FIRMA_LOCAL="$FIRMA_META" CRM_META_VERIFICACION_LOCAL="$RETO_META")
# El entorno del servicio, sin su dirección: scripts/e2e/aviso_ia.sh arranca un segundo servicio con el mismo y otro puente.
# El trabajo de ofertas de la lista de espera (spec 020) mira cada medio segundo, para que el E2E no espere un minuto.
ENTORNO_API=(DATABASE_URL=$URL_BD DATABASE_URL_MIGRACIONES=$URL_MIGRACIONES RUST_LOG=info
  KEYCLOAK_EMISOR=$REALM KEYCLOAK_INTROSPECCION=$OIDC/token/introspect
  KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=solo-desarrollo-crm-backend CRM_ORIGENES_CORS=http://localhost:3000
  CRM_KEYCLOAK_INVITACIONES_CLIENTE=crm-invitaciones CRM_KEYCLOAK_INVITACIONES_SECRETO=solo-desarrollo-crm-invitaciones
  CRM_URL_APP=http://localhost:3000
  "${META[@]}" "${CORREO[@]}" "${AGENTE[@]}" "${PUBLICAR[@]}" "${STUDIOS[@]}"
  CRM_OFERTAS_INTERVALO_MS=500
  CRM_CLAVE_MARCA_PRUEBA=clave-de-prueba-de-la-marca-del-e2e-0123456789 CRM_SALIDA_INTERVALO_MS=500 CRM_GENERADOR_LOCAL=true CRM_RENDER_PAGINAS_URL="$FALSO_PAGINAS")
env "${ENTORNO_API[@]}" CRM_DIRECCION=127.0.0.1:$PUERTO ./target/debug/crm-api >"$REGISTRO" 2>&1 &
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
# Keycloak no acepta dos veces el mismo código OTP de una cuenta: si scripts/e2e-ingreso.py ya usó la ventana de 30 s que
# toca ahora (usa la siguiente, +1, con «plataforma»), el pedido falla y no da token. Entonces se espera a la ventana que
# sigue y se repite, hasta 3 veces; así el E2E no depende de cuánto tardó cada sección (falló en el CI del PR #20).
sesion() {
  local r intento
  for intento in 1 2 3; do
    r=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d "username=$1" -d password=solo-pruebas -d "totp=$(codigo_otp)" "$OIDC/token")
    [[ $(jq -r '.access_token // empty' <<<"$r") != "" ]] && break
    echo "  (sesión de $1 rechazada: $(jq -r '.error_description // .error // "sin respuesta"' <<<"$r"); se espera la ventana OTP que sigue)" >&2
    sleep $((31 - $(date +%s) % 30))
  done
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

# contacto_escribe EMPRESA NÚMERO TELÉFONO ID_EXTERNO [TEXTO] → un contacto escribe a un número. No hay ruta HTTP para eso (lo hará la
# conexión con WhatsApp): se corre el caso de uso `RecibirMensajes` con el ejecutable de ejemplo `recibir_mensaje`, contra la misma
# base de prueba. Deja en $CUERPO lo que contesta y en $ESTADO 201 si registró algo nuevo, 200 si ya estaba, 422 si el caso de uso lo
# rechazó y «falla-N» si falló otra cosa (por ejemplo, la conexión): así un error de infraestructura no se confunde con un rechazo.
contacto_escribe() {
  local codigo=0
  CUERPO=$(env DATABASE_URL=$URL_BD ./target/debug/examples/recibir_mensaje "$@" 2>target/e2e/recibir_mensaje.err) || codigo=$?
  case $codigo in
    0) [[ $(jq -r .duplicado <<<"$CUERPO") == true ]] && ESTADO=200 || ESTADO=201 ;;
    # 1: el caso de uso lo rechazó. Cualquier otra salida (la base no responde, argumentos mal) es una falla de la prueba, no un 422.
    1) ESTADO=422; CUERPO=$(jq -Rn --arg e "$(cat target/e2e/recibir_mensaje.err)" '{error: $e}') ;;
    *) ESTADO="falla-$codigo"; CUERPO=$(jq -Rn --arg e "$(cat target/e2e/recibir_mensaje.err)" '{error: $e}') ;;
  esac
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

# Aceptación: 010-R10 — el modo local con un host que no es de loopback no arranca.
echo "Arranque"
[[ $ARRANQUE_MALO -eq 1 ]] && grep -q "loopback" target/e2e/arranque-malo.log \
  && echo "  ✔ modo local con un host que no es de esta máquina: no arranca" \
  || { echo "  ✘ el modo local aceptó un host que no es de loopback"; FALLAS=$((FALLAS+1)); }
echo "Empresas"
# Aceptación: 001-R17 — el servicio está vivo.
pedir GET /salud; esperar "salud responde" 204
# Aceptación: 001-R1 — crear una empresa: activa, hora de Lima y versión 1 (más abajo, 003-H2-E1).
SLUG="e2e-$RANDOM$RANDOM"
pedir POST /v1/empresas "{\"nombre\":\"Escuela Renaser\",\"slug\":\"$SLUG\",\"ruc\":\"20$(printf %09d $RANDOM$RANDOM | cut -c1-9)\"}"
esperar "crear empresa (activa, Lima, versión 1)" 201 '"\(.estado) \(.zona_horaria) \(.version)"' "activa America/Lima 1"
EMP=$(jq -r .id <<<"$CUERPO")
# Aceptación: 001-R6, 001-R13 — el slug no se repite y el error dice «ya existe».
pedir POST /v1/empresas "{\"nombre\":\"Otra\",\"slug\":\"$SLUG\"}"; esperar "slug repetido es 409" 409 .error.codigo ya_existe
# Aceptación: 001-R13 — el dato inválido dice qué campo.
pedir POST /v1/empresas '{"nombre":"X","slug":"ab"}'; esperar "dato inválido dice el campo" 422 .error.campo nombre
# Aceptación: 001-R4 — editar sube la versión.
pedir PATCH "/v1/empresas/$EMP" '{"version":1,"nombre":"Escuela Renaser SAC"}'; esperar "editar sube la versión" 200 .version 2
# Aceptación: 001-R14 — la edición con versión vieja es conflicto.
pedir PATCH "/v1/empresas/$EMP" '{"version":1,"nombre":"Otra vez"}'; esperar "versión vieja es conflicto" 409 .error.codigo conflicto_version
# Seguridad: un texto de inyección SQL en el slug o en un filtro se rechaza y no toca la base.
pedir POST /v1/empresas "{\"nombre\":\"Renaser\",\"slug\":\"x' OR 1=1 --\"}"; esperar "inyección SQL en el slug es 422" 422 .error.campo slug
pedir GET "/v1/empresas?estado=x%27%20OR%201%3D1%20--"; esperar "inyección SQL en el filtro es 422" 422
# Aceptación: 001-R3 — lista por páginas.
pedir GET "/v1/empresas?limite=1"; esperar "lista por páginas" 200 '.datos | length' 1
echo "Usuarios"
# Aceptación: 001-R2 — nacen los 5 roles base.
pedir GET "/v1/empresas/$EMP/roles"; esperar "5 roles base" 200 'length' 5
ROL=$(jq -r '.[] | select(.nombre=="Marketing") | .id' <<<"$CUERPO")
OTRO=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
# Aceptación: 001-R7 — agregar a una persona (correo en minúsculas).
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"Ana.Torres@Renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$ROL\"}"
esperar "agregar persona (correo en minúsculas)" 201 .correo ana.torres@renaser.pe
USU=$(jq -r .usuario_id <<<"$CUERPO")
# Aceptación: 010-R13, 010-R15 — el aviso al agregar a la persona llega a Mailpit, una sola vez.
echo "Correo (Mailpit)"
correos_para ana.torres@renaser.pe
ID_CORREO=$(jq -r '.messages[0].ID' <<<"$CORREOS")
MENSAJE=$(curl -s "$MAILPIT/api/v1/message/$ID_CORREO")
[[ $(jq -r '.messages_count' <<<"$CORREOS") == 1 ]] && echo "  ✔ a la persona agregada le llegó un correo" || { echo "  ✘ no llegó el correo a ana.torres@renaser.pe: $CORREOS"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.Subject' <<<"$MENSAJE") == "Te agregaron a Escuela Renaser SAC en el CRM de Renaser" ]] && echo "  ✔ el asunto nombra a la empresa" || { echo "  ✘ asunto inesperado: $(jq -r '.Subject' <<<"$MENSAJE")"; FALLAS=$((FALLAS+1)); }
[[ $(jq -r '.From.Address' <<<"$MENSAJE") == crm@renaser.pe && $(jq -r '.To[0].Address' <<<"$MENSAJE") == ana.torres@renaser.pe ]] && echo "  ✔ del remitente configurado a la persona" || { echo "  ✘ remitente o destinatario inesperados"; FALLAS=$((FALLAS+1)); }
jq -e '.Text | contains("Hola Ana Torres") and contains("Marketing")' <<<"$MENSAJE" >/dev/null && echo "  ✔ el texto saluda por el nombre y dice el rol" || { echo "  ✘ texto inesperado: $(jq -r '.Text' <<<"$MENSAJE")"; FALLAS=$((FALLAS+1)); }
echo "Usuarios (sigue)"
# Aceptación: 001-R8 — una sola membresía por empresa.
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"ana.torres@renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$ROL\"}"
esperar "dos veces en la misma empresa es 409" 409 .error.codigo ya_existe
# Aceptación: 001-R10 — cambiar el rol de la persona.
pedir PATCH "/v1/empresas/$EMP/usuarios/$USU" "{\"version\":1,\"rol_id\":\"$OTRO\"}"; esperar "cambiar rol" 200 .rol.nombre Gerencia
# Aceptación: 001-R11 — suspender y reactivar la membresía.
pedir POST "/v1/empresas/$EMP/usuarios/$USU/suspender"; esperar "suspender membresía" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios/$USU/activar"; esperar "reactivar membresía" 200 .estado activa
# Aceptación: 001-R5 — suspender la empresa; no se borra: se puede leer.
pedir POST "/v1/empresas/$EMP/suspender"; esperar "suspender empresa" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"luis@renaser.pe\",\"nombre\":\"Luis Paredes\",\"rol_id\":\"$ROL\"}"
esperar "empresa suspendida no acepta cambios" 409 .error.codigo empresa_suspendida
pedir GET "/v1/empresas/$EMP/usuarios"; esperar "pero se puede leer" 200 '.datos | length' 1

echo "Login con Keycloak"
# Seguridad: sin sesión no se atiende ninguna ruta de /v1.
# Aceptación: 003-H1-E1
pedir_como "" GET /v1/empresas; esperar "sin token es 401" 401 .error.codigo no_autenticado
# Seguridad: un token que Keycloak no reconoce no entra.
# Aceptación: 003-H1-E2
pedir_como "no-es-un-token" GET /v1/empresas; esperar "token falso es 401" 401 .error.codigo no_autenticado
# Aceptación: 003-H1-E4 — «salud» no pide sesión.
pedir_como "" GET /salud; esperar "salud no pide token" 204
# Aceptación: 003-H2-E1 — admin-plataforma crea la empresa.
pedir POST /v1/empresas "{\"nombre\":\"Consultora Renaser\",\"slug\":\"e2e-login-$RANDOM$RANDOM\"}"; esperar "admin-plataforma crea empresa" 201
LOG=$(jq -r .id <<<"$CUERPO")
pedir POST /v1/empresas "{\"nombre\":\"Ajena\",\"slug\":\"e2e-ajena-$RANDOM$RANDOM\"}"; AJENA=$(jq -r .id <<<"$CUERPO")
pedir GET "/v1/empresas/$LOG/roles"
ADM=$(jq -r '.[] | select(.nombre=="Administrador") | .id' <<<"$CUERPO")
GER=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
# Aceptación: 003-H3-E1 — admin-plataforma agrega al primer Administrador.
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"rosa@renaser.pe\",\"nombre\":\"Rosa Quispe\",\"rol_id\":\"$ADM\"}"; esperar "agrega a su primer Administrador" 201
ROSA_ID=$(jq -r .usuario_id <<<"$CUERPO")
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"juan@renaser.pe\",\"nombre\":\"Juan Pérez\",\"rol_id\":\"$GER\"}"; esperar "y a alguien de Gerencia" 201
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"sinverificar@renaser.pe\",\"nombre\":\"Sin Verificar\",\"rol_id\":\"$ADM\"}"; esperar "y a alguien sin correo verificado" 201
sesion rosa ROSA; sesion juan JUAN; sesion sinverificar SINV
# Aceptación: 003-H4-E1 — Rosa entra con su cuenta de Keycloak y la enlazan por su correo verificado.
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "Rosa entra y ve su empresa" 200 .id "$LOG"
pedir_como "$ROSA" GET /v1/yo; esperar "yo: Rosa es Administrador de su empresa" 200 '.membresias[] | select(.empresa_id=="'"$LOG"'") | .rol' Administrador
# Aceptación: 003-H3-E1 — el Administrador agrega personas.
pedir_como "$ROSA" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"luis@renaser.pe\",\"nombre\":\"Luis Paredes\",\"rol_id\":\"$GER\"}"
esperar "el Administrador agrega personas" 201
# Seguridad: sin el rol admin-plataforma no se lista el total de las empresas.
# Aceptación: 003-H2-E2
pedir_como "$ROSA" GET /v1/empresas; esperar "listar todas las empresas es 403" 403 .error.codigo sin_permiso
# Seguridad: una empresa ajena es 404, como si no existiera.
# Aceptación: 003-H2-E3, 003-H3-E3
pedir_como "$ROSA" GET "/v1/empresas/$AJENA"; esperar "una empresa ajena es 404" 404
# Aceptación: 003-H3-E2 — Gerencia ve a las personas de su empresa.
pedir_como "$JUAN" GET "/v1/empresas/$LOG/usuarios"; esperar "Gerencia ve a las personas" 200 '.datos | length' 4
# Aceptación: 003-H3-E2
# Seguridad: solo el Administrador agrega personas.
pedir_como "$JUAN" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"eva@renaser.pe\",\"nombre\":\"Eva Ríos\",\"rol_id\":\"$GER\"}"
esperar "Gerencia no agrega personas (403)" 403 .error.codigo sin_permiso
echo "Permisos por rol"
pedir_como "$ROSA" GET /v1/permisos; esperar "el catálogo de permisos (40) lo lee quien tiene sesión" 200 'length' 40
pedir_como "" GET /v1/permisos; esperar "el catálogo sin token es 401" 401 .error.codigo no_autenticado
pedir_como "$JUAN" GET "/v1/empresas/$LOG/roles/$GER/permisos"; esperar "Gerencia lee los permisos de su rol (versión 1)" 200 .version 1
pedir_como "$ROSA" PUT "/v1/empresas/$LOG/roles/$ADM/permisos" '{"version":1,"permisos":[]}'
esperar "los permisos del Administrador no se cambian (422 rol_protegido)" 422 .error.codigo rol_protegido
pedir_como "$JUAN" PUT "/v1/empresas/$LOG/roles/$GER/permisos" '{"version":1,"permisos":["personas:manejar"]}'
esperar "Gerencia no cambia permisos de roles (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" PUT "/v1/empresas/$LOG/roles/$GER/permisos" '{"version":1,"permisos":["personas:ver","personas:manejar","roles:ver","marcas:ver","contactos:ver","chats:ver","seguimiento:ver","seguimiento:manejar","seguimiento:ver_todo","eventos:ver","productos:manejar","eventos:manejar","reembolsos:aprobar"]}'
esperar "el Administrador le da personas:manejar a Gerencia (versión 2)" 200 .version 2
pedir_como "$JUAN" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"eva@renaser.pe\",\"nombre\":\"Eva Ríos\",\"rol_id\":\"$GER\"}"
esperar "Juan ya puede agregar personas" 201
pedir_como "$ROSA" PUT "/v1/empresas/$LOG/roles/$GER/permisos" '{"version":2,"permisos":["personas:ver","roles:ver","marcas:ver","contactos:ver","chats:ver","seguimiento:ver","seguimiento:manejar","seguimiento:ver_todo","eventos:ver","productos:manejar","eventos:manejar","reembolsos:aprobar"]}'
esperar "el Administrador se lo quita (versión 3)" 200 .version 3
pedir_como "$JUAN" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"iris@renaser.pe\",\"nombre\":\"Iris Soto\",\"rol_id\":\"$GER\"}"
esperar "y Juan vuelve al 403 en el siguiente pedido" 403 .error.codigo sin_permiso
pedir_como "$ROSA" PUT "/v1/empresas/$LOG/roles/$GER/permisos" '{"version":2,"permisos":[]}'
esperar "una versión vieja es conflicto (409)" 409 .error.codigo conflicto_version
echo "Auditoría"
# Cada cambio de arriba dejó su fila en la tabla de su módulo, en la misma transacción: la empresa, las 5 altas de personas
# y los 2 cambios de permisos de Gerencia. La ven admin-plataforma y el Administrador de la empresa (Rosa, por Keycloak,
# con `auditoria:ver`), con los módulos juntos y por fecha; Gerencia no (403) y lo ajeno es 404.
pedir GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "admin-plataforma ve la auditoría de los dos módulos" 200 '[.datos[].entidad] | unique | join(",")' "empresa,membresia,rol"
esperar "la creación, las 5 altas y los 2 cambios de permisos quedaron anotados" 200 '[.datos[] | .accion] | sort | join(",")' "agregar,agregar,agregar,agregar,agregar,cambiar_permisos,cambiar_permisos,crear"
esperar "lo que hizo Rosa (1 alta y 2 cambios de permisos) lleva su id de persona" 200 "[.datos[] | select(.usuario_id == \"$ROSA_ID\")] | length" 3
esperar "el primer cambio de permisos de Gerencia dice qué se quitó y qué se agregó" 200 "[.datos[] | select(.accion == \"cambiar_permisos\" and .cambios.despues.permisos_agregados != null) | \"\(.entidad) \(.entidad_id == \"$GER\") \(.cambios.antes.permisos_quitados | join(\"+\")) -> \(.cambios.despues.permisos_agregados | join(\"+\"))\"] | join(\";\")" "rol true anuncios:ver+campanas:ver+documentos:ver+publicaciones:pedir+publicaciones:programar+publicaciones:ver+studios:aprobar+studios:ver -> personas:manejar"
esperar "el segundo, que se le quitó personas:manejar, sin nada agregado" 200 "[.datos[] | select(.accion == \"cambiar_permisos\" and .cambios.despues.permisos_agregados == null) | \"\(.cambios.antes.permisos_quitados | join(\"+\")) \(.cambios.despues | keys | length)\"] | join(\";\")" "personas:manejar 0"
esperar "todo cambio lleva el id del pedido para cruzarlo con las trazas" 200 '[.datos[] | select(.id_pedido == null)] | length' 0
esperar "nada de datos personales en lo que cambió" 200 '[.datos[] | tostring | select(test("@renaser"))] | length' 0
pedir GET "/v1/empresas/$LOG/auditoria?limite=2"; esperar "por páginas de 2 hay siguiente" 200 '.datos | length' 2
SIGUIENTE=$(jq -r .siguiente <<<"$CUERPO")
pedir GET "/v1/empresas/$LOG/auditoria?limite=2&despues=$SIGUIENTE"; esperar "la página siguiente sigue desde el cursor" 200 '.datos | length' 2
pedir GET "/v1/empresas/$LOG/auditoria?despues=inventado"; esperar "un cursor inventado es 400" 400 .error.codigo pedido_mal_formado
pedir_como "$JUAN" GET "/v1/empresas/$LOG/auditoria"; esperar "Gerencia no ve la auditoría (403)" 403 .error.codigo sin_permiso
pedir_como "$JUAN" GET "/v1/empresas/$AJENA/auditoria"; esperar "la auditoría de una empresa ajena es 404" 404
pedir_como "" GET "/v1/empresas/$LOG/auditoria"; esperar "sin token es 401" 401 .error.codigo no_autenticado
pedir PATCH "/v1/empresas/$LOG" '{"version":1,"nombre":"Consultora Renaser SAC"}'; esperar "editar una empresa" 200
pedir GET "/v1/empresas/$LOG/auditoria?limite=1"
esperar "lo último queda primero, con lo que cambió" 200 '.datos[0] | "\(.accion) \(.cambios.antes.nombre) → \(.cambios.despues.nombre)"' "editar Consultora Renaser → Consultora Renaser SAC"
pedir_como "$ROSA" GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "el Administrador real (Rosa, por Keycloak) ve la auditoría de su empresa" 200 '.datos | length' 9
esperar "y ve el cambio de permisos de Gerencia que hizo" 200 "[.datos[] | select(.accion == \"cambiar_permisos\" and .usuario_id == \"$ROSA_ID\" and .entidad_id == \"$GER\")] | length" 2
pedir_como "$ROSA" GET "/v1/empresas/$AJENA/auditoria"; esperar "pero no la de una empresa ajena (404)" 404
echo "Contactos"
CONT="/v1/empresas/$LOG/contactos"
pedir_como "$ROSA" POST "$CONT" '{"nombre":"Lucía Paredes","telefono":"+51 987 654 321","correo":"Lucia@Ejemplo.pe"}'
esperar "el Administrador crea un contacto (versión 1, teléfono y correo normalizados)" 201 '"\(.version) \(.identidades | map(.valor) | join(","))"' "1 lucia@ejemplo.pe,+51987654321"
CON=$(jq -r .id <<<"$CUERPO")
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51987654321"}'; esperar "el mismo teléfono es 409 y no duplica" 409 .error.codigo ya_existe
pedir_como "$ROSA" POST "$CONT" '{"telefono":"987654321"}'; esperar "un teléfono sin + es 422 con su campo" 422 .error.campo telefono
pedir_como "$ROSA" POST "$CONT" '{"nombre":"Sin Identidad"}'; esperar "sin teléfono, correo ni WhatsApp es 422" 422 .error.campo identidades
pedir_como "$JUAN" GET "$CONT"; esperar "Gerencia ve los contactos (uno solo: el 409 no duplicó)" 200 '.datos | length' 1
pedir_como "$JUAN" POST "$CONT" '{"telefono":"+51911111111"}'; esperar "Gerencia no crea contactos (403)" 403 .error.codigo sin_permiso
pedir_como "$JUAN" GET "$CONT/$CON"; esperar "Gerencia ve un contacto con sus 2 identidades" 200 '.identidades | length' 2
pedir_como "$JUAN" GET "$CONT?q=98765"; esperar "la búsqueda por dígitos del teléfono lo encuentra" 200 '.datos | length' 1
pedir_como "$JUAN" GET "$CONT?q=luc%C3%ADa"; esperar "la búsqueda por nombre no distingue mayúsculas" 200 '.datos | length' 1
pedir_como "$JUAN" GET "$CONT?q=%25"; esperar "un % en la búsqueda es texto, no un comodín" 200 '.datos | length' 0
pedir_como "$JUAN" GET "$CONT?q=%27%3B%20DROP%20TABLE%20contactos.contactos%3B%20--"; esperar "una búsqueda con SQL no rompe nada" 200 '.datos | length' 0
pedir_como "$ROSA" PATCH "$CONT/$CON" '{"version":1,"nombre":"Lucía Paredes Rojas"}'; esperar "editar sube la versión" 200 .version 2
pedir_como "$ROSA" PATCH "$CONT/$CON" '{"version":1,"nombre":"Otra vez"}'; esperar "una versión vieja es conflicto" 409 .error.codigo conflicto_version
pedir_como "$ROSA" POST "$CONT/$CON/consentimiento" '{"finalidad":"promociones","canal":"whatsapp","otorgado":true,"fuente":"formulario"}'; esperar "registrar que acepta" 201 .otorgado true
pedir_como "$ROSA" POST "$CONT/$CON/consentimiento" '{"finalidad":"promociones","canal":"whatsapp","otorgado":false,"fuente":"whatsapp"}'; esperar "registrar que retira" 201 .otorgado false
pedir_como "$ROSA" POST "$CONT/$CON/consentimiento" '{"finalidad":"ofertas","canal":"whatsapp","otorgado":true,"fuente":"x"}'; esperar "una finalidad fuera de la lista es 422" 422 .error.campo finalidad
pedir_como "$JUAN" GET "$CONT/$CON"; esperar "el vigente es el último (la baja), no los dos" 200 '[.consentimientos[] | "\(.canal) \(.otorgado)"] | join(",")' "whatsapp false"
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51911111111","tipo_documento":"dni","numero_documento":"12345678"}'; esperar "un DNI de 8 dígitos se acepta" 201 .numero_documento 12345678
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51922222222","tipo_documento":"dni","numero_documento":"1234567"}'; esperar "un DNI de 7 dígitos es 422 con su campo" 422 .error.campo numero_documento
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51933333333","tipo_documento":"ruc","numero_documento":"20123456789"}'; esperar "un RUC de 11 dígitos se acepta" 201 .tipo_documento ruc
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51944444444","tipo_documento":"ce","numero_documento":"a12345678"}'; esperar "un carné de 9 caracteres se acepta, en mayúsculas" 201 .numero_documento A12345678
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51955555555","tipo_documento":"pasaporte","numero_documento":"AB123"}'; esperar "un pasaporte de 5 es 422" 422 .error.campo numero_documento
pedir_como "$ROSA" POST "$CONT" '{"telefono":"+51966666666","tipo_documento":"dni","numero_documento":"12345678"}'; esperar "el mismo documento en la empresa es 409" 409 .error.codigo ya_existe
pedir_como "$ROSA" GET "$CONT/$CON"; VER=$(jq -r .version <<<"$CUERPO"); TEL1=$(jq -r '.identidades[] | select(.tipo=="telefono") | .id' <<<"$CUERPO")
pedir_como "$ROSA" POST "$CONT/$CON/identidades" "{\"version\":$VER,\"tipo\":\"telefono\",\"valor\":\"+51 977 777 777\"}"
esperar "agregar un segundo teléfono: 201, no es principal y sube la versión" 201 '"\(.version) \([.identidades[] | select(.valor=="+51977777777") | .es_principal][0])"' "$((VER+1)) false"
pedir_como "$ROSA" POST "$CONT/$CON/identidades" "{\"version\":$((VER+1)),\"tipo\":\"telefono\",\"valor\":\"+51911111111\"}"; esperar "un teléfono que ya es de otro contacto es 409" 409 .error.codigo ya_existe
pedir_como "$JUAN" POST "$CONT/$CON/identidades" "{\"version\":$((VER+1)),\"tipo\":\"telefono\",\"valor\":\"+51988888888\"}"; esperar "Gerencia no agrega identidades (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" DELETE "$CONT/$CON/identidades/$TEL1?version=$VER"; esperar "una versión vieja al quitar es conflicto" 409 .error.codigo conflicto_version
pedir_como "$ROSA" DELETE "$CONT/$CON/identidades/$TEL1?version=$((VER+1))"
esperar "quitar la principal: el otro teléfono pasa a ser el principal" 200 '[.identidades[] | select(.tipo=="telefono") | "\(.valor) \(.es_principal)"] | join(",")' "+51977777777 true"
pedir_como "$ROSA" GET "$CONT/$CON"; CORREO_ID=$(jq -r '.identidades[] | select(.tipo=="email") | .id' <<<"$CUERPO"); TEL2=$(jq -r '.identidades[] | select(.tipo=="telefono") | .id' <<<"$CUERPO"); VER=$(jq -r .version <<<"$CUERPO")
pedir_como "$ROSA" DELETE "$CONT/$CON/identidades/$CORREO_ID?version=$VER"; esperar "se quita el correo" 200 '.identidades | length' 1
pedir_como "$ROSA" DELETE "$CONT/$CON/identidades/$TEL2?version=$((VER+1))"; esperar "la última identidad no se quita (422)" 422 .error.codigo ultima_identidad
pedir_como "" GET "$CONT"; esperar "sin token es 401" 401 .error.codigo no_autenticado
pedir_como "$ROSA" GET "/v1/empresas/$AJENA/contactos"; esperar "los contactos de una empresa ajena son 404" 404
pedir_como "$ROSA" GET "$CONT/$(cat /proc/sys/kernel/random/uuid)"; esperar "un contacto que no existe es 404" 404
pedir_como "$ROSA" GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "la auditoría junta lo de contactos (4 altas, 1 edición, 2 consentimientos, 1 identidad agregada y 2 quitadas)" 200 '[.datos[] | select(.entidad=="contacto")] | length' 10
CAMBIOS=$(jq -r '[.datos[] | select(.entidad=="contacto") | .cambios | tostring] | join(" ")' <<<"$CUERPO")
[[ $CAMBIOS != *987654321* && $CAMBIOS != *Luc* && $CAMBIOS != *ejemplo* ]] && echo "  ✔ la auditoría de contactos no lleva el teléfono ni el nombre" || { echo "  ✘ la auditoría de contactos lleva datos personales"; FALLAS=$((FALLAS+1)); }
echo "Chats"
# El primer número, su plantilla y una respuesta rápida los carga el dueño de las tablas; el segundo número lo da de alta el
# Administrador por la API (más abajo). Los chats los abre `contacto_escribe`: un contacto que escribe al número.
CHAT_LINEA="+519$(printf %08d $((RANDOM*RANDOM % 100000000)))"
CANAL=$(cat /proc/sys/kernel/random/uuid); PLANTILLA=$(cat /proc/sys/kernel/random/uuid)
sql_dueno() { docker exec -e PGPASSWORD=solo-pruebas "$BD" psql -h 127.0.0.1 -U crm_migraciones -d crm -v ON_ERROR_STOP=1 -q -c "BEGIN; SELECT set_config('app.empresa_id', '$LOG', true); $1; COMMIT;" >/dev/null; }
sql_dueno "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ('$CANAL', '$LOG', 'whatsapp', 'Eventos', 'e2e-$CANAL');
  INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ('$LOG', '$CANAL', '$CHAT_LINEA');
  INSERT INTO conversaciones.plantillas (id, empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta) VALUES ('$PLANTILLA', '$LOG', '$CANAL', 'seguimiento', 'es', 'utilidad', 'Hola, sigues interesada?', 'aprobada');
  INSERT INTO conversaciones.respuestas_rapidas (empresa_id, titulo, texto) VALUES ('$LOG', 'Medios de pago', 'Puedes pagar por Yape')"
# Aceptación: 017-A19, 017-A20
contacto_escribe "$LOG" "$CANAL" +51944433322 wamid.e2e.1 "Hola, quiero informes"; esperar "un contacto escribe: se crea su contacto y su chat" 201 '"\(.chat_nuevo) \(.duplicado)"' "true false"
CHAT=$(jq -r .conversacion_id <<<"$CUERPO")
contacto_escribe "$LOG" "$CANAL" +51944433322 wamid.e2e.1 "Hola, quiero informes"; esperar "el mismo mensaje otra vez no duplica" 200 .duplicado true
contacto_escribe "$LOG" "$(cat /proc/sys/kernel/random/uuid)" +51944433322 wamid.e2e.x "x"; esperar "un número que no es de la empresa se rechaza" 422
# Aceptación: 017-A25
pedir_como "$ROSA" POST "/v1/bot/empresas/$LOG/mensajes-entrantes" '{"telefono_contacto":"+51944433322","contenido":"x","id_externo":"wamid.e2e.y"}'; esperar "ya no existe la API de la cuenta de servicio de un número (404)" 404
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/devolver-al-bot"; esperar "ni devolver un chat a ella (404)" 404
pedir_como "$JUAN" GET "/v1/empresas/$LOG/lineas"; esperar "Gerencia ve los números y cuántos chats esperan" 200 '"\(.[0].telefono == "'$CHAT_LINEA'") \(.[0].esperando)"' "true 1"
pedir_como "$JUAN" GET "/v1/empresas/$LOG/conversaciones?seccion=espera"; esperar "Gerencia ve la bandeja (1 chat esperando)" 200 '.datos | length' 1
pedir_como "$JUAN" GET "/v1/empresas/$LOG/conversaciones/$CHAT"; esperar "y el chat esperando, con su mensaje y sin calificación" 200 '"\(.estado) \(.mensajes | length) \(has("calificacion"))"' "esperando 1 false"
pedir_como "$JUAN" POST "/v1/empresas/$LOG/conversaciones/$CHAT/tomar"; esperar "Gerencia no toma chats (403)" 403 .error.codigo sin_permiso
pedir_como "$JUAN" GET "/v1/empresas/$AJENA/conversaciones"; esperar "los chats de una empresa ajena son 404" 404
pedir_como "" GET "/v1/empresas/$LOG/conversaciones"; esperar "sin token es 401" 401 .error.codigo no_autenticado
pedir_como "$ROSA" GET "/v1/empresas/$LOG/conversaciones?q=%27%3B%20DROP%20TABLE%20x%3B%20--"; esperar "una búsqueda con SQL no rompe nada" 200 '.datos | length' 0
pedir_como "$ROSA" GET "/v1/empresas/$LOG/conversaciones?q=44433"; esperar "se busca por dígitos del teléfono" 200 '.datos | length' 1
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/tomar"; esperar "Rosa toma el chat" 200 '"\(.estado) \(.asesor_id == "'$ROSA_ID'")"' "equipo true"
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/tomar"; esperar "ya tomado, nadie más lo toma (409)" 409 .error.codigo chat_ocupado
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/mensajes" '{"contenido":"Hola, con gusto te ayudo"}'; esperar "Rosa responde (queda en la cola de salida)" 201 '"\(.autor) \(.desde)"' "equipo crm"
MSG=$(jq -r .id <<<"$CUERPO")
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/notas" '{"texto":"Prefiere llamadas"}'; esperar "Rosa deja una nota" 201 .texto "Prefiere llamadas"
sql_dueno "UPDATE conversaciones.conversaciones SET ultimo_mensaje_contacto_en = now() - interval '25 hours' WHERE id = '$CHAT'"
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/mensajes" '{"contenido":"¿Sigues ahí?"}'; esperar "pasadas 24 h el texto libre es 422" 422 .error.codigo ventana_cerrada
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/mensajes" "{\"plantilla_id\":\"$PLANTILLA\"}"; esperar "pero una plantilla aprobada sí sale" 201 .tipo plantilla
pedir_como "$ROSA" PUT "/v1/empresas/$LOG/roles/$GER/permisos" '{"version":3,"permisos":["personas:ver","roles:ver","marcas:ver","contactos:ver","chats:ver","chats:atender","seguimiento:ver","seguimiento:manejar","seguimiento:ver_todo","eventos:ver","productos:manejar","eventos:manejar","reembolsos:aprobar"]}'; esperar "el Administrador le da chats:atender a Gerencia" 200 .version 4
JUAN_ID=$(curl -s -H "authorization: Bearer $ROSA" "$API/v1/empresas/$LOG/usuarios?limite=100" | jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .usuario_id')
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/pasar" "{\"a\":\"$JUAN_ID\",\"nota\":\"\"}"; esperar "pasar exige una nota (422)" 422 .error.campo nota
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/pasar" "{\"a\":\"$ROSA_ID\",\"nota\":\"x\"}"; esperar "no se pasa a sí misma (422)" 422 .error.campo a
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/pasar" "{\"a\":\"$JUAN_ID\",\"nota\":\"Pregunta por grupos\"}"; esperar "Rosa se lo pasa a Juan con su nota" 200 '"\(.estado) \(.asesor_id == "'$JUAN_ID'")"' "equipo true"
pedir_como "$ROSA" POST "/v1/empresas/$LOG/conversaciones/$CHAT/resolver" '{"motivo":"inscrito"}'; esperar "Rosa ya no tiene el chat: no lo resuelve (403)" 403 .error.codigo no_es_suyo
pedir_como "$JUAN" POST "/v1/empresas/$LOG/conversaciones/$CHAT/resolver" '{"motivo":"aburrido"}'; esperar "un motivo fuera de la lista es 422" 422 .error.campo motivo
pedir_como "$JUAN" POST "/v1/empresas/$LOG/conversaciones/$CHAT/resolver" '{"motivo":"inscrito"}'; esperar "Juan lo resuelve con su motivo" 200 '"\(.estado) \(.motivo_cierre)"' "cerrada inscrito"
contacto_escribe "$LOG" "$CANAL" +51944433322 wamid.e2e.2 "Gracias"
esperar "si la persona vuelve a escribir, se abre un chat nuevo" 201 '"\(.chat_nuevo) \(.conversacion_id != "'$CHAT'")"' "true true"
pedir_como "$JUAN" GET "/v1/empresas/$LOG/conversaciones?limite=10"; esperar "la bandeja pone primero el que espera y al final el resuelto" 200 '[.datos[].estado] | join(",")' "esperando,cerrada"
pedir_como "$ROSA" GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "la auditoría junta lo de chats: lo de la recepción como sistema y lo del equipo con su persona" 200 '[.datos[] | select(.entidad == "conversacion" or .entidad == "mensaje" or .entidad == "nota" or .entidad == "salida") | .actor_tipo] | unique | join(",")' "equipo,sistema"
CAMBIOS=$(jq -r '[.datos[] | select(.entidad == "conversacion" or .entidad == "mensaje" or .entidad == "nota") | .cambios | tostring] | join(" ")' <<<"$CUERPO")
[[ $CAMBIOS != *quiero\ informes* && $CAMBIOS != *44433322* && $CAMBIOS != *llamadas* && $CAMBIOS != *ayudar* ]] && echo "  ✔ la auditoría de chats no lleva textos ni teléfonos" || { echo "  ✘ la auditoría de chats lleva textos o teléfonos"; FALLAS=$((FALLAS+1)); }
# Administración: el Administrador da de alta el número, la plantilla y la respuesta rápida; los demás roles no. Un contacto que
# escribe al número nuevo abre su chat en ese número.
CHAT_LINEA2="+519$(printf %08d $((RANDOM*RANDOM % 100000000)))"
pedir_como "$JUAN" POST "/v1/empresas/$LOG/lineas" "{\"nombre\":\"Escuela\",\"telefono\":\"$CHAT_LINEA2\"}"; esperar "quien no administra chats no da de alta un número (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" POST "/v1/empresas/$LOG/lineas" "{\"nombre\":\"Escuela\",\"telefono\":\"${CHAT_LINEA2#+}\"}"; esperar "un teléfono sin + es 422" 422 .error.campo linea
pedir_como "$ROSA" POST "/v1/empresas/$LOG/lineas" "{\"nombre\":\"Escuela\",\"telefono\":\"$CHAT_LINEA2\",\"responsable_id\":\"$JUAN_ID\",\"usos\":[\"ventas\"]}"; esperar "el Administrador da de alta un número con su responsable (Juan atiende chats)" 201 '"\(.version) \(.telefono == "'$CHAT_LINEA2'") \(has("client_id"))"' "1 true false"
LINEA2=$(jq -r .id <<<"$CUERPO")
pedir PATCH "/v1/empresas/$LOG/lineas/$LINEA2" '{"version":1,"client_id":"cuenta-cualquiera"}'; esperar "el campo client_id ya no existe, ni para admin-plataforma (400)" 400 .error.codigo pedido_mal_formado
contacto_escribe "$LOG" "$LINEA2" +51944433399 wamid.e2e.b2 "Hola B"; esperar "un contacto escribe al número nuevo y abre su chat en ese número" 201 .chat_nuevo true
CHAT_B=$(jq -r .conversacion_id <<<"$CUERPO")
pedir_como "$ROSA" GET "/v1/empresas/$LOG/conversaciones/$CHAT_B"; esperar "el chat es del número nuevo" 200 '.linea_id == "'$LINEA2'"' true
pedir_como "$ROSA" POST "/v1/empresas/$LOG/lineas" "{\"nombre\":\"Otra\",\"telefono\":\"$CHAT_LINEA2\"}"; esperar "el mismo teléfono otra vez es 409" 409 .error.codigo ya_existe
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/lineas/$LINEA2" '{"version":1,"nombre":"Escuela 2","responsable_id":null}'; esperar "lo edita con su versión" 200 '"\(.version) \(.nombre) \(.responsable_id)"' "2 Escuela 2 null"
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/lineas/$LINEA2" '{"version":1,"nombre":"Vieja"}'; esperar "con una versión vieja es 409" 409 .error.codigo conflicto_version
pedir_como "$ROSA" POST "/v1/empresas/$LOG/plantillas" "{\"linea_id\":\"$LINEA2\",\"nombre\":\"aviso\",\"idioma\":\"es\",\"categoria\":\"utilidad\",\"cuerpo\":\"Hola\",\"estado_meta\":\"aprobada\"}"; esperar "el Administrador no crea una plantilla ya aprobada (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" POST "/v1/empresas/$LOG/plantillas" "{\"linea_id\":\"$LINEA2\",\"nombre\":\"aviso\",\"idioma\":\"es\",\"categoria\":\"utilidad\",\"cuerpo\":\"Hola\"}"; esperar "el Administrador crea una plantilla: nace pendiente" 201 .estado_meta pendiente
PLANTILLA2=$(jq -r .id <<<"$CUERPO")
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/plantillas/$PLANTILLA2" '{"version":1,"estado_meta":"aprobada"}'; esperar "el Administrador no la aprueba (403)" 403 .error.codigo sin_permiso
pedir PATCH "/v1/empresas/$LOG/plantillas/$PLANTILLA2" '{"version":1,"estado_meta":"aprobada"}'; esperar "admin-plataforma la aprueba (hace de Meta)" 200 .estado_meta aprobada
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/plantillas/$PLANTILLA2" '{"version":2,"cuerpo":"Hola, texto nuevo"}'; esperar "si el Administrador cambia el texto, vuelve a pendiente" 200 .estado_meta pendiente
pedir_como "$ROSA" POST "/v1/empresas/$LOG/respuestas-rapidas" '{"titulo":"Saludo","texto":"Hola"}'; esperar "y una respuesta rápida" 201 .version 1
pedir_como "$JUAN" POST "/v1/empresas/$LOG/respuestas-rapidas" '{"titulo":"Saludo 2","texto":"Hola"}'; esperar "otro rol no crea respuestas rápidas (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "la auditoría de chats anota el alta del número, de la plantilla y de la respuesta rápida" 200 '[.datos[] | select(.accion == "crear" and (.entidad == "linea" or .entidad == "plantilla" or .entidad == "respuesta_rapida")) | .entidad] | sort | join(",")' "linea,plantilla,respuesta_rapida"
echo "Canales de redes"
pedir_como "$ROSA" POST "/v1/empresas/$LOG/marcas" '{"nombre":"Escuela Canales","nombre_corto":"EC","color":"#c8102e"}'; esperar "el Administrador crea una marca para sus canales" 201
MARCA_CANAL=$(jq -r .id <<<"$CUERPO")
# Seguridad: quien no administra chats no ve, no crea y no edita canales (403) y el Administrador no escribe la integración de Meta.
pedir_como "$JUAN" GET "/v1/empresas/$LOG/canales"; esperar "quien no administra chats no ve los canales (403)" 403 .error.codigo sin_permiso
pedir_como "$JUAN" POST "/v1/empresas/$LOG/canales" '{"plataforma":"facebook","nombre":"Escuela","id_externo":"e2e-canal-1"}'; esperar "ni crea uno (403)" 403 .error.codigo sin_permiso
pedir_como "$ROSA" POST "/v1/empresas/$LOG/canales" '{"plataforma":"whatsapp","nombre":"Escuela","id_externo":"e2e-canal-1"}'; esperar "WhatsApp no se da de alta aquí, sino por las líneas (422)" 422 .error.campo plataforma
pedir_como "$ROSA" POST "/v1/empresas/$LOG/canales" "{\"plataforma\":\"facebook\",\"nombre\":\"Escuela en Facebook\",\"id_externo\":\"e2e-canal-$$\",\"marca_id\":\"$MARCA_CANAL\",\"requiere_autorizacion\":true}"; esperar "el Administrador crea un canal de Facebook de su marca" 201 '"\(.estado) \(.version) \(.requiere_autorizacion) \(.marca_id == "'"$MARCA_CANAL"'")"' "conectado 1 true true"
CANAL=$(jq -r .id <<<"$CUERPO")
pedir_como "$ROSA" POST "/v1/empresas/$LOG/canales" "{\"plataforma\":\"facebook\",\"nombre\":\"Otra\",\"id_externo\":\"e2e-canal-$$\"}"; esperar "la misma cuenta otra vez es 409" 409 .error.codigo ya_existe
pedir_como "$ROSA" POST "/v1/empresas/$LOG/canales" "{\"plataforma\":\"tiktok\",\"nombre\":\"TikTok\",\"id_externo\":\"e2e-tt-$$\",\"marca_id\":\"$(cat /proc/sys/kernel/random/uuid)\"}"; esperar "una marca que no es de la empresa es 422" 422 .error.campo marca_id
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/canales/$CANAL" '{"version":1,"nombre":"Escuela FB","estado":"desconectado","marca_id":null}'; esperar "lo edita con su versión" 200 '"\(.version) \(.nombre) \(.estado) \(.marca_id)"' "2 Escuela FB desconectado null"
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/canales/$CANAL" '{"version":1,"nombre":"Vieja"}'; esperar "con una versión vieja es 409" 409 .error.codigo conflicto_version
pedir_como "$ROSA" PATCH "/v1/empresas/$LOG/canales/$CANAL" '{"version":2,"integracion_id":"'"$(cat /proc/sys/kernel/random/uuid)"'"}'
if [[ $ESTADO == 400 || $ESTADO == 422 ]]; then echo "  ✔ la integración no se escribe desde aquí ($ESTADO)"; else echo "  ✘ la integración se aceptó (estado $ESTADO)"; FALLAS=$((FALLAS+1)); fi
pedir_como "$ROSA" GET "/v1/empresas/$LOG/canales?plataforma=facebook"; esperar "la lista filtra por plataforma" 200 '[.[] | .plataforma] | unique | join(",")' facebook
pedir_como "$ROSA" GET "/v1/empresas/$LOG/canales?plataforma=whatsapp"; esperar "y trae los números de WhatsApp" 200 '[.[] | .plataforma] | unique | join(",")' whatsapp
# La marca era solo para esto: se archiva para que no cuente entre las marcas activas de lo que sigue (los topes de Renaser).
pedir_como "$ROSA" POST "/v1/empresas/$LOG/marcas/$MARCA_CANAL/archivar"; esperar "la marca de los canales se archiva" 200
echo "Seguimiento"
SEG="/v1/empresas/$LOG/seguimiento"
pedir_como "$ROSA" GET "/v1/empresas/$LOG/roles"; ATC=$(jq -r '.[] | select(.nombre=="Atención al cliente") | .id' <<<"$CUERPO")
pedir_como "$ROSA" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"ana@renaser.pe\",\"nombre\":\"Ana Salas\",\"rol_id\":\"$ATC\"}"; esperar "el Administrador suma a Ana (Atención al cliente)" 201
ANA_ID=$(jq -r .usuario_id <<<"$CUERPO")
pedir_como "$ROSA" POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"beto@renaser.pe\",\"nombre\":\"Beto Rojas\",\"rol_id\":\"$ATC\"}"; esperar "y a Beto (Atención al cliente)" 201
sesion ana ANA; sesion beto BETO
# La marca tiene que ser de la empresa (issue #51): una inventada es 422.
pedir_como "$ANA" POST "$SEG/oportunidades" "{\"telefono\":\"+51 987 111 000\",\"marca_id\":\"$(cat /proc/sys/kernel/random/uuid)\"}"; esperar "una marca que no es de la empresa es 422" 422 .error.campo marca_id
pedir_como "$ROSA" POST "/v1/empresas/$LOG/marcas" '{"nombre":"Escuela Seguimiento","nombre_corto":"ES","color":"#1d4ed8"}'; esperar "el Administrador crea la marca de seguimiento" 201
MARCA=$(jq -r .id <<<"$CUERPO")
pedir_como "$ANA" POST "$SEG/oportunidades" "{\"telefono\":\"+51 987 111 222\",\"marca_id\":\"$MARCA\",\"origen\":\"landing\"}"
esperar "Ana crea una oportunidad (nuevo, versión 1, ella de asesora)" 201 '"\(.oportunidad.etapa) \(.oportunidad.version) \(.oportunidad.asesor_id == "'"$ANA_ID"'")"' "nuevo 1 true"
esperar "con su cadencia de cuatro tareas (días 0, 1, 3 y 7)" 201 '[.tareas[].paso_cadencia] | join(",")' "0,1,3,7"
OP1=$(jq -r .oportunidad.id <<<"$CUERPO"); TAREA1=$(jq -r '.tareas[0].id' <<<"$CUERPO")
pedir_como "$BETO" POST "$SEG/oportunidades" "{\"telefono\":\"+51 987 333 444\",\"marca_id\":\"$MARCA\"}"; esperar "Beto crea la suya" 201
OP2=$(jq -r .oportunidad.id <<<"$CUERPO")
pedir_como "$ANA" POST "$SEG/oportunidades" '{"telefono":"987654","marca_id":"'"$MARCA"'"}'; esperar "un teléfono mal escrito es 422 con su campo" 422 .error.campo telefono
echo "  (el kanban de cada persona)"
pedir_como "$ANA" GET "$SEG/kanban"; esperar "Ana ve solo la suya, en la columna «nuevo»" 200 '"\(.etapas[0].total) \(.etapas[0].oportunidades[0].id == "'"$OP1"'")"' "1 true"
pedir_como "$BETO" GET "$SEG/kanban"; esperar "Beto ve solo la suya" 200 '[.etapas[].oportunidades[].id] | join(",")' "$OP2"
pedir_como "$JUAN" GET "$SEG/kanban"; esperar "Gerencia (ver_todo) ve las dos" 200 '[.etapas[].oportunidades[].id] | length' 2
pedir_como "$ROSA" GET "$SEG/leads"; esperar "el Administrador ve las dos en la bandeja, sin atender" 200 '"\(.pestanas.todos) \(.pestanas.sin_atender) \([.datos[].estado] | unique | join(","))"' "2 2 sin-atender"
pedir_como "$BETO" GET "$SEG/oportunidades/$OP1"; esperar "Beto no ve la oportunidad de Ana (404)" 404
pedir_como "$BETO" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":1,"etapa":"contactado"}'; esperar "ni la mueve (404)" 404
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":1,"etapa":"contactado"}'; esperar "Ana la mueve a contactado (versión 2)" 200 '"\(.etapa) \(.version)"' "contactado 2"
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":1,"etapa":"inscrito"}'; esperar "con una versión vieja es conflicto (409)" 409 .error.codigo conflicto_version
pedir_como "$ANA" GET "$SEG/kanban"; esperar "en el kanban pasó a la columna «contactado»" 200 '"\(.etapas[0].total) \(.etapas[1].oportunidades[0].id == "'"$OP1"'")"' "0 true"
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":2,"etapa":"nuevo"}'; esperar "también se puede volver atrás" 200 .etapa nuevo
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":3,"etapa":"perdido"}'; esperar "perdido sin motivo es 422" 422 .error.campo motivo_perdida
echo "  (tareas e interacciones)"
pedir_como "$BETO" POST "$SEG/tareas/$TAREA1/hecha" '{}'; esperar "Beto no marca una tarea de Ana (404)" 404
pedir_como "$ANA" POST "$SEG/tareas/$TAREA1/hecha" '{}'; esperar "Ana marca su tarea del día 0: suma un intento" 200 .intentos 1
HORA=$(jq -r .tarea.hecha_en <<<"$CUERPO")
pedir_como "$ANA" POST "$SEG/tareas/$TAREA1/hecha" '{}'; esperar "marcarla otra vez no cambia la hora ni suma" 200 '"\(.intentos) \(.tarea.hecha_en == "'"$HORA"'")"' "1 true"
pedir_como "$ANA" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$OP1\",\"tipo\":\"llamada\",\"texto\":\"Contestó y pidió fechas\"}"; esperar "Ana registra una llamada: marca la atención" 201 .marco_atencion true
pedir_como "$ANA" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$OP1\",\"tipo\":\"nota\",\"texto\":\"Quedó en confirmar\"}"; esperar "la nota siguiente ya no" 201 .marco_atencion false
pedir_como "$ANA" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$OP1\",\"tipo\":\"sms\",\"texto\":\"hola\"}"; esperar "un tipo desconocido es 422" 422 .error.campo tipo
pedir_como "$ANA" GET "$SEG/oportunidades/$OP1"
esperar "la ficha trae su cadencia (un paso hecho) y su línea de tiempo (2 interacciones y 3 cambios de etapa)" 200 '"\([.cadencia[] | select(.estado=="hecho")] | length) \(.linea_de_tiempo | length) \(.atendido_en != null)"' "1 5 true"
esperar "y su embudo con las cinco etapas" 200 '.embudo.camino | join(",")' "nuevo,contactado,inscrito,asistio,cliente"
echo "  (indicadores)"
pedir_como "$JUAN" GET "$SEG/resumen"; esperar "Gerencia ve el resumen: 1 sin atender y 50 % contactados" 200 '"\(.sin_atender) \(.porcentaje_contactados)"' "1 50"
pedir_como "$JUAN" GET "$SEG/rendimiento"
esperar "y el rendimiento de todo el equipo con seguimiento:manejar (7 personas), con ceros y nombre para quien no tiene oportunidades" 200 '"\(length) \([.[] | select(.asignados == 0)] | length) \([.[] | select(.nombre == null)] | length)"' "7 5 0"
pedir_como "$ANA" GET "$SEG/rendimiento"; esperar "Ana ve el suyo, no el de Beto" 200 '"\(length) \(.[0].asesor_id == "'"$ANA_ID"'")"' "1 true"
pedir_como "$ANA" GET "$SEG/tareas-hoy"; esperar "las tareas de hoy salen con su estado" 200 'type' array
pedir_como "" GET "$SEG/kanban"; esperar "sin token es 401" 401 .error.codigo no_autenticado
pedir_como "$ROSA" GET "/v1/empresas/$AJENA/seguimiento/kanban"; esperar "el seguimiento de una empresa ajena es 404" 404
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/asesor" '{"version":3}'; esperar "cambiar el asesor sin decir cuál es 400" 400
pedir_como "$JUAN" PATCH "$SEG/oportunidades/$OP1/asesor" "{\"version\":3,\"asesor_id\":\"$ANA_ID\"}"; esperar "Gerencia reasigna (el mismo asesor no cambia nada)" 200 .version 3
pedir_como "$ROSA" GET "/v1/empresas/$LOG/auditoria?limite=100"
esperar "la auditoría de seguimiento: 2 altas, 2 cambios de etapa, la atención, la tarea y las 2 interacciones" 200 '[.datos[] | select(.entidad=="oportunidad" or .entidad=="tarea" or .entidad=="interaccion") | "\(.entidad) \(.accion)"] | sort | join(",")' "interaccion registrar,interaccion registrar,oportunidad atender,oportunidad cambiar_etapa,oportunidad cambiar_etapa,oportunidad crear,oportunidad crear,tarea hacer_tarea"
CAMBIOS=$(jq -r '[.datos[] | select(.entidad=="oportunidad" or .entidad=="tarea" or .entidad=="interaccion") | .cambios | tostring] | join(" ")' <<<"$CUERPO")
[[ $CAMBIOS != *987111222* && $CAMBIOS != *Contestó* && $CAMBIOS != *fechas* ]] && echo "  ✔ la auditoría de seguimiento no lleva teléfonos ni lo que se escribió" || { echo "  ✘ la auditoría de seguimiento lleva datos personales"; FALLAS=$((FALLAS+1)); }
echo "  (una sola abierta por persona y marca, cerrar, tomar y WhatsApp)"
pedir_como "$ANA" POST "$SEG/oportunidades" "{\"telefono\":\"+51987111222\",\"marca_id\":\"$MARCA\"}"
esperar "otra oportunidad de la misma persona y marca es 409 con el id de la que ya existe" 409 '"\(.error.codigo) \(.error.existente == "'"$OP1"'")"' "ya_existe true"
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":3,"etapa":"perdido","motivo_perdida":"Se fue a otra escuela"}'; esperar "Ana la cierra como perdida" 200 .version 4
pedir_como "$ANA" GET "$SEG/oportunidades/$OP1"
esperar "al cerrarla se cancelan sus tareas pendientes (la del día 0 ya estaba hecha)" 200 '[.cadencia[].estado] | join(",")' "hecho,cancelado,cancelado,cancelado"
TAREA2=$(jq -r '.cadencia[1].tarea_id' <<<"$CUERPO")
pedir_como "$ANA" POST "$SEG/tareas/$TAREA2/hecha" '{}'; esperar "una tarea cancelada no se marca (409)" 409 .error.codigo tarea_cancelada
pedir_como "$ANA" POST "$SEG/oportunidades" "{\"telefono\":\"+51987111222\",\"marca_id\":\"$MARCA\"}"; esperar "cerrada, ya se puede abrir otra de esa persona y marca" 201
OP3=$(jq -r .oportunidad.id <<<"$CUERPO")
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":4,"etapa":"contactado"}'
esperar "reabrir la cerrada choca con la nueva y dice cuál es (409)" 409 '"\(.error.codigo) \(.error.existente == "'"$OP3"'")"' "ya_existe true"
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP3/etapa" '{"version":1,"etapa":"perdido","motivo_perdida":"Duplicada"}'; esperar "se cierra la nueva" 200
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP1/etapa" '{"version":4,"etapa":"contactado"}'; esperar "ahora sí se reabre la primera" 200 .etapa contactado
pedir_como "$ANA" GET "$SEG/oportunidades/$OP1"
esperar "y su cadencia se arma de nuevo (cuatro pasos nuevos, sin intentos)" 200 '"\([.cadencia[].dia] | join(",")) \(.intentos) \([.cadencia[] | select(.cancelada_en != null)] | length)"' "0,1,3,7 0 0"
pedir_como "$JUAN" PATCH "$SEG/oportunidades/$OP2/asesor" '{"version":1,"asesor_id":null}'; esperar "Gerencia deja la de Beto sin asesor" 200 .asesor_id null
pedir_como "$ANA" GET "$SEG/leads?sin_asignar=true"; esperar "Ana, que maneja, ve la oportunidad sin asesor en su filtro «sin asignar»" 200 '"\(.datos | length) \(.datos[0].id == "'"$OP2"'") \(.pestanas.sin_asignar)"' "1 true 1"
pedir_como "$ANA" GET "$SEG/kanban?sin_asignar=true"; esperar "y en el kanban" 200 '[.etapas[].oportunidades[].id] | join(",")' "$OP2"
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP2/etapa" '{"version":2,"etapa":"contactado"}'; esperar "pero no la mueve hasta tomarla (404)" 404
pedir_como "$BETO" PATCH "$SEG/oportunidades/$OP2/asesor" "{\"version\":2,\"asesor_id\":\"$ANA_ID\"}"; esperar "Beto no se la puede dar a Ana (404)" 404
pedir_como "$ANA" PATCH "$SEG/oportunidades/$OP2/asesor" "{\"version\":2,\"asesor_id\":\"$ANA_ID\"}"; esperar "Ana, que maneja, la toma para ella" 200 '.asesor_id == "'"$ANA_ID"'"' true
pedir_como "$ANA" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$OP2\",\"tipo\":\"nota\",\"texto\":\"Pidió fechas\"}"; esperar "una nota no marca la atención" 201 .marco_atencion false
pedir_como "$ANA" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$OP2\",\"tipo\":\"whatsapp\",\"texto\":\"Le escribí\"}"; esperar "un WhatsApp sí" 201 .marco_atencion true
pedir_como "$ROSA" PATCH "$SEG/oportunidades/$OP2/asesor" "{\"version\":3,\"asesor_id\":\"$ROSA_ID\"}"; esperar "el Administrador puede ser asesor" 200
pedir_como "$ROSA" POST "/v1/empresas/$LOG/usuarios/$ANA_ID/suspender"; esperar "se suspende a Ana" 200
pedir_como "$ROSA" PATCH "$SEG/oportunidades/$OP2/asesor" "{\"version\":4,\"asesor_id\":\"$ANA_ID\"}"; esperar "una persona suspendida no puede ser asesora (422)" 422 .error.campo asesor_id
# Seguridad: sin correo verificado no se enlaza a nadie.
# Aceptación: 003-H4-E2
pedir_como "$SINV" GET "/v1/empresas/$LOG"; esperar "sin correo verificado no se enlaza (404)" 404
# La marca de seguimiento se archiva: las secciones que siguen cuentan las marcas activas de la empresa.
pedir_como "$ROSA" POST "/v1/empresas/$LOG/marcas/$MARCA/archivar"; esperar "la marca de seguimiento se archiva" 200
# Seguridad: una sesión cerrada en Keycloak deja de servir en menos de 30 s.
# Aceptación: 003-H1-E3
curl -s -o /dev/null -d client_id=crm-pruebas -d "refresh_token=$ROSA_REFRESCO" "$OIDC/logout"
sleep 16
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "sesión cerrada en Keycloak deja de servir en menos de 30 s" 401

echo "Correo: sin duplicados"
sleep 7  # dos vueltas del trabajador: si hubiera un envío de más, ya habría llegado
# Un correo por cada persona agregada con 201 en todo el E2E; el sexto es el de Eva, que agrega Juan con personas:manejar, y
# el séptimo y el octavo, los de Ana y Beto de la sección de seguimiento.
CORREOS_ESPERADOS=8
TOTAL=$(curl -s "$MAILPIT/api/v1/messages" | jq -r .messages_count)
[[ $TOTAL -eq $CORREOS_ESPERADOS ]] && echo "  ✔ $CORREOS_ESPERADOS personas agregadas, $CORREOS_ESPERADOS correos (los 409 y los 403 no mandaron nada)" || { echo "  ✘ se esperaban $CORREOS_ESPERADOS correos y hay $TOTAL"; FALLAS=$((FALLAS+1)); }
REPETIDOS=$(curl -s "$MAILPIT/api/v1/messages" | jq -r '[.messages[].To[0].Address] | group_by(.) | map(select(length > 1)) | length')
[[ $REPETIDOS -eq 0 ]] && echo "  ✔ ninguna persona recibió el aviso dos veces" || { echo "  ✘ hay personas con el aviso repetido"; FALLAS=$((FALLAS+1)); }

echo "Frontend (CORS)"
# Consulta una cabecera del preflight del pedido de publicaciones desde el origen indicado.
cors() {
  curl -s -o /dev/null -D - -X OPTIONS "$API/v1/empresas/$LOG/publicaciones/pedidos" -H "origin: $1" -H 'access-control-request-method: POST' \
    -H 'access-control-request-headers: authorization,content-type,x-request-id' | tr -d '\r' | sed -n "s/^access-control-allow-${2:-origin}: //Ip"
}
CABECERAS_CORS=$(cors http://localhost:3000 headers | tr -d ' ' | tr '[:upper:]' '[:lower:]')
[[ ",$CABECERAS_CORS," == *,x-request-id,* ]] && echo "  ✔ el navegador puede identificar el pedido de publicaciones" || { echo "  ✘ falta x-request-id en el preflight de publicaciones"; FALLAS=$((FALLAS+1)); }
[[ $(cors http://localhost:3000) == "http://localhost:3000" ]] && echo "  ✔ el frontend recibe permiso del navegador" || { echo "  ✘ el frontend no recibe permiso"; FALLAS=$((FALLAS+1)); }
[[ -z $(cors http://malicioso.example) ]] && echo "  ✔ un origen ajeno no recibe permiso" || { echo "  ✘ un origen ajeno recibió permiso"; FALLAS=$((FALLAS+1)); }

echo "Tema de login (spec 009)"
# Aceptación: 009-R6 — el E2E comprueba que la página de login del realm responde 200 y enlaza el CSS del tema.
# Aceptación: 009-R2, 009-R3 — la página de login del cliente crm-frontend (PKCE) enlaza el CSS y trae los textos del diseño.
# La página de login del cliente crm-frontend, pedida con PKCE como lo hace el frontend, debe traer el tema «crm».
RETO=$(printf %s "$(head -c 48 /dev/urandom | base64 | tr -d '=+/' | head -c 43)" | openssl dgst -sha256 -binary | base64 | tr '+/' '-_' | tr -d '=')
curl -s -o target/e2e/login.html -w '%{http_code}' "$OIDC/auth?client_id=crm-frontend&response_type=code&scope=openid&redirect_uri=http%3A%2F%2Flocalhost%3A3000%2Fauth%2Fcallback&code_challenge=$RETO&code_challenge_method=S256&state=e2e&nonce=e2e" >target/e2e/login.estado
TEXTOS_OK=1; for texto in 'Ingresa a tu cuenta' 'Correo' 'Contraseña' 'Ingresar' '¿Olvidaste tu contraseña?'; do grep -qF "$texto" target/e2e/login.html || TEXTOS_OK=0; done
[[ $(cat target/e2e/login.estado) == 200 ]] && grep -q 'login/crm/css/crm.css' target/e2e/login.html && [[ $TEXTOS_OK == 1 ]] \
  && echo "  ✔ la página de login responde 200 y enlaza el CSS del tema" || { echo "  ✘ la página de login no trae el tema (estado $(cat target/e2e/login.estado))"; FALLAS=$((FALLAS+1)); }
# Aceptación: 009-R1, 009-R5 — el realm usa el tema `crm` y el Keycloak de prueba lo monta: sirve su CSS desde /resources/…/login/crm.
CSS=$(sed -n 's/.*href="\([^"]*login\/crm\/css\/crm.css\)".*/\1/p' target/e2e/login.html | head -1)
[[ -n $CSS && $(curl -s -o /dev/null -w '%{http_code} %{content_type}' "${REALM%/realms/crm}$CSS") == "200 text/css"* ]] \
  && echo "  ✔ Keycloak sirve el CSS del tema" || { echo "  ✘ Keycloak no sirve el CSS del tema"; FALLAS=$((FALLAS+1)); }
LOGO=${CSS%css/crm.css}img/logo-renaser.png
[[ -n $CSS && $(curl -s -o /dev/null -w '%{http_code} %{content_type}' "${REALM%/realms/crm}$LOGO") == "200 image/png"* ]] \
  && echo "  ✔ Keycloak sirve el logo del tema" || { echo "  ✘ Keycloak no sirve el logo del tema"; FALLAS=$((FALLAS+1)); }
# Aceptación: 009-R4 — ningún origen externo en el tema (los colores y prefers-color-scheme solo se vieron en capturas).
# Seguridad: el tema no carga nada de fuera (privacidad y funcionar sin internet).
! grep -rqE 'https?://|@import|<script' deploy/local/keycloak/themes/crm \
  && echo "  ✔ el tema no pide recursos externos" || { echo "  ✘ el tema pide recursos externos"; FALLAS=$((FALLAS+1)); }

echo "Opciones de ingreso (spec 011)"
# Aceptación: 011-R1, 011-R1b, 011-R2, 011-R3, 011-R4, 011-R5, 011-R6 — scripts/e2e-ingreso.py recorre Keycloak real como un
# navegador (sin registro, Google, primer ingreso externo sin enlazar solo, OTP obligatorio, recuperar contraseña, password
# grant con OTP y fuerza bruta, tuteo) y lo de arriba revisa el JSON del realm.
# Aceptación: 011-R7 — keycloak-prueba.sh levanta Keycloak con su Mailpit y el E2E lee el correo por su API (el compose
# no se levanta aquí).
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

# El agente de publicaciones, con los servicios falsos y el servicio real (scripts/e2e/agente.sh).
source scripts/e2e/agente.sh
# El agente prueba el filtro de roles con las fuentes que sube probar_documentos (spec 025).
source scripts/e2e/documentos.sh
probar_agente
# Ya se comprobaron los seis trabajos de 012. La imagen para 023 necesita el puente antes de agotar su cupo en 022.
preparar_imagen_para_tres_redes "$ROSA2"
# Studios (spec 041, scripts/e2e/studios.sh): del material al MP4 aprobado, con FFmpeg real, Whisper y la IA simulados.
source scripts/e2e/studios.sh
probar_studios
# El aviso a Coordinación cuando la IA se detiene (spec 022), con el puente de imágenes sin cupo (scripts/e2e/aviso_ia.sh).
source scripts/e2e/aviso_ia.sh
probar_aviso_ia

# Las invitaciones (spec 013, pieza B), con Keycloak y Mailpit reales (scripts/e2e/invitaciones.sh). Sus correos se suman a los
# que el registro del servicio debe contar al final.
source scripts/e2e/invitaciones.sh
probar_invitaciones
CORREOS_ESPERADOS=$((CORREOS_ESPERADOS + CORREOS_DE_INVITACIONES))
# Las marcas por persona (spec 019, scripts/e2e/marcas_por_persona.sh): usa las publicaciones que dejó el agente.
source scripts/e2e/marcas_por_persona.sh; probar_marcas_por_persona

# El filtro por marca en chats y seguimiento (spec 028, scripts/e2e/filtro_marca.sh): usa los números, las marcas y las personas de arriba.
source scripts/e2e/filtro_marca.sh; probar_filtro_marca

# Ventas y eventos (spec 020, scripts/e2e/fase5.sh): crear evento, inscribir, captura validada, check-in con deuda y deshacer,
# pago duplicado con devolución aprobada por Gerencia, y una oferta de la lista de espera que vence y pasa sola al siguiente.
# Aceptación: 020-H3, 020-H4
source scripts/e2e/fase5.sh; probar_fase5

# La página de pago (spec 029, scripts/e2e/pagina_pago.sh): ajustes de cobro, enlace, página sin sesión, captura y validación.
# Aceptación: 029-R1, 029-R3, 029-R6
source scripts/e2e/pagina_pago.sh; probar_pagina_pago

# Aceptación: 030-R1 — la misma empresa usa ventas, campañas y aprobación sin cambiar de API.
# Conserva la sesión de Juan al cambiar el rol y recupera su rol original tras probar ambos contratos.
# Aceptación: 032-R1, 032-R2, 032-R3, 024-A37
source scripts/e2e/meta.sh
source scripts/e2e/campanas.sh
probar_coordinacion() {
  local ROSA3=$ROSA5 juan original coordinacion
  pedir_como "$ROSA5" GET "/v1/empresas/$LOG/roles"
  coordinacion=$(jq -r '.[] | select(.nombre=="Coordinación de marketing") | .id' <<<"$CUERPO")
  pedir_como "$ROSA5" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  original=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .rol.id' <<<"$CUERPO")
  cambiar_rol_de_juan "$juan" "$coordinacion"
  esperar "Juan entra como Coordinación" 200 .rol.nombre "Coordinación de marketing"
  probar_aprobar_publicar "$ROSA5" "$ATC5" "$JUAN5"
  # Aceptación: 031-R5
  probar_campanas "$JUAN5"
  cambiar_rol_de_juan "$juan" "$original"; esperar "Juan recupera su rol" 200 .rol.id "$original"
}
probar_coordinacion

# Seguridad: ni el reto, ni la clave, ni la credencial del proveedor aparecen en las trazas.
if grep -Fq -e "$TOKEN_META" -e "$FIRMA_META" -e "$RETO_META" "$REGISTRO" target/e2e/meta.log; then
  echo "  ✘ hay credenciales de Meta en el registro"
  FALLAS=$((FALLAS+1))
else
  echo "  ✔ registro sin credenciales de Meta"
fi

# ZAP agrega personas a su propia empresa, con direcciones de ataque: el trabajador manda sus avisos y rechaza las que no
# son direcciones (un ERROR «correo fallido»). Se anota hasta dónde llegaba el registro para contar los correos del E2E sin
# los de ZAP.
LINEAS_ANTES_DE_ZAP=$(wc -l <"$REGISTRO")
echo "Cabeceras de seguridad (issue #8)"
# Aceptación: 005-R7 — toda respuesta lleva X-Content-Type-Options: nosniff: buenas, errores, 404, salud y el preflight de CORS.
nosniff() { # nosniff DESCRIPCIÓN [ARGS DE curl…] → ✔ si la respuesta trae la cabecera
  local que=$1; shift
  curl -s -o /dev/null -D - "$@" | tr -d '\r' | grep -qi '^x-content-type-options: nosniff$' \
    && echo "  ✔ $que lleva nosniff" || { echo "  ✘ $que no lleva X-Content-Type-Options: nosniff"; FALLAS=$((FALLAS+1)); }
}
nosniff "GET /salud" "$API/salud"
nosniff "GET /openapi.json" "$API/openapi.json"
nosniff "una respuesta buena de /v1" -H "authorization: Bearer $ADMIN" "$API/v1/empresas?limite=1"
nosniff "un 401 de /v1" "$API/v1/empresas"
nosniff "un 404 de una ruta que no existe" -H "authorization: Bearer $ADMIN" "$API/v1/no-existe"
nosniff "un 422 de /v1" -H "authorization: Bearer $ADMIN" -H 'content-type: application/json' -d '{"nombre":"X","slug":"ab"}' "$API/v1/empresas"
nosniff "el preflight de CORS" -X OPTIONS "$API/v1/empresas" -H 'origin: http://localhost:3000' -H 'access-control-request-method: GET'

echo "Seguridad (ZAP)"
# ZAP ataca de verdad (crea, cambia y suspende), así que tiene su propia empresa, su persona y su rol, y los demás
# datos del E2E no se tocan. Va con un token nuevo: el de arriba tiene pocos minutos de vida.
pedir POST /v1/empresas "{\"nombre\":\"Objetivo de ZAP\",\"slug\":\"e2e-zap-$RANDOM$RANDOM\"}"; esperar "empresa para ZAP" 201
ZAP_EMPRESA=$(jq -r .id <<<"$CUERPO")
pedir GET "/v1/empresas/$ZAP_EMPRESA/roles"; ZAP_ROL=$(jq -r '.[] | select(.nombre=="Marketing") | .id' <<<"$CUERPO")
pedir POST "/v1/empresas/$ZAP_EMPRESA/usuarios" "{\"correo\":\"zap@renaser.pe\",\"nombre\":\"Persona de ZAP\",\"rol_id\":\"$ZAP_ROL\"}"
esperar "persona para ZAP" 201
ZAP_USUARIO=$(jq -r .usuario_id <<<"$CUERPO")
sesion plataforma ADMIN
if scripts/seguridad.sh "$API" "$ADMIN" "$ZAP_EMPRESA" "$ZAP_USUARIO" "$ZAP_ROL"; then
  echo "  ✔ ZAP: nada de riesgo medio ni alto (reporte en target/seguridad/)"
else
  echo "  ✘ ZAP halló algo de riesgo medio o alto, o no pudo correr (ver arriba y target/seguridad/)"; FALLAS=$((FALLAS+1))
fi
# Aceptación: 005-R7 — ZAP deja de dar la alerta baja «X-Content-Type-Options Header Missing».
if [[ -s target/seguridad/informe.json ]]; then
  FALTAN=$(jq '[.site[].alerts[] | select(.name | test("X-Content-Type-Options"))] | length' target/seguridad/informe.json)
  [[ $FALTAN -eq 0 ]] && echo "  ✔ ZAP ya no da la alerta «X-Content-Type-Options Header Missing»" \
    || { echo "  ✘ ZAP todavía da la alerta de X-Content-Type-Options ($FALTAN)"; FALLAS=$((FALLAS+1)); }
fi

echo "Apagado ordenado y registro"
# Aceptación: 001-R17 — el servicio se apaga ordenadamente.
kill -TERM "$PID"; wait "$PID" 2>/dev/null || true; PID=""
grep -q "crm-backend apagado" "$REGISTRO" && echo "  ✔ se apagó ordenadamente" || { echo "  ✘ no registró el apagado"; FALLAS=$((FALLAS+1)); }
# Seguridad: cada acceso negado queda en el registro y el registro no guarda tokens ni secretos.
NEGADOS=$(grep -c "acceso negado" "$REGISTRO" || true)
if [[ $NEGADOS -ge 4 ]] && ! grep -E "eyJ|solo-desarrollo" "$REGISTRO" >/dev/null; then
  echo "  ✔ cada negación quedó en el registro ($NEGADOS) sin tokens ni secretos"
else
  echo "  ✘ faltan negaciones en el registro ($NEGADOS) o hay un token o secreto"; FALLAS=$((FALLAS+1))
fi
ENVIADOS=$(head -n "$LINEAS_ANTES_DE_ZAP" "$REGISTRO" | grep -c "correo enviado" || true)
if [[ $ENVIADOS -eq $CORREOS_ESPERADOS ]] && ! grep -E "@renaser\.pe" "$REGISTRO" >/dev/null; then
  echo "  ✔ el registro dice que se enviaron los $ENVIADOS correos y no lleva ninguna dirección"
else
  echo "  ✘ el registro debía decir $CORREOS_ESPERADOS correos enviados sin direcciones (dice $ENVIADOS)"; FALLAS=$((FALLAS+1))
fi
# Ningún ERROR ni pánico, salvo los «correo fallido: no se intenta más» de las direcciones de ataque que ZAP agregó.
ERRORES=$({ head -n "$LINEAS_ANTES_DE_ZAP" "$REGISTRO"; tail -n +"$((LINEAS_ANTES_DE_ZAP + 1))" "$REGISTRO" | grep -v "ERROR correo fallido: no se intenta más" || true; } | grep -E "ERROR|panicked" || true)
if [[ -n $ERRORES ]]; then
  echo "  ✘ el registro tiene errores:"; head -5 <<<"$ERRORES"; FALLAS=$((FALLAS+1))
else
  echo "  ✔ el registro no tiene ERROR ni pánicos"
fi
revisar_registro_del_agente
revisar_registro_de_documentos
[[ $FALLAS -eq 0 ]] && echo "✔ E2E: todo pasó" || echo "✘ E2E: $FALLAS fallas"
exit "$FALLAS"
