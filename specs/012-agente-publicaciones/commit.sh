#!/usr/bin/env bash
# Commit de la spec 012 cuando varios agentes comparten este worktree (incidente I-002): usa un ÍNDICE PROPIO, así un
# commit lleva solo las rutas que se nombran, nunca lo que otro agente dejó preparado en el índice común. Antes revisa
# que no haya archivos compartidos (compartido.sh), salvo que el aviso ya se hizo y se pasa --avisado.
#
#   specs/012-agente-publicaciones/commit.sh [--avisado] -m "<mensaje>" -- <archivo> [<archivo>…]   (nunca carpetas)
#
# Las URL de las bases de prueba van en variables de entorno de cada agente, nunca en archivos compartidos del
# scratchpad (la otra mitad del incidente: dos agentes leyeron el mismo archivo y uno probó contra la base del otro).
set -euo pipefail
avisado=0
mensaje=""
while [[ $# -gt 0 ]]; do
  case $1 in
    --avisado) avisado=1; shift ;;
    -m) mensaje=$2; shift 2 ;;
    --) shift; break ;;
    *) echo "uso: commit.sh [--avisado] -m <mensaje> -- <rutas…>" >&2; exit 2 ;;
  esac
done
[[ -n $mensaje && $# -gt 0 ]] || { echo "uso: commit.sh [--avisado] -m <mensaje> -- <rutas…>" >&2; exit 2; }

# Solo archivos, nunca carpetas (incidente I-003): una carpeta se lleva lo que otro agente tiene a medias dentro.
for ruta in "$@"; do
  if [[ -d $ruta ]]; then
    echo "«$ruta» es una carpeta: nombra cada archivo (incidente I-003)." >&2
    exit 2
  fi
done

dir=$(dirname "$0")
indice=$(mktemp "${TMPDIR:-/tmp}/indice-012.XXXXXX")
trap 'rm -f "$indice"' EXIT
# El índice propio parte de HEAD y solo suma las rutas nombradas.
GIT_INDEX_FILE=$indice git read-tree HEAD
GIT_INDEX_FILE=$indice git add -- "$@"
if [[ $avisado -eq 0 ]] && ! GIT_INDEX_FILE=$indice "$dir/compartido.sh"; then
  echo "Avisa antes a la sesión «crm backend» y repite con --avisado." >&2
  exit 1
fi
if GIT_INDEX_FILE=$indice git diff --cached --quiet; then
  echo "Nada que commitear en esas rutas." >&2
  exit 1
fi
GIT_INDEX_FILE=$indice git commit -q -m "$mensaje"
# El índice común queda igual para los demás; solo se refrescan las rutas propias para que no se vean como cambios.
git reset -q -- "$@" 2>/dev/null || true
git log --oneline -1
