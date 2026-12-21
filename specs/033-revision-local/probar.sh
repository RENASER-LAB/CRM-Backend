#!/usr/bin/env bash
# Ejecución local, desde pesado.sh. Cada turno borra solo su contenedor de ensayo.
set -euo pipefail
cd "$(dirname "$0")/../.."
scripts/aceptacion.sh
scripts/aceptacion.sh --seguridad
cargo test --locked -p generador-domain -p generador-application -p generador-outbound -p campanas-outbound
BD="crm-generador-033-$$"
trap 'scripts/bd-prueba.sh borrar "$BD"' EXIT
{ read -r TEST_DATABASE_URL; read -r TEST_DATABASE_URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
export TEST_DATABASE_URL TEST_DATABASE_URL_MIGRACIONES EXIGIR_BD=1
cargo test --locked -p crm-api --test campanas generador_local -- --show-output
