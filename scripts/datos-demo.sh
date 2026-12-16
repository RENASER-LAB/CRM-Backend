#!/usr/bin/env bash
# Datos para probar el CRM en LOCAL (nunca en producción): con el backend y Keycloak corriendo, crea la empresa
# «Renaser» y agrega a rosa como Administrador y a juan como Gerencia, por la API real y como admin-plataforma.
# Se puede repetir: si la empresa o las personas ya existen, las deja como están.
#
#   scripts/datos-demo.sh [URL_API] [URL_REALM]
#     por defecto http://127.0.0.1:3700 y http://127.0.0.1:18450/realms/crm
set -euo pipefail
cd "$(dirname "$0")/.."
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }
API=${1:-http://127.0.0.1:3700}
REALM=${2:-http://127.0.0.1:18450/realms/crm}
[[ $API =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?$ ]] || { echo "solo contra la API local" >&2; exit 1; }

# Token de admin-plataforma con el cliente de pruebas (contraseña + segundo factor de prueba).
TOKEN=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d username=plataforma -d password=solo-pruebas \
  -d "totp=$(scripts/codigo-otp.sh)" "$REALM/protocol/openid-connect/token" | jq -r '.access_token // empty')
[[ -n $TOKEN ]] || { echo "no se pudo entrar como plataforma (¿Keycloak corriendo? ¿se usó ya este código? reintenta en 30 s)" >&2; exit 1; }
api() { curl -s -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' "$@"; }

# La empresa: se crea, o se busca por su slug si ya existía.
EMP=$(api -X POST "$API/v1/empresas" -d '{"nombre":"Renaser","slug":"renaser"}' | jq -r '.id // empty')
[[ -n $EMP ]] || EMP=$(api "$API/v1/empresas?limite=100" | jq -r '.datos[] | select(.slug=="renaser") | .id')
[[ -n $EMP ]] || { echo "no se pudo crear ni encontrar la empresa «renaser»" >&2; exit 1; }
ROLES=$(api "$API/v1/empresas/$EMP/roles")
rol() { jq -r --arg n "$1" '.[] | select(.nombre==$n) | .id' <<<"$ROLES"; }

# agregar CORREO NOMBRE ROL: 201 si es nueva; 409 si ya estaba (se deja igual).
agregar() {
  local estado
  estado=$(api -o /dev/null -w '%{http_code}' -X POST "$API/v1/empresas/$EMP/usuarios" \
    -d "$(jq -n --arg c "$1" --arg n "$2" --arg r "$(rol "$3")" '{correo:$c, nombre:$n, rol_id:$r}')")
  case $estado in 201) echo "  ✔ $1 agregada como $3";; 409) echo "  · $1 ya estaba";; *) echo "  ✘ $1: estado $estado" >&2; exit 1;; esac
}
echo "Empresa Renaser: $EMP"
agregar rosa@renaser.pe "Rosa Quispe" Administrador
agregar juan@renaser.pe "Juan Pérez" Gerencia
echo "Listo. Entra desde el frontend con rosa o juan (clave «solo-pruebas»; código: scripts/codigo-otp.sh)."
