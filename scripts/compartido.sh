#!/usr/bin/env bash
# ¿Lo que está por commitearse toca algo compartido? Regla 1 de «Varios agentes en paralelo» (AGENTS.md): antes de tocar
# algo compartido se avisa a las otras sesiones. Sale en 1 y lista los archivos si el índice toca algo compartido; en 0 si no.
# Lee el índice de git que esté en uso (respeta GIT_INDEX_FILE, como un commit con índice propio).
#
#   scripts/compartido.sh [--propio RUTA]...    RUTA: prefijo que es de quien llama y no cuenta (p. ej. modules/ia/api)
#
# La lista de rutas compartidas vive SOLO aquí; si cambia la regla 1 de AGENTS.md, se cambia aquí también.
set -euo pipefail
cd "$(dirname "$0")/.."

COMPARTIDO=(platform/ shared/kernel/ apps/api/ Cargo.toml Cargo.lock deploy/local/ scripts/ AGENTS.md
  funcionalidades.json PROGRESO.md .claude/rules/)
# Además, la API pública de cada módulo: modules/<módulo>/api/.
propios=()
while [[ $# -gt 0 ]]; do
  case $1 in
    --propio) [[ -n ${2:-} ]] || { echo "uso: scripts/compartido.sh [--propio RUTA]..." >&2; exit 2; }; propios+=("$2"); shift 2 ;;
    *) echo "uso: scripts/compartido.sh [--propio RUTA]..." >&2; exit 2 ;;
  esac
done

# es_compartido RUTA → 0 si la ruta toca algo compartido y no es de quien llama.
es_compartido() {
  local ruta=$1 p
  for p in "${propios[@]}"; do [[ $ruta == "$p"* ]] && return 1; done
  [[ $ruta =~ ^modules/[^/]+/api/ ]] && return 0
  for p in "${COMPARTIDO[@]}"; do [[ $ruta == "$p"* ]] && return 0; done
  return 1
}

tocados=()
while IFS= read -r ruta; do
  [[ -n $ruta ]] && es_compartido "$ruta" && tocados+=("$ruta")
done < <(git diff --cached --name-only)
if [[ ${#tocados[@]} -gt 0 ]]; then
  echo "✘ el commit toca algo compartido: avisa antes a las otras sesiones (regla 1 de AGENTS.md)" >&2
  printf '  %s\n' "${tocados[@]}" >&2
  exit 1
fi
echo "✔ nada compartido en el índice"
