# E2E de la fase 5, ventas y eventos (spec 020, T7). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a
# `probar_fase5` con el servicio ya arrancado (con `CRM_ARCHIVOS_DIR` para las capturas y `CRM_OFERTAS_INTERVALO_MS` corto
# para el trabajo de ofertas). Usa lo que define e2e.sh y scripts/e2e/agente.sh: $API, $LOG (la empresa con Rosa,
# Administradora; Juan, que pasa a Gerencia mientras dura la sección; y Beto, de Atención al cliente), $AJENA, $MARCA_A, $FALLAS, `sesion`, `pedir_como`,
# `esperar`, `comprobar` y `sql_empresa`. No agrega personas (no manda correos) y no usa pasarela, WhatsApp ni cobro real.
#
# Qué prueba, con pedidos reales con curl contra el servicio compilado y PostgreSQL y Keycloak reales:
#   - 020-H3: Gerencia crea un evento, Atención inscribe, sube la captura de la separación y la valida (confirma la
#     inscripción), hace el check-in con deuda («debe») y lo deshace;
#   - 020-H4: un pago repetido sale como excepción, Atención registra la devolución (la alerta se apaga), Atención no la puede
#     ver en la lista ni aprobar y Gerencia sí; y en la lista de espera una oferta vencida pasa sola al siguiente (el trabajo de ofertas),
#     auditada como sistema;
#   - 401 sin token y 404 para otra empresa en una ruta de cada pantalla.

# captura_f5 TOKEN PEDIDO MONTO OPERACION RELLENO → sube una captura PNG (la firma y un relleno distinto, para que cada una
# sea otro archivo) y deja en $ESTADO y $CUERPO la respuesta.
captura_f5() {
  local archivo=target/e2e/captura-$4.png
  printf '\x89PNG\r\n\x1a\n%s' "$5" >"$archivo"
  ESTADO=$(curl -s -o target/e2e/cuerpo.json -w '%{http_code}' -X POST \
    "$API/v1/empresas/$LOG/pedidos/$2/pagos?via=yape&monto_centimos=$3&operacion=$4" \
    -H "authorization: Bearer $1" -H 'content-type: image/png' --data-binary "@$archivo")
  CUERPO=$(cat target/e2e/cuerpo.json)
}

# contacto_f5 NOMBRE → crea un contacto de $LOG con SQL como crm_app (con la empresa fijada) y escribe su id.
contacto_f5() {
  sql_empresa "$LOG" <<<"INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ('$LOG', '$1') RETURNING id;" | head -1
}

# evento_f5 TOKEN NOMBRE PRECIO CUPOS → crea el evento (dentro de 30 días) y deja su producto en $EV_PRODUCTO y su fecha en
# $EV_FECHA.
evento_f5() {
  local inicia
  inicia=$(date -u -d '+30 days' +%Y-%m-%dT15:00:00Z)
  pedir_como "$1" POST "/v1/empresas/$LOG/eventos" "{\"marca_id\":\"$MARCA_A\",\"nombre\":\"$2\",\"precio_centimos\":$3,\"moneda\":\"PEN\",\"porcentaje_separacion\":50,\"fecha\":{\"inicia_en\":\"$inicia\",\"modalidad\":\"presencial\",\"lugar\":\"Lima\",\"cupos\":$4}}"
  EV_PRODUCTO=$(jq -r .producto_id <<<"$CUERPO"); EV_FECHA=$(jq -r '.fechas[0].id' <<<"$CUERPO")
}

# rol_de_juan_f5 USUARIO ROL_ID → Rosa le cambia el rol a Juan con la versión que tiene hoy; deja la respuesta en $ESTADO y
# $CUERPO.
rol_de_juan_f5() {
  pedir_como "$ROSA5" GET "/v1/empresas/$LOG/usuarios/$1"
  pedir_como "$ROSA5" PATCH "/v1/empresas/$LOG/usuarios/$1" "{\"version\":$(jq -r '.version // 0' <<<"$CUERPO"),\"rol_id\":\"$2\"}"
}

