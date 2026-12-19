#!/usr/bin/env bash
# Invierte las protecciones solo en una copia de prueba con caché aislada, nunca en el árbol del trabajo.
set -euo pipefail
umask 077
raiz=$PWD
mkdir -p target/b4
copia=$(mktemp -d "$PWD/target/b4/negativa-XXXXXX")
echo "Controles aislados en $copia"
cp -a --reflink=auto {apps,modules,shared,platform,architecture-tests,specs,Cargo.toml,Cargo.lock,.cargo,rust-toolchain.toml} "$copia"
(
export CARGO_TARGET_DIR="$copia/target"
mkdir "$CARGO_TARGET_DIR"
# Si no hay clonación local rápida, Cargo compila en el directorio nuevo.
if cp -a --reflink=always target/debug "$CARGO_TARGET_DIR/"; then
    mkdir "$copia/previos"
    for d in "$CARGO_TARGET_DIR"/debug/build/generador-{domain,application,outbound}; do
        if [[ -d "$d" ]]; then mv "$d" "$copia/previos/"; fi
    done
else
    export CARGO_TARGET_DIR="$copia/limpio"
fi
cd "$copia"
python3 - <<'PY'
from pathlib import Path
# Cada control exige encontrar la línea exacta antes de alterar la copia.
def cambiar(archivo, antes, despues):
    p = Path("modules/generador") / archivo
    s = p.read_text()
    assert s.count(antes) == 1, archivo
    p.write_text(s.replace(antes, despues))
cambiar('outbound/src/kit/diseno.rs', 'recurso(variante["src"].as_str().unwrap_or_default(), base)?.into()', '"foto.webp".into()')
cambiar('outbound/src/kit/redaccion.rs', 'return Err(ERROR);', 'return Ok(());')
cambiar('outbound/kit/original/portada.html', '{{ problema.enfasis }}', '{{ problema.enfasis|safe }}')
cambiar('outbound/src/revision/html.rs', ' && interna(ruta, base, sitio)', '')
cambiar('domain/src/cambios.rs', 'json!({"portada": reemplazo})', 'json!({"portada": reemplazo, "precio":"0"})')
cambiar('domain/src/cambios.rs', 'validar_indicaciones(&self.indicaciones)?;', '')
PY
# Una compilación fallida o un filtro que no ejecuta la prueba no cuentan como detección.
negativo() {
    local paquete=$1 filtro=$2
    shift 2
    local registro="$paquete-$filtro.log" rc
    cargo test --locked -p "$paquete" --lib "$filtro" >"$registro" 2>&1 && rc=0 || rc=$?
    cat "$registro"
    test "$rc" = 101
    for prueba in "$@"; do grep -Fq "::$prueba ... FAILED" "$registro"; done
}
negativo generador-outbound original rechaza_recursos_externos_en_variantes solo_redaccion_y_fotos_autorizadas el_contenido_no_puede_insertar_codigo_ni_otro_destino
negativo generador-outbound todos_los_recursos_adaptables_existen todos_los_recursos_adaptables_existen
negativo generador-domain cambios:: portada_explicita_sustituye_a_la_previa_sin_arrastrar_otras_claves la_correccion_respeta_el_presupuesto_conjunto
)
cd "$raiz"
cargo test --locked -p generador-outbound --lib original
cargo test --locked -p generador-outbound --lib todos_los_recursos_adaptables_existen
cargo test --locked -p generador-domain --lib cambios::

