# Ensayo B3. Usa la campaña, la empresa y las sesiones de probar_campanas y el proveedor de e2e.sh.

# Conecta únicamente la cuenta recién creada a una credencial de prueba.
conectar_meta() {
  sql_empresa "$LOG" <<SQL
WITH nueva AS (
  INSERT INTO integraciones.integraciones(empresa_id, proveedor, tipo_token, id_externo, secreto_ref, conectada_por, estado, conectada_en)
  SELECT empresa_id,'meta','usuario','1234567','meta_b3_local',id,'activa',now() FROM usuarios.membresias
  WHERE empresa_id='$LOG' AND usuario_id='$ROSA_ID' RETURNING id
)
UPDATE anuncios.cuentas_anuncios SET integracion_id=nueva.id FROM nueva WHERE cuentas_anuncios.id='$CUENTA' AND empresa_id='$LOG';
SQL
  pedir_como "$ROSA" POST "$E/canales" "{\"plataforma\":\"facebook\",\"nombre\":\"Página B3\",\"id_externo\":\"1234567\",\"marca_id\":\"$MARCA_C\"}"
  esperar "página de prueba vinculada a la marca" 201
}

# El simulador solo informa de cantidades e identificadores de los envíos.
informe_meta() {
  curl -fsS "http://127.0.0.1:$META_PUERTO/_pruebas" | jq -r "$1"
}

# El receptor autentica los bytes antes de escribir. Cada copia se manda en una conexión independiente.
enviar_avisos_meta() {
  local url="$API/webhooks/meta" reto cuerpo firma n pid trabajos=()
  reto="$url?hub.mode=subscribe&hub.challenge=758&hub.verify_token"
  comprobar "reto con credencial equivocada" 403 "$(curl -s -o /dev/null -w '%{http_code}' "$reto=falso")"
  comprobar "reto verificado" 758 "$(curl -fsS "$reto=$RETO_META")"
  cuerpo='{"object":"page","entry":[{"id":"1234567","changes":[{"field":"leadgen","value":{"page_id":"1234567","form_id":"21","leadgen_id":"42"}}]}]}'
  firma=$(printf %s "$cuerpo" | CLAVE="$FIRMA_META" python3 -I -c 'import os,hmac,sys; print("sha256="+hmac.digest(os.environ["CLAVE"].encode(),sys.stdin.buffer.read(),"sha256").hex())')
  comprobar "aviso sin firma" 401 "$(curl -s -o /dev/null -w '%{http_code}' -d "$cuerpo" "$url")"
  comprobar "un byte extra invalida la firma" 401 "$(curl -s -o /dev/null -w '%{http_code}' -H "x-hub-signature-256: $firma" -d "$cuerpo " "$url")"
  comprobar "nada persistido antes de autenticar" 0 "$(cantidad_avisos_meta)"
  for n in {1..5}; do
    curl -s -o /dev/null -w '%{http_code}' -H "x-hub-signature-256: $firma" -d "$cuerpo" "$url" >"target/e2e/meta-$n.estado" &
    trabajos+=("$!")
  done
  for pid in "${trabajos[@]}"; do wait "$pid"; done
  for n in {1..5}; do comprobar "acuse de la copia $n" 200 "$(<"target/e2e/meta-$n.estado")"; done
  comprobar "cinco entregas simultáneas conservan un solo aviso" 1 "$(cantidad_avisos_meta)"
}

# La cola es global. La comprobación explícita identifica también a la empresa.
cantidad_avisos_meta() {
  sql_empresa "$LOG" <<<"SELECT count(*) FROM webhooks.webhooks_recibidos WHERE empresa_id='$LOG' AND id_externo='42';"
}

# Espera a que el trabajador termine cada intento y comprueba solo los metadatos expuestos al equipo.
esperar_aviso_meta() {
  local n
  for n in {1..50}; do
    pedir_como "$ROSA" GET "$E/anuncios/avisos?con_error=true"
    [[ $(jq -r '.datos[0].motivo' <<<"$CUERPO") == "$1" ]] && break
    sleep 0.2
  done
  esperar "el equipo conoce el motivo $1" 200 .datos[0].motivo "$1"
  comprobar "la consulta omite los datos del formulario" true "$(jq '.datos[0] | keys == ["id","intentos","motivo","proveedor","recibido_en"]' <<<"$CUERPO")"
  comprobar "el aviso aún no autoriza un lead" 0 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM seguimiento.leads WHERE id_externo='42';")"
}

