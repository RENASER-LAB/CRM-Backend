#!/usr/bin/env bash
# Antes de fusionar un PR y borrar su rama: exige que diga quién lo revisó y pasa a `main` los PR abiertos que usan esa rama como base,
# para que GitHub no los cierre al borrarla (incidente I-002). Uso: scripts/antes-de-fusionar.sh <número-de-PR>
set -euo pipefail
pr="${1:?uso: scripts/antes-de-fusionar.sh <número-de-PR>}"
rama=$(gh pr view "$pr" --json headRefName -q .headRefName)
# El PR cuenta el resultado de su revisión (incidente I-005): el CI en verde no reemplaza al revisor. Vale una línea que empiece con
# «Revisión independiente: ok»; lo demás («pendiente», una casilla sin marcar) no vale.
cuerpo=$(gh pr view "$pr" --json body -q .body) || { echo "✘ no se pudo leer el #$pr (¿hay red?)" >&2; exit 1; }
if ! grep -qiE '^[[:space:]]*(- )?(\[x\] )?(\*\*)?revisi[oó]n independiente:(\*\*)?[[:space:]]*ok\b' <<<"$cuerpo"; then
  echo "✘ el #$pr no trae su revisión. Pasa el cambio por el revisor y anótalo en el PR: «Revisión independiente: ok, …»" >&2
  exit 1
fi
deps=$(gh pr list --state open --base "$rama" --json number -q '.[].number')
if [ -z "$deps" ]; then
  echo "✔ ningún PR abierto usa «$rama» como base: se puede fusionar y borrar la rama."
  exit 0
fi
for d in $deps; do
  gh pr edit "$d" --base main >/dev/null
  echo "→ PR #$d pasado de «$rama» a main"
done
echo "✔ listo: ya se puede fusionar el #$pr y borrar «$rama»."
