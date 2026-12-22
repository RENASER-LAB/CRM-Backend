#!/usr/bin/env bash
# Prueba los scripts de la demo sin levantarla ni tocar una que esté corriendo (issue #129): con la API caída no dicen «✔», y al parar
# solo se termina lo que es de la demo de esta carpeta. Todo lo que escribe va a una carpeta temporal.
# Corre en segundos y no usa Docker ni ffmpeg: los reemplaza por funciones; la de Docker falla, como la base detenida.
set -uo pipefail
cd "$(dirname "$0")/.."
FALLAS=0
# espera QUÉ ESPERADO ACTUAL → ✔ si son iguales; si no, ✘ y suma una falla.
espera() { if [[ $2 == "$3" ]]; then echo "  ✔ $1"; else echo "  ✘ $1 (esperado «$2», llegó «$3»)"; FALLAS=$((FALLAS+1)); fi; }

echo "Scripts de la demo"
TMP=$(mktemp -d); PIDS=(); trap 'kill "${PIDS[@]}" 2>/dev/null; rm -rf "$TMP"' EXIT
python3 -I - >"$TMP/puerto" 2>/dev/null <<'PY' &
import http.server
class Caida(http.server.BaseHTTPRequestHandler):
    """Da un token a quien lo pida y 503 a todo lo demás, como la API con la base detenida."""
    def log_message(self, *_): pass
    def do_GET(self):
        self.rfile.read(int(self.headers.get("content-length") or 0))
        token = self.path.endswith("/token")
        cuerpo = b'{"access_token":"x"}' if token else b'{"error":{"codigo":"no_disponible","mensaje":"caida"}}'
        self.send_response(200 if token else 503); self.send_header("content-length", str(len(cuerpo))); self.end_headers(); self.wfile.write(cuerpo)
    do_POST = do_PUT = do_PATCH = do_GET
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Caida); print(s.server_port, flush=True); s.serve_forever()
PY
PIDS+=($!)
for _ in $(seq 1 50); do [[ -s $TMP/puerto ]] && break; sleep 0.1; done
API=http://127.0.0.1:$(cat "$TMP/puerto")

# Con la API caída, cada parte se nombra como fallida y el total sale distinto de 0. Con `set -e`, como en datos-demo.sh.
SALIDA=$(bash -c 'set -euo pipefail
  docker() { cat >/dev/null; return 1; }; ffmpeg() { :; }; sleep() { :; }
  API=$1 REALM=$1 EMP=e ESCUELA=m CONSULTING=n LINEA=l STUDIOS_ENTRADA=$2
  source scripts/datos-demo-partes.sh; cargar_partes' _ "$API" "$TMP" 2>&1); CODIGO=$?
espera "con la API caída sale distinto de 0" 1 "$CODIGO"
espera "ninguna parte dice ✔" 0 "$(grep -c '✔' <<<"$SALIDA")"
for parte in "IA simulada" documentos publicaciones ventas campañas Studios; do
  espera "nombra la parte que falló: $parte" 1 "$(grep -cE "✘ $parte: quedó incompleta" <<<"$SALIDA")"
done

# Al parar: termina un simulador lanzado desde esta carpeta, y no toca otro programa ni el mismo simulador de otra carpeta.
source scripts/demo-procesos.sh
estado_de() { command sleep 0.3; kill -0 "$1" 2>/dev/null && echo vivo || echo muerto; }
CRM_META_TOKEN_LOCAL=x python3 -I scripts/e2e/meta_local.py >"$TMP/meta.puerto" 2>/dev/null & PROPIO=$!
(cd "$TMP" && CRM_META_TOKEN_LOCAL=x exec python3 -I "$OLDPWD/scripts/e2e/meta_local.py") >"$TMP/otra.puerto" 2>/dev/null & OTRA=$!
sleep 60 & AJENO=$!
PIDS+=("$PROPIO" "$OTRA" "$AJENO")
for _ in $(seq 1 50); do [[ -s $TMP/meta.puerto && -s $TMP/otra.puerto ]] && break; sleep 0.1; done
espera "los dos simuladores arrancaron" si "$([[ -s $TMP/meta.puerto && -s $TMP/otra.puerto ]] && echo si || echo no)"
for p in PROPIO OTRA AJENO; do echo "${!p}" >"$TMP/$p.pid"; parar_pid "$TMP/$p.pid"; done
espera "detiene el simulador de esta carpeta" muerto "$(estado_de "$PROPIO")"
espera "no detiene el de la demo de otra carpeta" vivo "$(estado_de "$OTRA")"
espera "no detiene otro programa que heredó el número" vivo "$(estado_de "$AJENO")"

# Los datos de la demo no compilan por su cuenta: usan el ejecutable que dejó demo.sh.
espera "datos-demo.sh no llama a cargo si el ejecutable existe" 1 "$(grep -c 'RECIBIR=(target/debug/examples/recibir_mensaje)' scripts/datos-demo.sh)"
exit "$((FALLAS > 0))"