# A37 y A79. Primero se vincula la campaña y después se declara su consentimiento sin subir una página.
probar_avisos_meta() {
  local campana n total codigo formulario
  enviar_avisos_meta
  esperar_aviso_meta sin_campana
  pedir_como "$ROSA" POST "$E/campanas" "{\"nombre\":\"Formulario B3\",\"frase\":\"Inscripción Meta B3\",\"producto_id\":\"$PRODUCTO\",\"cuenta_anuncios_id\":\"$CUENTA\",\"id_externo\":\"951753\"}"
  esperar "vinculación de la campaña del formulario" 201 .id_externo 951753
  campana=$(jq -r .id <<<"$CUERPO")
  codigo=$(jq -r .codigo <<<"$CUERPO")
  esperar_aviso_meta sin_consentimiento_declarado
  formulario=$(jq -c '.registro="formulario" | .preguntas=.preguntas[:2] | .filtro=false' <<<"$LANDING")
  pedir_como "$ROSA" PUT "$E/campanas/$campana/landing" "$formulario"
  esperar "declaración de consentimiento de la campaña" 200
  esperar_aviso_meta sin_consentimiento_declarado
  pedir_como "$ROSA" POST "$E/campanas/$campana/publicar"
  esperar "el formulario de Meta no requiere los seis pasos de una página" 200 .estado publicada
  for n in {1..50}; do
    total=$(sql_empresa "$LOG" <<<"SELECT count(*) FROM seguimiento.leads WHERE id_externo='42' AND campana_id='$campana';")
    [[ $total == 1 ]] && break
    sleep 0.2
  done
  comprobar "el reproceso crea un único lead con su campaña" 1 "$total"
  comprobar "se recuperó el mismo aviso" 1 "$(cantidad_avisos_meta)"
  comprobar "sin archivo no hay página pública" 404 "$(curl -s -o /dev/null -w '%{http_code}' "$API/l/$codigo/")"
}

# El Pixel solo debe leer conteos cuando la aprobación corresponde a la revisión vigente.
probar_pixel_meta() {
  local cuenta="$E/anuncios/cuentas/$CUENTA" n
  for n in 1 2; do
    pedir_como "$ROSA" GET "$cuenta/pixeles"
    esperar "lista de Pixel de la cuenta, petición $n" 200 '.datos[0].id_meta' 123451234
  done
  comprobar "la segunda consulta usa la caché" 1 "$(informe_meta .listas)"
  # Una revisión posterior a la aprobación impide la lectura y no consume una consulta al simulador.
  sql_dueno "UPDATE campanas.landing_pasos SET completado_en=now()-interval '2 hours' WHERE empresa_id='$LOG' AND campana_id='${C##*/}' AND paso='aprobar'"
  pedir_como "$ROSA" POST "$C/pixel/actualizar"
  esperar "la aprobación anterior a la revisión no permite leer el Pixel" 404 .error.codigo no_existe
  comprobar "una aprobación anterior no consulta al proveedor" 0 "$(informe_meta .lecturas)"

  # Los tres pasos comparten el reloj de la transacción y preceden a los conteos simulados.
  sql_dueno "UPDATE campanas.landings SET revisada_en=now()-interval '2 hours 2 minutes'
               WHERE empresa_id='$LOG' AND campana_id='${C##*/}';
             UPDATE campanas.landing_pasos SET completado_en=now()-interval '2 hours 1 minute'
               WHERE empresa_id='$LOG' AND campana_id='${C##*/}' AND paso='enlace';
             UPDATE campanas.landing_pasos SET completado_en=now()-interval '2 hours'
               WHERE empresa_id='$LOG' AND campana_id='${C##*/}' AND paso='aprobar'"
  pedir_como "$ROSA" POST "$C/pixel/actualizar"
  esperar "actualización y comprobación automática" 200 '[.estado,.comprobado]|join(" ")' 'actualizado true'
  pedir_como "$ROSA" GET "$cuenta/pixel/lecturas"
  esperar "conteos horarios de la etapa de entrada" 200 '.datos[]|select(.evento=="Etapa_Taller_Entro")|.conteo' 3
  pedir_como "$ROSA" POST "$C/pixel/actualizar"
  esperar "una segunda lectura inmediata se omite" 200 .estado omitido
  comprobar "una sola consulta al proveedor" 1 "$(informe_meta .lecturas)"
}

# La cola se comprueba tras el acuse. El proveedor registra cada intento, incluidos los duplicados.
probar_conversiones_meta() {
  local n cerradas
  for n in {1..60}; do
    cerradas=$(sql_empresa "$LOG" <<<"SELECT count(*) FROM webhooks.eventos_salida WHERE entidad_id='$LEAD' AND enviado_en IS NOT NULL AND NOT (contenido ?| array['ph','em','client_ip_address','client_user_agent','fbp','fbc']);")
    [[ $cerradas == 2 ]] && break
    sleep 0.2
  done
  comprobar "dos acuses y contenido sin datos de contacto" 2 "$cerradas"
  comprobar "identificadores originales y una entrega de cada evento" "CompleteRegistration:ev-cr-e2e Lead:ev-lead-e2e" \
    "$(informe_meta '.eventos | map(.nombre+":"+.id) | sort | join(" ")')"
}
