#!/usr/bin/env bash
# Ejecutar desde pesado.sh. Primero coteja el kit integrado con los escenarios de esta rama (I-001).
set -euo pipefail
cd "$(dirname "$0")/../.."
scripts/aceptacion.sh
scripts/aceptacion.sh --seguridad
cargo test --locked -p generador-domain -p generador-outbound
BD="crm-generador-031-$$"
trap 'scripts/bd-prueba.sh borrar "$BD"' EXIT
{ read -r TEST_DATABASE_URL; read -r TEST_DATABASE_URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
export TEST_DATABASE_URL TEST_DATABASE_URL_MIGRACIONES EXIGIR_BD=1
cargo test --locked -p crm-api --test campanas --test campanas_seguridad --test contrato --test sentencias -- --show-output
