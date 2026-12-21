#!/usr/bin/env bash
# Escáner de seguridad OWASP ZAP contra la API: importa el contrato docs/api/openapi.json y lo ataca en activo, con la
# cabecera Authorization en todos los pedidos. Solo contra el servicio local de prueba; nunca producción.
#
#   scripts/seguridad.sh <url-base> <token-de-admin> [<empresa-id> <usuario-id> <rol-id>]
#
# Los tres ids son opcionales: si se dan, ZAP los usa en vez de los ids de ejemplo del contrato, y así sus pedidos
# llegan a una empresa, una persona y un rol que existen (con los de ejemplo casi todo sería 404). El E2E los crea
# para esto: ZAP puede suspenderlos o cambiarlos.
#
# Sale con 0 solo si ZAP no halló alertas de riesgo medio o alto. Las bajas y las informativas no hacen fallar; quedan
# en el reporte (target/seguridad/informe.html y informe.json). No hay reglas de «ignorar»: lo que ZAP halla se arregla.
# Si el token vence a mitad del escaneo, los pedidos siguientes serían 401 y el escaneo no probaría nada: por eso el
# E2E pide un token nuevo justo antes y el realm de prueba lo deja valer lo suficiente.
set -euo pipefail
cd "$(dirname "$0")/.."
BASE=${1:-}; TOKEN=${2:-}; EMPRESA=${3:-}; USUARIO=${4:-}; ROL=${5:-}
[[ -n $BASE && -n $TOKEN && $# -le 5 && ( $# -eq 2 || $# -eq 5 ) ]] || {
  echo "uso: scripts/seguridad.sh <url-base> <token-de-admin> [<empresa-id> <usuario-id> <rol-id>]" >&2; exit 1; }
# Nunca contra algo que no sea esta máquina: ZAP lanza ataques de verdad (crea y cambia datos).
[[ $BASE =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?$ ]] || { echo "seguridad.sh solo escanea el servicio local (127.0.0.1 o localhost), no $BASE" >&2; exit 1; }
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }
command -v docker >/dev/null || { echo "falta docker" >&2; exit 1; }

# Imagen oficial de ZAP en versión fija (https://www.zaproxy.org/docs/docker/about/).
ZAP_IMAGEN=ghcr.io/zaproxy/zaproxy:2.17.1
SALIDA=target/seguridad
rm -rf "$SALIDA"; mkdir -p "$SALIDA"
# El usuario «zap» de la imagen (uid 1000) escribe aquí los reportes, sea cual sea el dueño de la carpeta.
chmod a+rwx "$SALIDA"
if [[ -n $EMPRESA ]]; then
  jq --arg e "$EMPRESA" --arg u "$USUARIO" --arg r "$ROL" '
    .components.parameters.Id.example = $e | .components.parameters.EmpresaId.example = $e
    | .components.parameters.UsuarioId.example = $u | .components.parameters.RolFiltro.example = $r
    | .components.schemas.AgregarUsuario.properties.rol_id.example = $r
    | .components.schemas.CambiarRol.properties.rol_id.example = $r' \
    docs/api/openapi.json >"$SALIDA/openapi.json"
else
  cp docs/api/openapi.json "$SALIDA/openapi.json"
fi

# Con el token ya vencido o mal copiado, todo el escaneo sería 401: se comprueba antes de gastar minutos.
ESTADO=$(curl -s -o /dev/null -w '%{http_code}' -H "authorization: Bearer $TOKEN" "$BASE/v1/empresas?limite=1")
[[ $ESTADO == 200 ]] || { echo "el token de admin no sirve (GET /v1/empresas dio $ESTADO); ZAP no probaría nada" >&2; exit 1; }

