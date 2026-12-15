#!/usr/bin/env bash
# E2E: levanta PostgreSQL 18 y Keycloak de prueba, arranca el servicio de verdad y le hace pedidos HTTP reales con
# curl y tokens reales de Keycloak, como lo haría el frontend. Al final revisa el registro del servicio: un ERROR o un pánico hace fallar.
# Nunca apunta a producción. Sale con 0 solo si todo pasa. Deja el registro en target/e2e/servicio.log.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }

BD="crm-bd-e2e-$$"
KC="crm-kc-e2e-$$"
REGISTRO=target/e2e/servicio.log
mkdir -p target/e2e
PID=""
limpiar() {
  [[ -n $PID ]] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null
  scripts/bd-prueba.sh borrar "$BD"
  scripts/keycloak-prueba.sh borrar "$KC"
}
trap limpiar EXIT

{ read -r URL_BD; read -r URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
REALM=$(scripts/keycloak-prueba.sh levantar "$KC")
OIDC=$REALM/protocol/openid-connect
PUERTO=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
cargo build -q --locked -p crm-api
DATABASE_URL=$URL_BD DATABASE_URL_MIGRACIONES=$URL_MIGRACIONES CRM_DIRECCION=127.0.0.1:$PUERTO RUST_LOG=info \
  KEYCLOAK_EMISOR=$REALM KEYCLOAK_INTROSPECCION=$OIDC/token/introspect \
  KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=solo-desarrollo-crm-backend \
  ./target/debug/crm-api >"$REGISTRO" 2>&1 &
PID=$!
API=http://127.0.0.1:$PUERTO
for _ in $(seq 1 60); do curl -sf "$API/listo" -o /dev/null && break; sleep 0.5; done

FALLAS=0
# sesion USUARIO VARIABLE → pide un token real a Keycloak (cliente de pruebas «crm-pruebas») y lo deja en VARIABLE;
# el refresh queda en VARIABLE_REFRESCO, para cerrar la sesión.
sesion() {
  local r; r=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d "username=$1" -d password=solo-pruebas "$OIDC/token")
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
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"juan@renaser.pe\",\"nombre\":\"Juan Pérez\",\"rol_id\":\"$GER\"}"; esperar "y a alguien de Gerencia" 201
pedir POST "/v1/empresas/$LOG/usuarios" "{\"correo\":\"sinverificar@renaser.pe\",\"nombre\":\"Sin Verificar\",\"rol_id\":\"$ADM\"}"; esperar "y a alguien sin correo verificado" 201
sesion rosa ROSA; sesion juan JUAN; sesion sinverificar SINV
# Aceptación: 003-H4-E1 — Rosa entra con su cuenta de Keycloak y la enlazan por su correo verificado.
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "Rosa entra y ve su empresa" 200 .id "$LOG"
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
# Seguridad: sin correo verificado no se enlaza a nadie.
# Aceptación: 003-H4-E2
pedir_como "$SINV" GET "/v1/empresas/$LOG"; esperar "sin correo verificado no se enlaza (404)" 404
# Seguridad: una sesión cerrada en Keycloak deja de servir en menos de 30 s.
# Aceptación: 003-H1-E3
curl -s -o /dev/null -d client_id=crm-pruebas -d "refresh_token=$ROSA_REFRESCO" "$OIDC/logout"
sleep 16
pedir_como "$ROSA" GET "/v1/empresas/$LOG"; esperar "sesión cerrada en Keycloak deja de servir en menos de 30 s" 401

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
if grep -E "ERROR|panicked" "$REGISTRO" >/dev/null; then
  echo "  ✘ el registro tiene errores:"; grep -E "ERROR|panicked" "$REGISTRO" | head -5; FALLAS=$((FALLAS+1))
else
  echo "  ✔ el registro no tiene ERROR ni pánicos"
fi
[[ $FALLAS -eq 0 ]] && echo "✔ E2E: todo pasó" || echo "✘ E2E: $FALLAS fallas"
exit "$FALLAS"
