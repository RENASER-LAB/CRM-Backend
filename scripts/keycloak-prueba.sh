#!/usr/bin/env bash
# Keycloak de prueba desechable: la imagen oficial 26.8.2 en modo desarrollo, solo en 127.0.0.1 y en un puerto al azar,
# con el realm «crm» y el tema de login «crm» de deploy/local/keycloak (cuentas y secretos solo de prueba).
#
#   scripts/keycloak-prueba.sh levantar <nombre>   crea el contenedor, espera al realm e imprime la URL del realm (el emisor)
#   scripts/keycloak-prueba.sh borrar <nombre>     lo borra
#
# Nunca apunta a producción: el realm vive y muere con el contenedor.
set -euo pipefail
cd "$(dirname "$0")/.."
ACCION=${1:-}; NOMBRE=${2:-}
[[ -n $NOMBRE ]] || { echo "uso: scripts/keycloak-prueba.sh levantar|borrar <nombre>" >&2; exit 1; }
case $ACCION in
  levantar)
    docker run -d --rm --name "$NOMBRE" --memory 1g -p 127.0.0.1::8080 \
      -v "$PWD/deploy/local/keycloak:/opt/keycloak/data/import:ro" \
      -v "$PWD/deploy/local/keycloak/themes/crm:/opt/keycloak/themes/crm:ro" \
      quay.io/keycloak/keycloak:26.8.2 start-dev --import-realm >/dev/null
    PUERTO=$(docker port "$NOMBRE" 8080/tcp | head -1 | awk -F: '{print $NF}')
    REALM="http://127.0.0.1:$PUERTO/realms/crm"
    for _ in $(seq 1 180); do
      curl -sf "$REALM/.well-known/openid-configuration" -o /dev/null && { echo "$REALM"; exit 0; }
      sleep 1
    done
    echo "Keycloak no levantó el realm a tiempo" >&2; exit 1
    ;;
  borrar) docker stop "$NOMBRE" >/dev/null 2>&1 || true ;;
  *) echo "acción desconocida: $ACCION" >&2; exit 1 ;;
esac