# -t contrato (relativo a /zap/wrk) · -f openapi · -O reemplaza el servidor del contrato por el de prueba · -I no falla
# por avisos (el criterio de medio o alto lo aplica este script con el JSON) · -J y -r reportes.
# -z: «-silent» («Ensures ZAP does not make any unsolicited requests, including check for updates», según
# `zap.sh -cmd -help` de la imagen 2.17.1) y las claves
# replacer.full_list(0).* definen una regla del complemento Replacer: la cabecera Authorization de todos los pedidos
# (matchtype REQ_HEADER; regex=false porque Match String es el nombre de la cabecera).
# --network host: ZAP ve 127.0.0.1 de esta máquina, donde escucha el servicio.
CODIGO=0
# Con nombre propio y tope de memoria: si este script se corta, la limpieza lo borra y no queda un ZAP huérfano.
ZAP_NOMBRE="crm-zap-$$"
# Puerto del proxy de ZAP: uno libre de esta máquina (con --network host, el 8080 por defecto choca con cualquier otro
# programa que lo use).
ZAP_PUERTO=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
trap 'docker rm -f "$ZAP_NOMBRE" >/dev/null 2>&1 || true' EXIT
# Con la API actual (164 rutas) ZAP pasa de 2 GiB y el núcleo lo mata por memoria (OOM): zap-api-scan sale con el código 3
# (issue #117). Con 4 GiB termina; el CI de GitHub tiene unos 7 GB.
docker run --rm --name "$ZAP_NOMBRE" --memory 4g --network host -v "$PWD/$SALIDA:/zap/wrk:rw" "$ZAP_IMAGEN" \
  zap-api-scan.py -P "$ZAP_PUERTO" -t openapi.json -f openapi -O "$BASE" -I -r informe.html -J informe.json \
  -z "-silent -config replacer.full_list(0).description=autorizacion -config replacer.full_list(0).enabled=true -config replacer.full_list(0).matchtype=REQ_HEADER -config replacer.full_list(0).matchstr=Authorization -config replacer.full_list(0).regex=false -config 'replacer.full_list(0).replacement=Bearer $TOKEN'" \
  >"$SALIDA/zap.log" 2>&1 || CODIGO=$?
# Códigos de zap-api-scan.py (https://www.zaproxy.org/docs/docker/api-scan/): 0 bien, 1 hay FAIL, 2 hay WARN, 3 otro fallo.
if [[ $CODIGO -ne 0 && $CODIGO -ne 2 ]] || [[ ! -s $SALIDA/informe.json ]]; then
  echo "ZAP no terminó bien (código $CODIGO); últimas líneas de $SALIDA/zap.log:" >&2
  tail -20 "$SALIDA/zap.log" >&2
  exit 1
fi

# Si el token venció durante el escaneo, los últimos pedidos fueron 401 y el escaneo no probó todo: no vale.
ESTADO=$(curl -s -o /dev/null -w '%{http_code}' -H "authorization: Bearer $TOKEN" "$BASE/v1/empresas?limite=1")
[[ $ESTADO == 200 ]] || { echo "el token dejó de servir durante el escaneo (dio $ESTADO): repítelo" >&2; exit 1; }

# riskcode de ZAP: 0 informativo, 1 bajo, 2 medio, 3 alto.
ALERTAS='[.site[].alerts[]]'
for nivel in "3 altas" "2 medias" "1 bajas" "0 informativas"; do
  n=$(jq --arg r "${nivel%% *}" "$ALERTAS | map(select(.riskcode == \$r)) | length" "$SALIDA/informe.json")
  echo "  ZAP: $n alertas ${nivel#* }"
done
GRAVES=$(jq -r "$ALERTAS | map(select((.riskcode | tonumber) >= 2)) | .[] | \"  ✘ [\\(.riskdesc)] \\(.name) (\\(.instances | length) pedidos)\"" "$SALIDA/informe.json")
jq -r "$ALERTAS | map(select(.riskcode == \"1\")) | .[] | \"  · baja: \\(.name) (\\(.instances | length) pedidos)\"" "$SALIDA/informe.json"
if [[ -n $GRAVES ]]; then
  echo "$GRAVES"
  echo "ZAP halló alertas de riesgo medio o alto; el detalle está en $SALIDA/informe.html" >&2
  exit 1
fi
echo "  ✔ ZAP: sin alertas de riesgo medio ni alto (reporte en $SALIDA/informe.html)"
