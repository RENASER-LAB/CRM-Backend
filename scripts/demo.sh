#!/usr/bin/env bash
# Demo LOCAL del backend (nunca en producción): levanta PostgreSQL, Keycloak, Mailpit y Swagger con deploy/local, arranca
# el servicio en http://127.0.0.1:3700 con el agente de publicaciones contra servicios FALSOS (sin red externa ni cupo de
# ChatGPT, igual que el E2E) y carga los datos de prueba con scripts/datos-demo.sh.
#
#   scripts/demo.sh           levanta todo y deja el servicio corriendo en segundo plano (no lo corras dentro de
#                             pesado.sh: compila con él por dentro)
#   scripts/demo.sh limpio    lo mismo, pero antes borra la base local de demo y recrea Keycloak (realm nuevo). Úsalo
#                             si cambió el realm: al reimportarlo, las cuentas cambian de id y el backend (con razón) no
#                             deja que una cuenta nueva tome a una persona ya enlazada a la anterior.
#   scripts/demo.sh parar     detiene el servicio y los falsos (la base y Keycloak siguen; para bajarlos:
#                             docker compose -f deploy/local/compose.yaml down)
#
# Registros en target/demo/. Si el realm «crm» ya existía en Keycloak, sus usuarios nuevos no se importan solos: para
# reimportarlo hay que borrar el volumen de Keycloak (docker compose -f deploy/local/compose.yaml down -v borra también
# la base local).
set -euo pipefail
cd "$(dirname "$0")/.."
DIR=target/demo
mkdir -p "$DIR"

# sin_candados CMD... → corre CMD en segundo plano sin los descriptores heredados (más allá de 0, 1 y 2). Si este script
# corre dentro de pesado.sh (flock), el servicio y los falsos heredarían el candado de la máquina y lo sostendrían mientras
# vivan, frenando toda compilación de las demás sesiones (incidente de la demo del 2026-12-16).
sin_candados() {
  (
    for fd in /proc/$BASHPID/fd/*; do
      fd=${fd##*/}; [[ $fd -gt 2 ]] && eval "exec $fd>&-" 2>/dev/null || true
    done
    exec "$@"
  ) &
}

# parar_pid ARCHIVO → detiene el proceso cuyo pid quedó en ese archivo, si sigue vivo.
parar_pid() { [[ -f $1 ]] && kill "$(cat "$1")" 2>/dev/null || true; rm -f "$1"; }

if [[ ${1:-} == parar ]]; then
  parar_pid "$DIR/api.pid"; parar_pid "$DIR/falsos.pid"
  echo "✔ servicio y falsos detenidos"
  exit 0
fi
case ${1:-} in
  "") ;;
  limpio)
    echo "▶ borrando la base local de demo y recreando Keycloak (solo deploy/local de este proyecto)"
    docker compose -f deploy/local/compose.yaml down -v >/dev/null ;;
  *) echo "uso: scripts/demo.sh [limpio|parar]" >&2; exit 1 ;;
esac
parar_pid "$DIR/api.pid"; parar_pid "$DIR/falsos.pid"

echo "▶ PostgreSQL, Keycloak, Mailpit y Swagger (deploy/local)"
docker compose -f deploy/local/compose.yaml up -d >/dev/null
echo "▶ compilando el servicio y los servicios falsos del agente (con pesado.sh, uno a la vez en la máquina)"
PESADO=$HOME/.config/renaser-e2e/herramientas/pesado.sh
if [[ -x $PESADO ]]; then
  "$PESADO" cargo build -q --locked -p crm-api
  "$PESADO" cargo build -q --locked -p ia-outbound --example servicios_falsos
else
  cargo build -q --locked -p crm-api
  cargo build -q --locked -p ia-outbound --example servicios_falsos
fi

