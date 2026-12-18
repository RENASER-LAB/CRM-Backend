#!/usr/bin/env bash
# Comprueba el control del diseñador en una copia aislada. Nunca modifica la rama ni la base del ensayo.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p target
copia=$(mktemp -d "$PWD/target/rechazo-031.XXXXXX")
trap 'rm -r -- "$copia"' EXIT
git archive HEAD | tar -x -C "$copia"
cd "$copia"
fuente=modules/generador/domain/src/lib.rs
cargo test --locked --offline -p generador-domain fuentes_limitadas_al_diseno
sed -i 's/"landing\/index.html" | "tema.css"/"landing\/index.html" | "tema.css" | "base.html"/' "$fuente"
estado=0
cargo test --locked --offline -p generador-domain fuentes_limitadas_al_diseno >rechazo.log 2>&1 || estado=$?
cat rechazo.log
[[ $estado == 101 ]]
grep -Fq 'assertion failed: validar_fuentes(&alteradas).is_err()' rechazo.log
echo "El control detectó que la copia dejaba sustituir la base del kit."
