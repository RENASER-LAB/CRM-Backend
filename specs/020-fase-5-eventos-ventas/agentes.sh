#!/usr/bin/env bash
# Marca qué worktree tiene agentes trabajando, para que la sesión no se cambie de worktree a mitad de su trabajo
# (incidente I-001 de la spec 020: el aislamiento sigue al worktree ACTUAL de la sesión y los agentes de otro quedan
# bloqueados).
#
#   specs/020-fase-5-eventos-ventas/agentes.sh marcar  <descripción>   al lanzar agentes en ESTE worktree
#   specs/020-fase-5-eventos-ventas/agentes.sh liberar                 cuando todos terminaron
#   specs/020-fase-5-eventos-ventas/agentes.sh revisar                 ANTES de cambiar de worktree: sale en 1 si alguno
#                                                                      tiene agentes activos, y dice cuál
#
# La marca es .claude/agentes-activos dentro de cada worktree (.claude/ no se sube a git).
set -euo pipefail
marca=".claude/agentes-activos"
case ${1:-} in
  marcar)
    shift
    mkdir -p .claude
    printf '%s · %s\n' "$(date -Iseconds)" "${*:-sin descripción}" >>"$marca"
    echo "Marcado: $(pwd)"
    ;;
  liberar)
    rm -f "$marca"
    echo "Liberado: $(pwd)"
    ;;
  revisar)
    activos=0
    while read -r linea; do
      [[ $linea == worktree\ * ]] || continue
      dir=${linea#worktree }
      if [[ -s $dir/$marca ]]; then
        echo "Con agentes activos: $dir" >&2
        sed 's/^/  /' "$dir/$marca" >&2
        activos=1
      fi
    done < <(git worktree list --porcelain)
    if [[ $activos -eq 1 ]]; then
      echo "No cambies de worktree hasta que terminen (o vuelve al marcado)." >&2
      exit 1
    fi
    echo "Ningún worktree tiene agentes activos."
    ;;
  *)
    echo "uso: agentes.sh marcar <descripción> | liberar | revisar" >&2
    exit 2
    ;;
esac
