#!/usr/bin/env bash
# Sirve el paquete de prueba solo en loopback y usa el navegador y controlador locales de Maestro Web.
set -euo pipefail
umask 077
raiz="$PWD"
: "${B4_REFERENCIA:?Falta el directorio del ensayo}"
test -f "$B4_REFERENCIA/maestro/index.html"
export MAESTRO_CLI_NO_ANALYTICS=1 SE_AVOID_STATS=true SE_OFFLINE=true JAVA_TOOL_OPTIONS="-Xmx1300m -XX:ActiveProcessorCount=3"
export SE_CACHE_PATH="${SE_CACHE_PATH:-$raiz/target/b4/selenium}"
export B4_CHROME="${B4_CHROME:-$HOME/.cache/ms-playwright/chromium-1243/chrome-linux64/chrome}"
test -x "$B4_CHROME"
evidencia=$(mktemp -d "$raiz/target/b4/maestro-XXXXXXXX")
echo "Evidencia en $evidencia"
export SE_BROWSER_PATH="$evidencia/chrome"
cat >"$SE_BROWSER_PATH" <<'CHROME'
#!/bin/bash
exec "$B4_CHROME" --use-fake-device-for-media-stream --use-fake-ui-for-media-stream --disable-background-networking --host-resolver-rules='MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost' --no-first-run "$@"
CHROME
chmod 700 "$SE_BROWSER_PATH"
cd "$evidencia"
python3 - "$B4_REFERENCIA/maestro" <<'PY' >servidor.log 2>&1 &
import http.server,os,sys
os.chdir(sys.argv[1])
class Ensayo(http.server.SimpleHTTPRequestHandler):
    # El proveedor de prueba no recoge datos.
    def do_GET(self):
        if self.path=='/medicion.js':
            self.send_response(200)
            self.send_header('Content-Type','text/javascript')
            self.end_headers()
        else: super().do_GET()
http.server.ThreadingHTTPServer(('127.0.0.1',38843),Ensayo).serve_forever()
PY
pid=$!
trap 'kill "$pid" 2>/dev/null || :' EXIT
sleep 0.4
kill -0 "$pid"
timeout --kill-after=15s 270s maestro test -p web --headless --screen-size 1440x960 --no-ansi --debug-output "$evidencia" --test-output-dir "$evidencia" "$raiz/specs/033-revision-local/paridad/portada.yaml"
