#!/usr/bin/env bash
# Verificación del backend: es la parada medible del bucle «verificar» del arnés. Sale con 0 solo si TODO pasa.
#
#   scripts/verificar.sh            arnés + aceptación + seguridad marcada + formato + check + clippy + todas las pruebas
#                                   (con PostgreSQL 18 de prueba)
#   scripts/verificar.sh --rapido   arnés + aceptación + seguridad marcada + formato + check + clippy + audit + deny
#                                   (sin pruebas ni base)
#
# Necesita red para audit y deny. En el CI el núcleo del arnés no existe: el flujo pone ARNES_OMITIR=1 y entonces solo
# se comprueba que el perfil y los scripts que nombra existan. Nunca depende de la variable CI.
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
#    El núcleo del arnés vive solo en la máquina del dueño. Sin él, solo se omite si se pide con ARNES_OMITIR=1, y aun así
#    se comprueba que el perfil exista y que los comandos verificar y e2e que nombra existan y se puedan ejecutar.
if [[ ${ARNES_OMITIR:-} == 1 ]]; then
  printf '\n▶ arnés omitido (ARNES_OMITIR=1): se revisa el perfil sin el núcleo\n'
  scripts_del_perfil=$(grep -E '^  (verificar|e2e): ' arnes.perfil.yaml | grep -oE 'scripts/[a-z0-9_-]+\.sh' | sort -u || true)
  [[ $(wc -w <<<"$scripts_del_perfil") -eq 2 ]] || { printf '✘ el perfil no nombra los scripts verificar y e2e\n' >&2; exit 1; }
  for script in $scripts_del_perfil; do
    [[ -x $script ]] || { printf '✘ el perfil nombra %s, que no existe o no se puede ejecutar\n' "$script" >&2; exit 1; }
  done
elif command -v arnes >/dev/null 2>&1; then
  paso arnes validar
elif [[ -f $HOME/Documentos/arnes/bin/arnes.mjs ]]; then
  paso node "$HOME/Documentos/arnes/bin/arnes.mjs" validar
else
  printf '\n✘ No encuentro el arnés (~/Documentos/arnes). Si de verdad no está, corre con ARNES_OMITIR=1.\n' >&2
  exit 1
fi
paso node -e 'JSON.parse(require("node:fs").readFileSync("funcionalidades.json", "utf8"))'

# 1b. La rama está al día con main. Se verifica lo que se va a fusionar, no una rama vieja (incidente de la pieza A
#     de la spec 013: el verificador aprobó una rama sin main y, al juntarlas, dejó de compilar). Usa la copia local de
#     origin/main, sin red: haz `git fetch` antes. En el CI se omite, porque ya verifica la rama junto con main.
if [[ ${ARNES_OMITIR:-} != 1 ]] && git rev-parse --verify -q origin/main >/dev/null; then
  if ! git merge-base --is-ancestor origin/main HEAD; then
    printf '✘ la rama no tiene lo último de origin/main: haz git fetch y git merge origin/main, y vuelve a verificar\n' >&2
    exit 1
  fi
  printf '\n▶ la rama está al día con origin/main\n'
fi

# 1c. Las pruebas de aceptación y de seguridad (specs/004-cinco-tipos-de-prueba): cada escenario de las specs tiene su
#     prueba con su id, y hay pruebas marcadas «Seguridad:». Solo leen archivos, por eso también corren en --rapido.
paso scripts/aceptacion.sh
paso scripts/aceptacion.sh --seguridad
# Los scripts de la demo, con una API falsa y en una carpeta temporal: no toca una demo que esté corriendo.
paso scripts/probar-demo.sh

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
    paso cargo test --locked -p crm-api --test contactos -- a_la_vez
  done
fi

# 4. Suministro (sección 6): vulnerabilidades conocidas (RustSec) y licencias, fuentes y crates prohibidos (deny.toml).
for herramienta in audit deny; do
  cargo "$herramienta" --version >/dev/null 2>&1 || { printf '\n✘ falta cargo-%s: cargo install --locked cargo-%s\n' "$herramienta" "$herramienta" >&2; exit 1; }
done
paso cargo audit --deny warnings
paso cargo deny check

printf '\n✔ verificar: todo pasó%s\n' "$([[ $RAPIDO -eq 1 ]] && echo ' (modo rápido: sin pruebas)')"
