#!/usr/bin/env bash
# E2E de la fase 1: levanta PostgreSQL 18 de prueba, arranca el servicio de verdad y le hace pedidos HTTP reales con
# curl, como lo haría el frontend. Al final revisa el registro del servicio: un ERROR o un pánico hace fallar.
# Nunca apunta a producción. Sale con 0 solo si todo pasa. Deja el registro en target/e2e/servicio.log.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }

BD="crm-bd-e2e-$$"
REGISTRO=target/e2e/servicio.log
mkdir -p target/e2e
PID=""
limpiar() {
  [[ -n $PID ]] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null
  scripts/bd-prueba.sh borrar "$BD"
}
trap limpiar EXIT

{ read -r URL_BD; read -r URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
PUERTO=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
cargo build -q --locked -p crm-api
DATABASE_URL=$URL_BD DATABASE_URL_MIGRACIONES=$URL_MIGRACIONES CRM_DIRECCION=127.0.0.1:$PUERTO RUST_LOG=info ./target/debug/crm-api >"$REGISTRO" 2>&1 &
PID=$!
API=http://127.0.0.1:$PUERTO
for _ in $(seq 1 60); do curl -sf "$API/listo" -o /dev/null && break; sleep 0.5; done

FALLAS=0
# pedir MÉTODO RUTA [JSON] → deja el estado en $ESTADO y el cuerpo en $CUERPO
pedir() {
  local args=(-s -o target/e2e/cuerpo.json -w '%{http_code}' -X "$1" "$API$2")
  [[ $# -ge 3 ]] && args+=(-H 'content-type: application/json' -d "$3")
  ESTADO=$(curl "${args[@]}"); CUERPO=$(cat target/e2e/cuerpo.json)
}
esperar() { # esperar DESCRIPCIÓN ESTADO_ESPERADO [FILTRO_JQ VALOR_ESPERADO]
  local ok=1
  [[ $ESTADO == "$2" ]] || ok=0
  if [[ $# -ge 4 && $ok -eq 1 ]]; then [[ $(jq -r "$3" <<<"$CUERPO") == "$4" ]] || ok=0; fi
  if [[ $ok -eq 1 ]]; then echo "  ✔ $1"; else echo "  ✘ $1 (estado $ESTADO, cuerpo $CUERPO)"; FALLAS=$((FALLAS+1)); fi
}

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
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"ana.torres@renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$ROL\"}"
esperar "dos veces en la misma empresa es 409" 409 .error.codigo ya_existe
pedir PATCH "/v1/empresas/$EMP/usuarios/$USU" "{\"version\":1,\"rol_id\":\"$OTRO\"}"; esperar "cambiar rol" 200 .rol.nombre Gerencia
pedir POST "/v1/empresas/$EMP/usuarios/$USU/suspender"; esperar "suspender membresía" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios/$USU/activar"; esperar "reactivar membresía" 200 .estado activa
pedir POST "/v1/empresas/$EMP/suspender"; esperar "suspender empresa" 200 .estado suspendida
pedir POST "/v1/empresas/$EMP/usuarios" "{\"correo\":\"luis@renaser.pe\",\"nombre\":\"Luis Paredes\",\"rol_id\":\"$ROL\"}"
esperar "empresa suspendida no acepta cambios" 409 .error.codigo empresa_suspendida
pedir GET "/v1/empresas/$EMP/usuarios"; esperar "pero se puede leer" 200 '.datos | length' 1

echo "Apagado ordenado y registro"
kill -TERM "$PID"; wait "$PID" 2>/dev/null || true; PID=""
grep -q "crm-backend apagado" "$REGISTRO" && echo "  ✔ se apagó ordenadamente" || { echo "  ✘ no registró el apagado"; FALLAS=$((FALLAS+1)); }
if grep -E "ERROR|panicked" "$REGISTRO" >/dev/null; then
  echo "  ✘ el registro tiene errores:"; grep -E "ERROR|panicked" "$REGISTRO" | head -5; FALLAS=$((FALLAS+1))
else
  echo "  ✔ el registro no tiene ERROR ni pánicos"
fi
[[ $FALLAS -eq 0 ]] && echo "✔ E2E: todo pasó" || echo "✘ E2E: $FALLAS fallas"
exit "$FALLAS"
