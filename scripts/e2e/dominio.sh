# La misma campaña generada en probar_campanas se visita por código y por su dominio de ensayo.
# Cada proceso usa el mismo almacenamiento y entorno de pruebas. El segundo solo necesita servir la web.
probar_dominio_local() (
  local puerto origen entrada nombre=taller.localhost pid version datos archivo fallas_antes=$FALLAS
  puerto=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
  origen="http://127.0.0.1:$puerto"
  entrada="$origen/lima"
  env "${ENTORNO_API[@]}" CRM_DIRECCION="127.0.0.1:$puerto" CRM_DOMINIOS_LOCALES="$nombre=$LOG:$MARCA_C" \
    CRM_SALIDA_INTERVALO_MS=0 ./target/debug/crm-api >target/e2e/dominio.log 2>&1 &
  pid=$!
  trap 'kill -TERM "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
  for _ in {1..60}; do curl -m 5 -sf "$origen/listo" -o /dev/null && break; sleep 0.5; done
  curl -m 5 -fsS "$origen/listo" -o /dev/null
  local -a local_curl=(curl --noproxy '*' -m 10 -sS -H "Host: $nombre:$puerto")
  comprobar "antes de asignar la dirección no hay sitio" 404 "$("${local_curl[@]}" -o /dev/null -w '%{http_code}' "$entrada/")"
  pedir_como "$ROSA" GET "$C"
  version=$(jq -r .version <<<"$CUERPO")
  datos=$(jq -c --argjson v "$version" --arg d "$nombre" --arg n "$P_NOMBRE" --arg w "$P_WHATSAPP" --arg p "$P_VIENES" \
    '.version=$v | .dominio_url=$d | .ruta_url="/lima/" | .preguntas[0].id=$n | .preguntas[1].id=$w | .preguntas[2].id=$p' <<<"$LANDING")
  pedir_como "$ROSA" PUT "$C/landing" "$datos"
  esperar "el equipo asigna el dominio y la subruta de la campaña publicada" 200 .landing.ruta_url "/lima/"
  for archivo in index.html registro/ gracias/ privacidad/ medicion.js; do
    curl -m 10 -fsS "$API/l/$CODIGO/$archivo" -o target/e2e/por-codigo
    "${local_curl[@]}" -f "$entrada/$archivo" -o target/e2e/por-dominio
    comprobar "mismos bytes por dominio y por código en $archivo" si "$(cmp -s target/e2e/por-codigo target/e2e/por-dominio && echo si || echo no)"
  done
  comprobar "el dominio no sirve archivos internos" 404 "$("${local_curl[@]}" -o /dev/null -w '%{http_code}' "$entrada/_fuentes/informe.json")"
  comprobar "el dominio rechaza la API incluso con sesión y cabecera de reenvío" 404 \
    "$("${local_curl[@]}" -H "authorization: Bearer $ROSA" -H "X-Forwarded-Host: 127.0.0.1:$puerto" -o /dev/null -w '%{http_code}' "$origen$C")"
  comprobar "un host desconocido no obtiene el sitio" 404 \
    "$(curl --noproxy '*' -m 10 -sS -H "Host: falso.localhost:$puerto" -H "X-Forwarded-Host: $nombre:$puerto" -o /dev/null -w '%{http_code}' "$entrada/")"
  kill -TERM "$pid"
  wait "$pid"
  trap - EXIT
  comprobar "el servicio de dominio no registra errores ni credenciales" limpio \
    "$(if grep -Eq 'panicked|ERROR' target/e2e/dominio.log || grep -Fq -e "$ROSA" -e "$MARCA_P" target/e2e/dominio.log; then echo revisar; else echo limpio; fi)"
  [[ $FALLAS == "$fallas_antes" ]]
)
