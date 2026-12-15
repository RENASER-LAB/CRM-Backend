#!/usr/bin/env bash
# Base de prueba desechable: PostgreSQL 18 en Docker, solo en 127.0.0.1 y en un puerto al azar (no choca con los otros
# proyectos), con el usuario crm_app que NO es superusuario: un superusuario se salta la seguridad por fila.
#
#   scripts/bd-prueba.sh levantar <nombre>   crea el contenedor e imprime la URL de conexión
#   scripts/bd-prueba.sh borrar <nombre>     lo borra
#
# Nunca apunta a producción: la base vive y muere con el contenedor.
set -euo pipefail
ACCION=${1:-}; NOMBRE=${2:-}
[[ -n $NOMBRE ]] || { echo "uso: scripts/bd-prueba.sh levantar|borrar <nombre>" >&2; exit 1; }
CLAVE=solo-pruebas
case $ACCION in
  levantar)
    docker run -d --rm --name "$NOMBRE" --memory 512m -e POSTGRES_PASSWORD="$CLAVE" -p 127.0.0.1::5432 postgres:18 >/dev/null
    for _ in $(seq 1 60); do
      docker exec "$NOMBRE" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1 && break
      sleep 0.5
    done
    docker exec "$NOMBRE" psql -h 127.0.0.1 -U postgres -v ON_ERROR_STOP=1 -q \
      -c "CREATE ROLE crm_app LOGIN PASSWORD '$CLAVE' NOSUPERUSER NOBYPASSRLS" \
      -c "CREATE DATABASE crm OWNER crm_app" >/dev/null
    PUERTO=$(docker port "$NOMBRE" 5432/tcp | head -1 | awk -F: '{print $NF}')
    echo "postgres://crm_app:$CLAVE@127.0.0.1:$PUERTO/crm"
    ;;
  borrar) docker stop "$NOMBRE" >/dev/null 2>&1 || true ;;
  *) echo "acción desconocida: $ACCION" >&2; exit 1 ;;
esac
