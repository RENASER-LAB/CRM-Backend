# E2E de la página de pago (spec 029, bloque 1). No se corre solo: `scripts/e2e.sh` lo carga con `source` después de
# scripts/e2e/fase5.sh, cuyas ayudas usa (`evento_f5`, `contacto_f5`), y llama a `probar_pagina_pago`. Usa $API, $LOG,
# $MARCA_A, $REGISTRO, `sesion`, `pedir_como`, `esperar` y `comprobar`. No usa pasarela, WhatsApp ni dinero real.
#
# Qué prueba, con pedidos reales con curl contra el servicio compilado y PostgreSQL y Keycloak reales:
#   - 029-R6: Rosa define el Yape y la cuenta de la marca, y un cambio con una versión vieja no la pisa (409);
#   - 029-R1 y R3: Atención crea el enlace a la página; la persona la abre SIN sesión, sube su captura de la separación y queda
#     por revisar; Atención la valida, la inscripción queda confirmada y la página pasa a cobrar solo el saldo;
#   - 029-R7: un código inventado responde 404 y el código del enlace no aparece en el registro del servicio.

# captura_publica PAGINA MONTO → sube como anónimo una captura PNG y deja el estado en $ESTADO.
captura_publica() {
  local archivo=target/e2e/captura-pagina-$2.png
  printf '\x89PNG\r\n\x1a\npagina-%s' "$2" >"$archivo"
  ESTADO=$(curl -s -o target/e2e/cuerpo.json -w '%{http_code}' -X POST "$API$1/captura?medio=yape&monto_centimos=$2" \
    -H 'content-type: image/png' --data-binary "@$archivo")
  CUERPO=$(cat target/e2e/cuerpo.json)
}

probar_pagina_pago() {
  echo "Página de pago (spec 029)"
  local ROSA9 ATC9 base="/v1/empresas/$LOG" ajustes version persona ins pedido enlace pagina codigo pago
  sesion rosa ROSA9; sesion beto ATC9
  ajustes='{"yape":{"celular":"900000009","titular":"Escuela Renaser"},"cuentas":[{"banco":"BCP","moneda":"PEN","numero":"191-0000000-0-09","titular":"Escuela Renaser"}],"medios":["yape","transferencia"],"version":null}'
  pedir_como "$ATC9" PUT "$base/marcas/$MARCA_A/cobros" "$ajustes"; esperar "Atención no cambia a dónde se paga (403)" 403
  pedir_como "$ROSA9" PUT "$base/marcas/$MARCA_A/cobros" "$ajustes"
  esperar "Rosa define el Yape y la cuenta de la marca" 200 '.medios | join(",")' "yape,transferencia"
  version=$(jq -r .version <<<"$CUERPO")
  pedir_como "$ROSA9" PUT "$base/marcas/$MARCA_A/cobros" "$ajustes"
  esperar "quien no vio el cambio no lo pisa (409)" 409 .error.codigo cambio_ajeno
  comprobar "los ajustes devuelven su versión" true "$([[ -n $version && $version != null ]] && echo true)"

  evento_f5 "$ROSA9" "Taller de cobro E2E" 28000 5; esperar "un evento para cobrar" 201
  persona=$(contacto_f5 "Persona que paga E2E")
  pedir_como "$ATC9" POST "$base/inscripciones" "{\"fecha_id\":\"$EV_FECHA\",\"contacto_id\":\"$persona\",\"acompanantes\":0}"
  esperar "Atención la inscribe" 201
  ins=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ATC9" GET "$base/eventos/$EV_PRODUCTO/inscripciones"
  pedido=$(jq -r "[.inscripciones[]? | select(.id == \"$ins\") | .pedido_id][0] // empty" <<<"$CUERPO")
  pedir_como "$ATC9" POST "$base/pedidos/$pedido/enlaces" '{"tipo":"total","enviado":true}'
  esperar "Atención crea el enlace a la página de pago" 201 .monto_centimos 28000
  enlace=$(jq -r .url <<<"$CUERPO"); codigo=${enlace##*/}; pagina="/v1/pagar/$codigo"
  comprobar "la dirección es la página del CRM con un código de 64 caracteres" "localhost:3000/pagar 64" \
    "$(sed -E 's|^https?://||; s|/[^/]*$||' <<<"$enlace") ${#codigo}"

  pedir_como "" GET "$pagina"
  esperar "la persona abre la página sin sesión y ve el Yape de la marca" 200 '"\(.estado) \(.por_pagar_centimos) \(.yape.celular)"' \
    "por_pagar 28000 900000009"
  comprobar "la página no muestra datos de la persona ni ids" "false" "$(jq 'tostring | test("Persona que paga|'"$pedido"'")' <<<"$CUERPO")"
  pedir_como "" GET "/v1/pagar/$(printf '%064d' 0)"; esperar "un código inventado no existe (404)" 404
  captura_publica "$pagina" 14000; esperar "sube la captura de la separación" 204
  pedir_como "" GET "$pagina"; esperar "la página queda en revisión" 200 .estado en_revision
  captura_publica "$pagina" 14000; esperar "una segunda captura espera a la primera (422)" 422

  pago=$(sql_empresa "$LOG" <<<"SELECT id FROM ventas.pagos WHERE pedido_id = '$pedido';" | head -1)
  pedir_como "$ATC9" POST "$base/pagos/$pago/revision" '{"decision":"aprobar"}'
  esperar "Atención valida la captura y el pedido queda confirmado" 200 .pedido_confirmado true
  pedir_como "$ATC9" GET "$base/eventos/$EV_PRODUCTO/inscripciones"
  esperar "la inscripción quedó confirmada" 200 "[.inscripciones[]? | select(.id == \"$ins\") | .estado] | join(\",\")" confirmada
  pedir_como "" GET "$pagina"; esperar "la página cobra solo el saldo" 200 '"\(.estado) \(.por_pagar_centimos)"' "por_pagar 14000"
  if grep -q "$codigo" "$REGISTRO"; then echo "  ✘ el código del enlace quedó en el registro"; FALLAS=$((FALLAS+1)); else
    echo "  ✔ el código del enlace no queda en el registro"; fi
}
