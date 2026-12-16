#!/usr/bin/env bash
# Keycloak de prueba desechable: la imagen oficial 26.8.2 en modo desarrollo, solo en 127.0.0.1 y en un puerto al azar,
# con el realm «crm» y el tema de login «crm» de deploy/local/keycloak (cuentas y secretos solo de prueba), más un
# Mailpit (axllent/mailpit:v1.35.1) que atrapa los correos de Keycloak, sin TLS, para probar «¿Olvidaste tu contraseña?».
#
#   scripts/keycloak-prueba.sh levantar <nombre> [VAR=valor ...]
#       crea la red, Mailpit y Keycloak; espera al realm e imprime DOS líneas: la URL del realm (el emisor) y la URL
#       de Mailpit (su API: /api/v1/messages). Cada VAR=valor se pasa a Keycloak como variable de entorno (los
#       «${CRM_...}» del realm: CRM_GOOGLE_ACTIVADO, CRM_GOOGLE_CLIENT_ID, CRM_SMTP_HOST...).
#   scripts/keycloak-prueba.sh borrar <nombre>     borra Keycloak, Mailpit y la red
#
# Nunca apunta a producción: el realm vive y muere con el contenedor. El cliente «crm-pruebas» del realm (password grant con
# usuario, clave y OTP) existe SOLO para el E2E y el desarrollo local: no se despliega nunca, junto con las cuentas de prueba.
set -euo pipefail
# shellcheck source=scripts/imagenes.sh
source "$(dirname "$0")/imagenes.sh"
cd "$(dirname "$0")/.."
ACCION=${1:-}; NOMBRE=${2:-}
[[ -n $NOMBRE ]] || { echo "uso: scripts/keycloak-prueba.sh levantar|borrar <nombre> [VAR=valor ...]" >&2; exit 1; }
RED="$NOMBRE-red"; CORREO="$NOMBRE-correo"
# puerto_de CONTENEDOR PUERTO_INTERNO → el puerto que Docker eligió en 127.0.0.1
puerto_de() { docker port "$1" "$2/tcp" | head -1 | awk -F: '{print $NF}'; }
case $ACCION in
  levantar)
    shift 2
    EXTRAS=(); for variable in "$@"; do EXTRAS+=(-e "$variable"); done
    docker network create "$RED" >/dev/null
    docker run -d --rm --name "$CORREO" --network "$RED" --memory 128m -p 127.0.0.1::8025 "$IMAGEN_MAILPIT" >/dev/null
    # SMTP sin TLS y sin clave solo aquí: el realm, por defecto, exige TLS (ver spec 011).
    docker run -d --rm --name "$NOMBRE" --network "$RED" --memory 1g -p 127.0.0.1::8080 \
      -e KC_BOOTSTRAP_ADMIN_USERNAME=admin -e KC_BOOTSTRAP_ADMIN_PASSWORD=solo-desarrollo \
      -e "CRM_SMTP_HOST=$CORREO" -e CRM_SMTP_PUERTO=1025 -e CRM_SMTP_SSL=false -e CRM_SMTP_STARTTLS=false -e CRM_SMTP_AUTH=false \
      "${EXTRAS[@]}" \
      -v "$PWD/deploy/local/keycloak:/opt/keycloak/data/import:ro" \
      -v "$PWD/deploy/local/keycloak/themes/crm:/opt/keycloak/themes/crm:ro" \
      quay.io/keycloak/keycloak:26.8.2 start-dev --import-realm >/dev/null
    REALM="http://127.0.0.1:$(puerto_de "$NOMBRE" 8080)/realms/crm"
    BUZON="http://127.0.0.1:$(puerto_de "$CORREO" 8025)"
    for _ in $(seq 1 180); do
      if curl -sf "$REALM/.well-known/openid-configuration" -o /dev/null && curl -sf "$BUZON/api/v1/info" -o /dev/null; then
        echo "$REALM"; echo "$BUZON"; exit 0
      fi
      sleep 1
    done
    echo "Keycloak no levantó el realm a tiempo" >&2; exit 1
    ;;
  borrar)
    docker stop "$NOMBRE" "$CORREO" >/dev/null 2>&1 || true
    # --rm borra los contenedores sin esperar: la red se libera un instante después.
    for _ in 1 2 3 4 5 6 7 8 9 10; do docker network rm "$RED" >/dev/null 2>&1 && break; sleep 1; done
    ;;
  *) echo "acción desconocida: $ACCION" >&2; exit 1 ;;
esac
