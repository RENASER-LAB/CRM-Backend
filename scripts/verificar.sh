#!/usr/bin/env bash
# Verificación del backend: es la parada medible del bucle «verificar» del arnés. Sale con 0 solo si TODO pasa.
#
#   scripts/verificar.sh            arnés + aceptación + seguridad marcada + formato + check + clippy + todas las pruebas
#                                   (con PostgreSQL 18 de prueba)
#   scripts/verificar.sh --rapido   lo mismo sin las pruebas ni la base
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

# 1b. Las pruebas de aceptación y de seguridad (specs/004-cinco-tipos-de-prueba): cada escenario de las specs tiene su
#     prueba con su id, y hay pruebas marcadas «Seguridad:». Solo leen archivos, por eso también corren en --rapido.
paso scripts/aceptacion.sh
paso scripts/aceptacion.sh --seguridad

# 2. El código Rust (sección 6 de arquitectura.md). --locked: si Cargo.lock no coincide, falla en vez de cambiarlo.
if [[ ! -f Cargo.toml ]]; then
  printf '\n✘ No hay Cargo.toml en la raíz: no hay código que verificar.\n' >&2
  exit 1
fi
paso cargo fmt --all -- --check
paso cargo check --workspace --locked
paso cargo clippy --workspace --all-targets --locked -- -D warnings

if [[ $RAPIDO -eq 0 ]]; then
  # 3. Todas las pruebas, con las de integración contra un PostgreSQL 18 desechable. EXIGIR_BD=1 hace que fallen si
  #    no tienen base, en vez de saltarse en silencio.
  BD="crm-bd-verificar-$$"
  trap 'scripts/bd-prueba.sh borrar "$BD"' EXIT
  printf '\n▶ base de prueba (PostgreSQL 18 en Docker)\n'
  { read -r TEST_DATABASE_URL; read -r TEST_DATABASE_URL_MIGRACIONES; } < <(scripts/bd-prueba.sh levantar "$BD")
  export TEST_DATABASE_URL TEST_DATABASE_URL_MIGRACIONES EXIGIR_BD=1
  paso cargo test --workspace --locked
  # 3b. Una carrera hace fallar una prueba de concurrencia solo a veces (incidente I-001, issue #5): una corrida no
  # basta. Se repiten 5 veces las que lanzan pedidos a la vez («a_la_vez») y la de una cuenta por persona.
  for _ in 1 2 3 4 5; do
    paso cargo test --locked -p crm-api --test http -- a_la_vez sola_cuenta
  done
fi

# 4. cargo audit y cargo deny (sección 6) todavía no están instalados ni aprobados: se avisa, no se dan por pasados.
for herramienta in audit deny; do
  cargo "$herramienta" --version >/dev/null 2>&1 || printf '\n⚠ cargo %s no está instalado: falta aprobarlo (sección 6 de arquitectura.md).\n' "$herramienta"
done

printf '\n✔ verificar: todo pasó%s\n' "$([[ $RAPIDO -eq 1 ]] && echo ' (modo rápido: sin pruebas)')"
