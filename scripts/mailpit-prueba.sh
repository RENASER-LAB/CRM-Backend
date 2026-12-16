#!/usr/bin/env bash
# Servidor de correo de prueba desechable: Mailpit (v1.35.1) en Docker, solo en 127.0.0.1 y en puertos al azar (no choca con
# los otros proyectos). Recibe el correo por SMTP sin TLS (es el modo «local» del servicio) y lo muestra por su API HTTP.
#
#   scripts/mailpit-prueba.sh levantar <nombre>   crea el contenedor e imprime dos líneas: puerto SMTP y URL de la API
#   scripts/mailpit-prueba.sh borrar <nombre>     lo borra
#
# Nunca manda correo afuera: Mailpit solo guarda lo que recibe.
set -euo pipefail
# shellcheck source=scripts/imagenes.sh
source "$(dirname "$0")/imagenes.sh"
ACCION=${1:-}; NOMBRE=${2:-}
[[ -n $NOMBRE ]] || { echo "uso: scripts/mailpit-prueba.sh levantar|borrar <nombre>" >&2; exit 1; }
case $ACCION in
  levantar)
    docker run -d --rm --name "$NOMBRE" --memory 128m -p 127.0.0.1::1025 -p 127.0.0.1::8025 "$IMAGEN_MAILPIT" >/dev/null
    SMTP=$(docker port "$NOMBRE" 1025/tcp | head -1 | awk -F: '{print $NF}')
    WEB=$(docker port "$NOMBRE" 8025/tcp | head -1 | awk -F: '{print $NF}')
    for _ in $(seq 1 60); do
      curl -sf "http://127.0.0.1:$WEB/api/v1/info" -o /dev/null && break
      sleep 0.5
    done
    curl -sf "http://127.0.0.1:$WEB/api/v1/info" -o /dev/null || { echo "Mailpit no respondió" >&2; exit 1; }
    echo "$SMTP"
    echo "http://127.0.0.1:$WEB"
    ;;
  borrar) docker stop "$NOMBRE" >/dev/null 2>&1 || true ;;
  *) echo "acción desconocida: $ACCION" >&2; exit 1 ;;
esac