# Servicios falsos del agente (puente de imágenes, render y texto de ChatGPT), con un token inventado en cada corrida.
TOKEN_PUENTE="demo-puente-$RANDOM$RANDOM"
: >"$DIR/falsos.salida"
sin_candados env FALSO_PUENTE_TOKEN=$TOKEN_PUENTE ./target/debug/examples/servicios_falsos >"$DIR/falsos.salida" 2>"$DIR/falsos.log"
echo $! >"$DIR/falsos.pid"
for _ in $(seq 1 60); do [[ $(grep -c '^[a-z]*=http://127.0.0.1:' "$DIR/falsos.salida") -ge 3 ]] && break; sleep 0.5; done
falso() { sed -n "s/^$1=//p" "$DIR/falsos.salida"; }
[[ -n $(falso puente) ]] || { echo "los servicios falsos no levantaron (ver $DIR/falsos.log)" >&2; exit 1; }
# La sesión de ChatGPT es de mentira: solo la acepta el falso.
rm -rf "$DIR/archivos" "$DIR/sesiones"; mkdir -p "$DIR/archivos" "$DIR/sesiones/demo-chatgpt"
chmod 700 "$DIR/sesiones" "$DIR/sesiones/demo-chatgpt"
printf '{"access_token":"demo-texto","refresh_token":"demo-refresco","expires_at":%d,"account_id":"cuenta-demo"}' \
  "$(( $(date +%s) + 86400 ))" >"$DIR/sesiones/demo-chatgpt/chatgpt.json"
chmod 600 "$DIR/sesiones/demo-chatgpt/chatgpt.json"

echo "▶ servicio en http://127.0.0.1:3700"
REALM=http://127.0.0.1:18450/realms/crm
for _ in $(seq 1 90); do curl -sf "$REALM/.well-known/openid-configuration" -o /dev/null && break; sleep 1; done
sin_candados env DATABASE_URL=postgres://crm_app:solo-desarrollo@127.0.0.1:15450/crm \
  DATABASE_URL_MIGRACIONES=postgres://crm_migraciones:solo-desarrollo@127.0.0.1:15450/crm \
  CRM_DIRECCION=127.0.0.1:3700 RUST_LOG=info CRM_ORIGENES_CORS=http://localhost:3000 \
  KEYCLOAK_EMISOR=$REALM KEYCLOAK_INTROSPECCION=$REALM/protocol/openid-connect/token/introspect \
  KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=solo-desarrollo-crm-backend \
  CRM_SMTP_MODO=local CRM_SMTP_HOST=127.0.0.1 CRM_SMTP_PUERTO=11025 CRM_SMTP_REMITENTE="CRM Renaser <crm@renaser.pe>" \
  CRM_AGENTE_ENCENDIDO=true CRM_PUENTE_CHATGPT_URL="$(falso puente)" CRM_PUENTE_CHATGPT_TOKEN="$TOKEN_PUENTE" \
  CRM_RENDER_URL="$(falso render)" CRM_TEXTO_CHATGPT_URL="$(falso texto)" \
  CRM_ARCHIVOS_DIR="$PWD/$DIR/archivos" CRM_SESIONES_CHATGPT_DIR="$PWD/$DIR/sesiones" \
  ./target/debug/crm-api >"$DIR/servicio.log" 2>&1
echo $! >"$DIR/api.pid"
for _ in $(seq 1 60); do curl -sf http://127.0.0.1:3700/listo -o /dev/null && break; sleep 0.5; done
curl -sf http://127.0.0.1:3700/listo -o /dev/null || { echo "el servicio no quedó listo (ver $DIR/servicio.log)" >&2; exit 1; }

# El servicio y los falsos no deben quedarse con el candado de compilación de la máquina (incidente I-003).
CANDADO=$HOME/.config/renaser-e2e/locks/maquina.lock
if [[ -f $CANDADO ]] && ! flock -n "$CANDADO" true; then
  for pid in $(cat "$DIR/api.pid" "$DIR/falsos.pid"); do
    if ls -l /proc/"$pid"/fd 2>/dev/null | grep -q "$CANDADO"; then
      echo "✘ el proceso $pid de la demo quedó con el candado de compilación: se detiene la demo" >&2
      parar_pid "$DIR/api.pid"; parar_pid "$DIR/falsos.pid"; exit 1
    fi
  done
fi

echo "▶ datos de prueba"
scripts/datos-demo.sh http://127.0.0.1:3700 "$REALM"
cat <<'FIN'

✔ Demo lista
  API ............ http://127.0.0.1:3700   (salud: /salud · listo: /listo)
  Swagger ........ http://127.0.0.1:18460
  Correos ........ http://127.0.0.1:18470  (Mailpit)
  Keycloak ....... http://127.0.0.1:18450  (consola: admin / solo-desarrollo)
  Personas ....... plataforma, rosa (Administrador), juan (Gerencia), ana (Atención al cliente),
                   luis (Coordinación de marketing), mia (Marketing) · clave «solo-pruebas»
  Segundo factor . scripts/codigo-otp.sh  (el mismo para todas las cuentas de prueba)
  Detener ........ scripts/demo.sh parar
FIN
