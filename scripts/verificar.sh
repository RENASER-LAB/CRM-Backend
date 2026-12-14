#!/usr/bin/env bash
# Verificación del backend: es la parada medible del bucle «verificar» del arnés. Sale con 0 solo si TODO pasa.
#
#   scripts/verificar.sh            arnés + formato + clippy + pruebas
#   scripts/verificar.sh --rapido   arnés + formato + clippy (sin pruebas)
#
# El resultado es el código de salida. No se juzga filtrando la salida con grep o head: así se escondió un error
# de compilación en el frontend (incidente I-008 de crm-prototipo).
set -euo pipefail
cd "$(dirname "$0")/.."

RAPIDO=0
case "${1:-}" in
  "") ;;
  --rapido) RAPIDO=1 ;;
  *) echo "uso: scripts/verificar.sh [--rapido]" >&2; exit 1 ;;
esac

paso() {
  printf '\n▶ %s\n' "$*"
  "$@"
}

# 1. El arnés: el grafo y el perfil siguen siendo válidos, y la lista de funcionalidades se puede leer.
if command -v arnes >/dev/null 2>&1; then
  ARNES=(arnes)
else
  ARNES=(node "$HOME/Documentos/arnes/bin/arnes.mjs")
fi
paso "${ARNES[@]}" validar
paso node -e 'JSON.parse(require("node:fs").readFileSync("funcionalidades.json", "utf8"))'

# 2. El código Rust. Sin Cargo.toml no hay nada que verificar, y eso no cuenta como «pasó».
if [[ ! -f Cargo.toml ]]; then
  printf '\n✘ No hay Cargo.toml en la raíz: todavía no existe el proyecto Rust, así que no hay código que verificar.\n' >&2
  exit 1
fi

paso cargo fmt --all -- --check
paso cargo clippy --workspace --all-targets --all-features -- -D warnings
if [[ $RAPIDO -eq 0 ]]; then
  paso cargo test --workspace --all-features
fi

printf '\n✔ verificar: todo pasó%s\n' "$([[ $RAPIDO -eq 1 ]] && echo ' (modo rápido: sin pruebas)')"
