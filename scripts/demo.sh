#!/usr/bin/env bash
# Demo LOCAL del backend (nunca en producción): levanta PostgreSQL, Keycloak, Mailpit y Swagger con deploy/local, arranca
# el servicio en http://127.0.0.1:3700 con TODAS sus partes encendidas contra servicios FALSOS (sin red externa ni cupo de
# ChatGPT, igual que el E2E): agente, vectores de documentos, publicar, generador de landings, Meta y Studios. Después carga
# los datos de prueba con scripts/datos-demo.sh. Que cada parte funcione lo comprueba scripts/demo-comprobar.sh.
#
#   scripts/demo.sh           levanta todo y deja el servicio corriendo en segundo plano (no lo corras dentro de
#                             pesado.sh: compila con él por dentro)
#   scripts/demo.sh limpio    lo mismo, pero antes borra la base local de demo y recrea Keycloak (realm nuevo). Úsalo
#                             si cambió el realm: al reimportarlo, las cuentas cambian de id y el backend (con razón) no
#                             deja que una cuenta nueva tome a una persona ya enlazada a la anterior.
#   scripts/demo.sh parar     detiene el servicio y los falsos (la base y Keycloak siguen; para bajarlos:
#                             docker compose -f deploy/local/compose.yaml down)
#
#   CRM_DEMO_SIN_COMPILAR=1 scripts/demo.sh …   usa lo ya compilado: no espera a que otras sesiones dejen libre la cola de compilar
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

# parar_pid ARCHIVO → detiene el proceso cuyo pid quedó en ese archivo, solo si es uno de la demo: tras reiniciar la máquina, ese
# número puede ser de otro programa (issue #129).
parar_pid() {
  local pid; pid=$(cat "$1" 2>/dev/null || true)
  if [[ -n $pid ]] && tr '\0' ' ' 2>/dev/null <"/proc/$pid/cmdline" | grep -qE 'target/debug/(crm-api|examples/(servicios_falsos|render_paginas))|scripts/e2e/meta_local\.py'; then
    kill "$pid" 2>/dev/null || true
  fi
  rm -f "$1"
}

# parar_todo → detiene el servicio y todos los falsos.
parar_todo() { local p; for p in api falsos paginas meta; do parar_pid "$DIR/$p.pid"; done; }

if [[ ${1:-} == parar ]]; then
  parar_todo
  echo "✔ servicio y falsos detenidos"
  exit 0
fi
case ${1:-} in
  "") ;;
  limpio)
    echo "▶ borrando la base local de demo y recreando Keycloak (solo deploy/local de este proyecto)"
    docker compose -f deploy/local/compose.yaml down -v >/dev/null
    # Los archivos van con la base: sin ella no sirven, y con ella no se borran (las publicaciones y los videos los usan).
    rm -rf "$DIR/archivos" "$DIR/studios" ;;
  *) echo "uso: scripts/demo.sh [limpio|parar]" >&2; exit 1 ;;
esac
parar_todo

echo "▶ PostgreSQL, Keycloak, Mailpit y Swagger (deploy/local)"
docker compose -f deploy/local/compose.yaml up -d >/dev/null
echo "▶ compilando el servicio y los servicios falsos del agente (con pesado.sh, uno a la vez en la máquina)"
PESADO=$HOME/.config/renaser-e2e/herramientas/pesado.sh
if [[ ${CRM_DEMO_SIN_COMPILAR:-} == 1 && -x target/debug/crm-api && -x target/debug/examples/servicios_falsos && -x target/debug/examples/render_paginas && -x target/debug/examples/recibir_mensaje ]]; then
  echo "  · se usa lo ya compilado (del $(date -r target/debug/crm-api '+%d/%m a las %H:%M')); si el código cambió después, quita CRM_DEMO_SIN_COMPILAR"
elif [[ -x $PESADO ]]; then
  "$PESADO" cargo build -q --locked -p crm-api --bins --example recibir_mensaje --example render_paginas
  "$PESADO" cargo build -q --locked -p ia-outbound --example servicios_falsos
else
  cargo build -q --locked -p crm-api --bins --example recibir_mensaje --example render_paginas
  cargo build -q --locked -p ia-outbound --example servicios_falsos
fi

