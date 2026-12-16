#!/usr/bin/env bash
# Pruebas de aceptación y de seguridad marcadas (specs/004-cinco-tipos-de-prueba). Solo lee archivos: es barato y
# corre en `scripts/verificar.sh` (también en --rapido). Usa bash y herramientas estándar, sin dependencias nuevas.
#
#   scripts/aceptacion.sh             cada escenario de las specs (los de la forma «1. **[NNN-…]**») tiene una prueba que
#                                     lo nombra con «// Aceptación: <id>» (Rust) o «# Aceptación: <id>» (bash). Falla,
#                                     listándolos, si falta alguno o si una prueba nombra un id que ninguna spec define.
#
#   scripts/aceptacion.sh --seguridad  cuenta las pruebas marcadas «// Seguridad: …» (o «# Seguridad: …») y falla si son 0.
#
# Las pruebas son las funciones #[test] y #[tokio::test] de los .rs de apps/, modules/, platform/, shared/ y
# architecture-tests/ (una marca fuera de una prueba no cuenta), más scripts/e2e.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

# Marcas «PALABRA:» que están DENTRO de una prueba de Rust (o en los comentarios justo encima de su #[test] o
# #[tokio::test]): un comentario suelto fuera de una prueba no cuenta. Cuenta llaves desde el `fn` de la prueba.
marcas_rust() { # marcas_rust PALABRA
  find apps modules platform shared architecture-tests -name '*.rs' -not -path '*/target/*' -print0 |
    xargs -0 awk -v palabra="$1" '
      FNR == 1 { pendiente = ""; atributo = 0; dentro = 0; nivel = 0 }
      {
        linea = $0
        es_marca = (linea ~ ("(//|#) " palabra ":"))
        if (dentro) {
          if (es_marca) print linea
          n = gsub(/\{/, "{", linea); c = gsub(/\}/, "}", linea); nivel += n - c
          if (nivel <= 0) { dentro = 0; nivel = 0 }
          next
        }
        if (es_marca) { pendiente = pendiente linea "\n"; next }
        if (linea ~ /^[[:space:]]*#\[(tokio::)?test/) { atributo = 1; next }
        if (atributo && linea ~ /^[[:space:]]*(async[[:space:]]+)?fn[[:space:]]/) {
          printf "%s", pendiente; pendiente = ""; atributo = 0
          n = gsub(/\{/, "{", linea); c = gsub(/\}/, "}", linea); nivel = n - c
          dentro = (nivel > 0)
          next
        }
        if (linea !~ /^[[:space:]]*(\/\/|#\[)/ && linea !~ /^[[:space:]]*$/) { pendiente = ""; atributo = 0 }
      }'
}

# Marcas «Aceptación:» y «Seguridad:» de todas las pruebas: una línea de salida por marca, con el texto que sigue.
# En Rust, solo las de dentro de una prueba (marcas_rust); scripts/e2e.sh es todo prueba.
marcas() { # marcas PALABRA
  { marcas_rust "$1"; grep -hE "(//|#) $1:" scripts/e2e.sh || true; } | sed -E "s/.*(\/\/|#) $1:[[:space:]]*//"
}

# Un id es la spec, la historia y el escenario («003-H1-E2») o la spec y el requisito («001-R7»).
ID='[0-9]{3}-[A-Z][A-Za-z0-9-]*'

if [[ ${1:-} == --seguridad ]]; then
  N=$(marcas Seguridad | wc -l)
  echo "pruebas de seguridad marcadas: $N"
  [[ $N -gt 0 ]] || { echo "✘ no hay ninguna prueba marcada «Seguridad:»" >&2; exit 1; }
  exit 0
fi
[[ $# -eq 0 ]] || { echo "uso: scripts/aceptacion.sh [--seguridad]" >&2; exit 1; }

DEFINIDOS=$(grep -hoE "^[[:space:]]*[0-9]+\. \*\*\[$ID\]\*\*" specs/*/spec.md | grep -oE "$ID" | sort -u || true)
# Un «**[NNN-…]**» escrito de otra forma (viñeta, «1)», a mitad de línea) no se reconoce: mejor fallar que ignorarlo.
MAL_ESCRITOS=$(grep -nE "\*\*\[$ID\]\*\*" specs/*/spec.md | grep -vE ":[0-9]+:[[:space:]]*[0-9]+\. \*\*\[$ID\]\*\*" || true)
if [[ -n $MAL_ESCRITOS ]]; then
  echo "✘ ids de escenario con otro formato (debe ser «1. **[NNN-…]**» al inicio de la línea):" >&2
  echo "$MAL_ESCRITOS" | sed 's/^/    /' >&2
  exit 1
fi
CITADOS=$(marcas Aceptación | grep -oE "$ID" | sort -u || true)
[[ -n $DEFINIDOS ]] || { echo "✘ ninguna spec define escenarios con id" >&2; exit 1; }

FALTAN=$(comm -23 <(echo "$DEFINIDOS") <(echo "$CITADOS"))
SOBRAN=$(comm -13 <(echo "$DEFINIDOS") <(echo "$CITADOS"))
TOTAL=$(echo "$DEFINIDOS" | wc -l)
CUBIERTOS=$((TOTAL - $(echo -n "$FALTAN" | grep -c . || true)))
echo "aceptación: $CUBIERTOS de $TOTAL escenarios con prueba"
if [[ -n $FALTAN ]]; then
  echo "✘ escenarios sin prueba (nómbralos con «// Aceptación: <id>» en la prueba que los cubre):" >&2
  echo "$FALTAN" | sed 's/^/    /' >&2
fi
if [[ -n $SOBRAN ]]; then
  echo "✘ ids que ninguna spec define (id viejo o mal escrito):" >&2
  echo "$SOBRAN" | sed 's/^/    /' >&2
fi
[[ -z $FALTAN && -z $SOBRAN ]]
