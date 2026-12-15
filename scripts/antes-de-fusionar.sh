#!/usr/bin/env bash
# Antes de fusionar un PR y borrar su rama: pasa a `main` los PR abiertos que usan esa rama como base,
# para que GitHub no los cierre al borrarla (incidente I-002). Uso: scripts/antes-de-fusionar.sh <número-de-PR>
set -euo pipefail
pr="${1:?uso: scripts/antes-de-fusionar.sh <número-de-PR>}"
rama=$(gh pr view "$pr" --json headRefName -q .headRefName)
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