# Servicios falsos del agente (puente de imágenes, render, texto de ChatGPT y vectores), con claves inventadas en cada corrida.
TOKEN_PUENTE="demo-puente-$RANDOM$RANDOM"
CLAVE_EMBEDDINGS="sk-demo-$RANDOM$RANDOM"
: >"$DIR/falsos.salida"
sin_candados env FALSO_PUENTE_TOKEN=$TOKEN_PUENTE FALSO_EMBEDDINGS_CLAVE=$CLAVE_EMBEDDINGS ./target/debug/examples/servicios_falsos >"$DIR/falsos.salida" 2>"$DIR/falsos.log"
echo $! >"$DIR/falsos.pid"
for _ in $(seq 1 60); do [[ $(grep -c '^[a-z]*=http://127.0.0.1:' "$DIR/falsos.salida") -ge 4 ]] && break; sleep 0.5; done
falso() { sed -n "s/^$1=//p" "$DIR/falsos.salida"; }
[[ -n $(falso puente) && -n $(falso embeddings) ]] || { echo "los servicios falsos no levantaron (ver $DIR/falsos.log)" >&2; exit 1; }
# El render de landings y Meta, cada uno con su falso. Meta exige su token, inventado aquí.
: >"$DIR/paginas.salida"
sin_candados ./target/debug/examples/render_paginas >"$DIR/paginas.salida" 2>"$DIR/paginas.log"
echo $! >"$DIR/paginas.pid"
TOKEN_META=$(cat /proc/sys/kernel/random/uuid)
: >"$DIR/meta.puerto"
sin_candados env CRM_META_TOKEN_LOCAL="$TOKEN_META" python3 -I scripts/e2e/meta_local.py >"$DIR/meta.puerto" 2>"$DIR/meta.log"
echo $! >"$DIR/meta.pid"
for _ in $(seq 1 60); do [[ -s $DIR/paginas.salida && -s $DIR/meta.puerto ]] && break; sleep 0.5; done
[[ -s $DIR/paginas.salida && -s $DIR/meta.puerto ]] || { echo "no levantó el render de páginas o Meta (ver $DIR/paginas.log y $DIR/meta.log)" >&2; exit 1; }
# La clave de los vectores vive en un archivo, como en producción; el servicio nunca la recibe por la base.
rm -rf "$DIR/claves-ia"; mkdir -p "$DIR/claves-ia"; chmod 700 "$DIR/claves-ia"
printf '%s' "$CLAVE_EMBEDDINGS" >"$DIR/claves-ia/demo-openai"; chmod 600 "$DIR/claves-ia/demo-openai"
mkdir -p "$DIR/studios/entrada" "$DIR/studios/salida" "$DIR/studios/trabajo"
# La sesión de ChatGPT es de mentira: solo la acepta el falso.
rm -rf "$DIR/sesiones"; mkdir -p "$DIR/archivos" "$DIR/sesiones/demo-chatgpt"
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
  CRM_IA_CLAVES="$PWD/$DIR/claves-ia" CRM_EMBEDDINGS_URL="$(falso embeddings)/v1" \
  CRM_KEYCLOAK_INVITACIONES_CLIENTE=crm-invitaciones CRM_KEYCLOAK_INVITACIONES_SECRETO=solo-desarrollo-crm-invitaciones \
  CRM_URL_APP=http://localhost:3000 \
  CRM_PUBLICAR_MODO=simulado CRM_PUBLICAR_INTERVALO_MS=2000 CRM_PUBLICAR_ESPERA_VERIFICAR_S=5 \
  CRM_GENERADOR_LOCAL=true CRM_RENDER_PAGINAS_URL="$(cat "$DIR/paginas.salida")" \
  CRM_META_PUERTO_LOCAL="$(cat "$DIR/meta.puerto")" CRM_META_TOKEN_LOCAL="$TOKEN_META" \
  CRM_META_FIRMA_LOCAL="$(cat /proc/sys/kernel/random/uuid)" CRM_META_VERIFICACION_LOCAL="$(cat /proc/sys/kernel/random/uuid)" \
  CRM_STUDIOS_ENCENDIDO=true CRM_STUDIOS_DIR_ENTRADA="$PWD/$DIR/studios/entrada" CRM_STUDIOS_DIR_SALIDA="$PWD/$DIR/studios/salida" \
  CRM_STUDIOS_DIR_TRABAJO="$PWD/$DIR/studios/trabajo" CRM_STUDIOS_WHISPER_PYTHON="$(command -v python3)" \
  CRM_STUDIOS_WHISPER_SCRIPT="$PWD/scripts/e2e/words_falso.py" \
  ./target/debug/crm-api >"$DIR/servicio.log" 2>&1
echo $! >"$DIR/api.pid"
for _ in $(seq 1 60); do curl -sf http://127.0.0.1:3700/listo -o /dev/null && break; sleep 0.5; done
curl -sf http://127.0.0.1:3700/listo -o /dev/null || { echo "el servicio no quedó listo (ver $DIR/servicio.log)" >&2; exit 1; }

# El servicio y los falsos no deben quedarse con el candado de compilación de la máquina (incidente I-003).
CANDADO=$HOME/.config/renaser-e2e/locks/maquina.lock
if [[ -f $CANDADO ]] && ! flock -n "$CANDADO" true; then
  for pid in $(cat "$DIR"/{api,falsos,paginas,meta}.pid); do
    if ls -l /proc/"$pid"/fd 2>/dev/null | grep -q "$CANDADO"; then
      echo "✘ el proceso $pid de la demo quedó con el candado de compilación: se detiene la demo" >&2
      parar_todo; exit 1
    fi
  done
fi

echo "▶ datos de prueba"
STUDIOS_ENTRADA="$PWD/$DIR/studios/entrada" scripts/datos-demo.sh http://127.0.0.1:3700 "$REALM" && DATOS=0 || DATOS=$?
cat <<'FIN'

Demo levantada
  API ............ http://127.0.0.1:3700   (salud: /salud · listo: /listo)
  Swagger ........ http://127.0.0.1:18460
  Correos ........ http://127.0.0.1:18470  (Mailpit)
  Keycloak ....... http://127.0.0.1:18450  (consola: admin / solo-desarrollo)
  Personas ....... plataforma, rosa (Administrador), juan (Gerencia), ana (Atención al cliente),
                   luis (Coordinación de marketing), mia (Marketing) · clave «solo-pruebas»
  Segundo factor . scripts/codigo-otp.sh  (el mismo para todas las cuentas de prueba)
  Detener ........ scripts/demo.sh parar
FIN
if [[ $DATOS -eq 0 ]]; then echo "✔ Demo lista"; else echo "✘ la demo quedó levantada, pero le faltan datos: mira arriba qué parte falló" >&2; exit 1; fi
