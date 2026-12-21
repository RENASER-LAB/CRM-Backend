#!/usr/bin/env bash
# I-002. Mantiene la tanda local aunque se cierre la terminal mientras espera el turno de la máquina.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p target
dir=$(mktemp -d "$PWD/target/turno-031.XXXXXX")
echo "Consulta $dir/registro.log y $dir/salida. Sin salida todavía no hay resultado."
systemd-run --user --collect --working-directory="$PWD" --setenv="PATH=$PATH" --property=RuntimeMaxSec=2400 \
  bash -c '
    export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
    "$HOME/.config/renaser-e2e/herramientas/pesado.sh" bash -ec "
      specs/031-generador-landing/probar.sh
      cargo test --locked -p architecture-tests
      scripts/verificar.sh --rapido
    " >"$1/registro.log" 2>&1
    codigo=$?
    printf "%s\n" "$codigo" >"$1/salida"
    exit "$codigo"
  ' turno-031 "$dir"
