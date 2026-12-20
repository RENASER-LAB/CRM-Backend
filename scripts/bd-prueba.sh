#!/usr/bin/env bash
# Base de prueba desechable: PostgreSQL 18 con pgvector en Docker, solo en 127.0.0.1 y en un puerto al azar (no choca con los otros
# proyectos). Dos usuarios, ninguno superusuario (un superusuario se salta la seguridad por fila):
#   crm_migraciones  dueño de la base y de las tablas: corre las migraciones. Puede crear bases (CREATEDB, sigue sin ser
#                    superusuario ni saltarse la seguridad por fila): una prueba migra una base aparte hasta la 0004,
#                    carga datos viejos y aplica la 0005 (spec 013)
#   crm_app          el que usa la app: solo lee, crea y actualiza (lo que le dan las migraciones)
#
#   scripts/bd-prueba.sh levantar <nombre>   crea el contenedor e imprime dos líneas: URL de la app y URL de migraciones
#   scripts/bd-prueba.sh borrar <nombre>     lo borra
#
# Nunca apunta a producción: la base vive y muere con el contenedor.
set -euo pipefail
# shellcheck source=scripts/imagenes.sh
source "$(dirname "$0")/imagenes.sh"
ACCION=${1:-}; NOMBRE=${2:-}
[[ -n $NOMBRE ]] || { echo "uso: scripts/bd-prueba.sh levantar|borrar <nombre>" >&2; exit 1; }
CLAVE=solo-pruebas
case $ACCION in
  levantar)
    docker run -d --rm --name "$NOMBRE" --memory 512m -e POSTGRES_PASSWORD="$CLAVE" -p 127.0.0.1::5432 "$IMAGEN_PG" >/dev/null
    for _ in $(seq 1 60); do
      docker exec "$NOMBRE" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1 && break
      sleep 0.5
    done
    docker exec "$NOMBRE" psql -h 127.0.0.1 -U postgres -v ON_ERROR_STOP=1 -q \
      -c "CREATE ROLE crm_migraciones LOGIN PASSWORD '$CLAVE' NOSUPERUSER NOBYPASSRLS CREATEDB" \
      -c "CREATE ROLE crm_app LOGIN PASSWORD '$CLAVE' NOSUPERUSER NOBYPASSRLS" \
      -c "CREATE DATABASE crm OWNER crm_migraciones" >/dev/null
    # La extensión de vectores (spec 025) solo la crea un superusuario; la migración ia 0006 la exige. Va en template1 para
    # que la hereden las bases que crean algunas pruebas, y en crm.
    for base in template1 crm; do
      docker exec "$NOMBRE" psql -h 127.0.0.1 -U postgres -d "$base" -v ON_ERROR_STOP=1 -q \
        -c "CREATE EXTENSION IF NOT EXISTS vector" >/dev/null
    done
    PUERTO=$(docker port "$NOMBRE" 5432/tcp | head -1 | awk -F: '{print $NF}')
    echo "postgres://crm_app:$CLAVE@127.0.0.1:$PUERTO/crm"
    echo "postgres://crm_migraciones:$CLAVE@127.0.0.1:$PUERTO/crm"
    ;;
  borrar) docker stop "$NOMBRE" >/dev/null 2>&1 || true ;;
  *) echo "acción desconocida: $ACCION" >&2; exit 1 ;;
esac
