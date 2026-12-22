# Cómo la demo detiene lo suyo. No se corre solo: scripts/demo.sh y scripts/probar-demo.sh lo cargan con `source`.

# es_de_la_demo PID → 0 si ese proceso es el servicio o un simulador de la demo de ESTA carpeta. Mira el programa y la carpeta desde
# donde corre: tras reiniciar la máquina, el número guardado puede ser de otro programa o de la demo de otra sesión (issue #129).
es_de_la_demo() {
  [[ $(readlink "/proc/$1/cwd" 2>/dev/null) == "$(pwd -P)" ]] || return 1
  tr '\0' ' ' 2>/dev/null <"/proc/$1/cmdline" |
    grep -qE 'target/debug/(crm-api|examples/(servicios_falsos|render_paginas))|scripts/e2e/meta_local\.py'
}

# parar_pid ARCHIVO → detiene el proceso cuyo pid quedó en ese archivo, solo si pasa [es_de_la_demo], y borra el archivo.
parar_pid() {
  local pid; pid=$(cat "$1" 2>/dev/null || true)
  if [[ -n $pid ]] && es_de_la_demo "$pid"; then kill "$pid" 2>/dev/null || true; fi
  rm -f "$1"
}