# aprobar_f5 TOKEN PAGO → Atención valida la captura.
aprobar_f5() { pedir_como "$1" POST "/v1/empresas/$LOG/pagos/$2/revision" '{"decision":"aprobar"}'; }

probar_fase5() {
  echo "Ventas y eventos (spec 020)"
  sesion juan JUAN5; sesion beto ATC5; sesion rosa ROSA5
  # Juan pasa a Gerencia mientras dura esta sección (otras lo dejan en otro rol) y al final vuelve al que tenía. Atención al
  # cliente es Beto (Ana quedó suspendida más arriba).
  local juan original gerencia
  pedir_como "$ROSA5" GET "/v1/empresas/$LOG/roles"; gerencia=$(jq -r '.[]? | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
  pedir_como "$ROSA5" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan=$(jq -r '.datos[]? | select(.correo=="juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  original=$(jq -r '.datos[]? | select(.correo=="juan@renaser.pe") | .rol.id' <<<"$CUERPO")
  rol_de_juan_f5 "$juan" "$gerencia"; esperar "Juan es de Gerencia para esta sección" 200 .rol.nombre Gerencia
  local base="/v1/empresas/$LOG" carla bea dora ins codigo item pedido pago1 pago2 pago3 duplicado reembolso
  local evento fecha retiro fecha_retiro ins_retiro i

  # 020-H3
  evento_f5 "$JUAN5" "Taller de liderazgo E2E" 28000 5
  esperar "Gerencia crea el evento con su fecha" 201 '.fechas | length' 1
  evento=$EV_PRODUCTO; fecha=$EV_FECHA
  evento_f5 "$ATC5" "No le toca" 100 1; esperar "Atención no crea eventos (403)" 403
  carla=$(contacto_f5 "Carla Ruiz E2E")
  pedir_como "$ATC5" POST "$base/inscripciones" "{\"fecha_id\":\"$fecha\",\"contacto_id\":\"$carla\",\"acompanantes\":0}"
  esperar "Atención inscribe a Carla (queda registrada, con su código)" 201 '"\(.estado) \(.codigo | test("^TAL-[0-9]{4}$"))"' "registrada true"
  ins=$(jq -r .id <<<"$CUERPO"); codigo=$(jq -r .codigo <<<"$CUERPO"); item=$(jq -r .pedido_item_id <<<"$CUERPO")
  pedir_como "$ATC5" GET "$base/eventos/$evento/inscripciones"
  pedido=$(jq -r "[.inscripciones[]? | select(.id == \"$ins\") | .pedido_id][0] // empty" <<<"$CUERPO")
  comprobar "la inscripción trae su pedido de ventas (para enlaces y pagos)" \
    "$(sql_empresa "$LOG" <<<"SELECT pedido_id FROM ventas.pedido_items WHERE id = '$item';")" "$pedido"
  captura_f5 "$ATC5" "$pedido" 14000 "E2E-OP1-$$" uno
  esperar "sube la captura de la separación (por revisar)" 201 .estado por_revisar
  pago1=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ATC5" GET "$base/pagos/por-revisar"
  esperar "la captura está en la cola por revisar, en soles" 200 \
    "[.pagos[]? | select(.pago_id == \"$pago1\") | \"\(.moneda) \(.monto_centimos)\"] | join(\",\")" "PEN 14000"
  aprobar_f5 "$ATC5" "$pago1"; esperar "la valida y el pedido queda confirmado" 200 .pedido_confirmado true
  pedir_como "$ATC5" GET "$base/eventos/$evento/inscripciones"
  esperar "la inscripción quedó confirmada en la misma transacción" 200 \
    "[.inscripciones[]? | select(.id == \"$ins\") | .estado] | join(\",\")" confirmada
  pedir_como "$ATC5" POST "$base/eventos/$evento/check-in" "{\"codigo\":\"$codigo\"}"
  esperar "check-in con deuda: pasa y se cobra ahí" 200 '"\(.resultado) \(.deuda_centimos)"' "debe 14000"
  pedir_como "$ATC5" POST "$base/eventos/$evento/check-in" "{\"codigo\":\"$codigo\"}"
  esperar "repetirlo dice que ya ingresó" 200 .resultado ya-ingreso
  pedir_como "$ATC5" DELETE "$base/inscripciones/$ins/llegada"; esperar "se deshace la llegada" 204
  pedir_como "$ATC5" GET "$base/eventos/$evento/inscripciones"
  esperar "y ya no figura como llegada" 200 "[.inscripciones[]? | select(.id == \"$ins\") | .llegada_en] | map(tostring) | join(\",\")" null

  # 020-H4
  captura_f5 "$ATC5" "$pedido" 14000 "E2E-OP2-$$" dos; pago2=$(jq -r .id <<<"$CUERPO")
  aprobar_f5 "$ATC5" "$pago2"; esperar "el saldo se paga con otra captura" 200
  captura_f5 "$ATC5" "$pedido" 14000 "E2E-OP3-$$" tres; pago3=$(jq -r .id <<<"$CUERPO")
  aprobar_f5 "$ATC5" "$pago3"; esperar "y llega una tercera, repetida, que también se valida" 200
  pedir_como "$ATC5" GET "$base/pagos/excepciones"
  esperar "el pago repetido sale como excepción «duplicado»" 200 \
    "[.excepciones[]? | select(.inscripcion.id == \"$ins\") | .tipo] | join(\",\")" duplicado
  duplicado=$(jq -r "[.excepciones[]? | select(.inscripcion.id == \"$ins\")][0].pago_id // empty" <<<"$CUERPO")
  pedir_como "$ATC5" POST "$base/pagos/$duplicado/reembolsos" '{"monto_centimos":14000,"motivo":"Pagó dos veces"}'
  esperar "Atención registra la devolución, sin aprobar" 201 .aprobado false
  reembolso=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ATC5" GET "$base/pagos/excepciones"
  esperar "la alerta se apaga apenas se registra" 200 "[.excepciones[]? | select(.inscripcion.id == \"$ins\")] | length" 0
  pedir_como "$ATC5" GET "$base/reembolsos/por-aprobar"; esperar "Atención no ve las devoluciones por aprobar (403)" 403
  pedir_como "$JUAN5" GET "$base/reembolsos/por-aprobar"
  esperar "Gerencia la ve en la lista, con quién pagó" 200 "[.reembolsos[]? | select(.id == \"$reembolso\") | .contacto.id] | join(\",\")" "$carla"
  pedir_como "$ATC5" POST "$base/reembolsos/$reembolso/aprobacion"; esperar "Atención no aprueba devoluciones (403)" 403
  pedir_como "$JUAN5" POST "$base/reembolsos/$reembolso/aprobacion"; esperar "Gerencia la aprueba" 200 .aprobado true
  pedir_como "$JUAN5" GET "$base/reembolsos/por-aprobar"
  esperar "y sale de la lista" 200 "[.reembolsos[]? | select(.id == \"$reembolso\")] | length" 0
  pedir_como "$ATC5" GET "$base/cobranza"
  esperar "con la devolución aprobada, la cobranza lo ve cobrado" 200 \
    "[.cobranza[]? | select(.inscripcion.id == \"$ins\") | .inscripcion.cobro.etapa] | join(\",\")" cobrado

  # La lista de espera: 1 cupo, se libera, se ofrece a Bea, su oferta vence y el trabajo se la ofrece sola a Dora.
  evento_f5 "$JUAN5" "Retiro E2E" 0 1; esperar "Gerencia crea un evento gratis de 1 cupo" 201
  retiro=$EV_PRODUCTO; fecha_retiro=$EV_FECHA
  pedir_como "$ATC5" POST "$base/inscripciones" "{\"fecha_id\":\"$fecha_retiro\",\"contacto_id\":\"$carla\",\"acompanantes\":0}"
  esperar "Carla ocupa el único cupo (gratis: nace confirmada)" 201 .estado confirmada
  ins_retiro=$(jq -r .id <<<"$CUERPO")
  bea=$(contacto_f5 "Bea Quispe E2E"); dora=$(contacto_f5 "Dora Vela E2E")
  for i in "$bea" "$dora"; do
    pedir_como "$ATC5" POST "$base/eventos/$retiro/lista-espera" "{\"fecha_id\":\"$fecha_retiro\",\"contacto_id\":\"$i\"}"
    esperar "se anota en la lista de espera" 201
  done
  # 020-E14
  pedir_como "$ATC5" POST "$base/inscripciones/$ins_retiro/llegada"; esperar "Carla llega" 200
  pedir_como "$ATC5" POST "$base/inscripciones/$ins_retiro/cancelacion"; esperar "a quien ya llegó no se le cancela" 409 .error.codigo ya_ingreso
  pedir_como "$ATC5" DELETE "$base/inscripciones/$ins_retiro/llegada"; esperar "Atención deshace su llegada" 204
  pedir_como "$ATC5" POST "$base/inscripciones/$ins_retiro/cancelacion"; esperar "Carla cancela y libera el cupo" 204
  pedir_como "$ATC5" POST "$base/eventos/$retiro/lista-espera/ofrecer" "{\"fecha_id\":\"$fecha_retiro\"}"
  esperar "Atención le ofrece el cupo a Bea (la más antigua)" 200 .oferta.contacto_id "$bea"
  # Como si pasaran 13 horas: la oferta de Bea ya venció. Nadie pide nada: el trabajo de ofertas se la ofrece a Dora.
  sql_empresa "$LOG" <<<"UPDATE eventos.lista_espera SET ofrecido_en = now() - interval '13 hours', ofrecido_hasta = now() - interval '1 hour' WHERE empresa_id = '$LOG' AND fecha_evento_id = '$fecha_retiro' AND contacto_id = '$bea';" >/dev/null
  local con_oferta=""
  for _ in $(seq 1 30); do
    con_oferta=$(sql_empresa "$LOG" <<<"SELECT contacto_id FROM eventos.lista_espera WHERE empresa_id = '$LOG' AND fecha_evento_id = '$fecha_retiro' AND ofrecido_hasta > now();")
    [[ -n $con_oferta ]] && break
    sleep 1
  done
  comprobar "la oferta vencida pasa sola a Dora (trabajo de ofertas)" "$dora" "$con_oferta"
  pedir_como "$ATC5" GET "$base/eventos/$retiro/lista-espera"
  esperar "la lista muestra la oferta vigente de Dora" 200 "[.espera[]? | select(.oferta_hasta != null) | .contacto.id] | join(\",\")" "$dora"
  pedir_como "$ROSA5" GET "$base/auditoria?limite=100"
  esperar "la oferta automática queda en la auditoría como sistema" 200 \
    '[.datos[]? | select(.entidad == "oferta_de_cupo" and .actor_tipo == "sistema")] | length > 0' true

  # Seguridad: cada pantalla niega sin sesión y esconde lo de otra empresa
  pedir_como "" GET "$base/eventos"; esperar "sin sesión, 401" 401
  pedir_como "$ATC5" GET "/v1/empresas/$AJENA/pagos/excepciones"; esperar "las excepciones de otra empresa son 404" 404
  pedir_como "$ATC5" GET "/v1/empresas/$AJENA/eventos/$evento/puerta?buscar=carla"; esperar "su puerta también" 404
  rol_de_juan_f5 "$juan" "$original"; esperar "Juan vuelve al rol en que lo encontró" 200 .rol.id "$original"
}
