# E2E de campañas y del receptor único de registro (spec 024, bloque B1). No se corre solo: `scripts/e2e.sh` lo carga con
# `source` y llama a `probar_campanas` con el servicio ya arrancado (con `CRM_ARCHIVOS_DIR` para la página y
# `CRM_CLAVE_MARCA_PRUEBA` para la marca de prueba). Usa lo que define e2e.sh y scripts/e2e/agente.sh: $API, $LOG (la empresa
# de Rosa, Administradora), $BD, $FALLAS, `sesion`, `pedir_como`, `esperar`, `comprobar`, `sql_dueno` y `sql_empresa`.
#
# Qué prueba, con pedidos reales con curl contra el servicio compilado y PostgreSQL y Keycloak reales, sin red externa:
#   - una campaña con su cuenta, su Pixel y su landing con cuestionario recorre los seis pasos con la marca de prueba y se publica;
#   - la página se sirve en /l/<código>/ y en borrador o con un código que no existe responde el mismo 404;
#   - el registro parcial crea un lead incompleto en seguimiento; el completo con el mismo registro_id lo completa con su
#     campaña; repetido no duplica el lead, las filas de la Conversions API ni la confirmación por WhatsApp (que queda en cola);
#   - sin la casilla, 422 y nada se guarda; y la fila de recuperación queda cerrada sin datos personales.

source scripts/e2e/editor_local.sh

# registro_c CODIGO REGISTRO_ID COMPLETO TELEFONO [ACEPTA] → manda el envío al receptor y deja $ESTADO y $CUERPO.
registro_c() {
  local cuerpo
  cuerpo=$(jq -nc --arg r "$2" --argjson c "$3" --arg t "$4" --argjson a "${5:-true}" --arg n "$P_NOMBRE" --arg w "$P_WHATSAPP" --arg v "$P_VIENES" \
    '{registro_id:$r, paso:(if $c then 2 else 1 end), completo:$c, respuestas:({($n):"Ana Pérez", ($w):$t} + (if $c then {($v):"Sí"} else {} end)),
      consentimiento_version:"v1", acepta_privacidad:$a, utm:{source:"meta", campaign:"e2e"},
      event_ids:{lead:"ev-lead-e2e", complete_registration:"ev-cr-e2e"}}')
  pedir_como "" POST "/l/$1/registro" "$cuerpo"
}

source scripts/e2e/dominio.sh

probar_campanas() {
  echo "Landing de punta a punta (spec 024, B1)"
  local ROSA=$ROSA5 COORDINACION=$1
  local E="/v1/empresas/$LOG" C CODIGO MARCA_C PRODUCTO PIXEL CUENTA R LEAD MARCA_P
  pedir_como "$ROSA" POST "$E/marcas" '{"nombre":"Escuela Campañas","nombre_corto":"EC","color":"#0f766e"}'; esperar "una marca para la campaña" 201
  MARCA_C=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ROSA" POST "$E/productos" "{\"marca_id\":\"$MARCA_C\",\"nombre\":\"Taller E2E\",\"tipo\":\"evento\",\"precio_centimos\":5000,\"moneda\":\"PEN\"}"
  esperar "el producto del evento" 201; PRODUCTO=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ROSA" POST "$E/marcas/$MARCA_C/recursos" "{\"tipo\":\"pixel_meta\",\"nombre\":\"pixel\",\"texto\":\"$((RANDOM*RANDOM))$RANDOM\",\"detalle\":\"Pixel E2E\"}"
  esperar "el Pixel de la marca" 201; PIXEL=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ROSA" POST "$E/anuncios/cuentas" "{\"plataforma\":\"meta\",\"nombre\":\"Cuenta E2E\",\"id_externo\":\"act_$((RANDOM*RANDOM))$RANDOM\",\"pixel_recurso_id\":\"$PIXEL\"}"
  esperar "la cuenta que anuncia, con su Pixel" 201; CUENTA=$(jq -r .id <<<"$CUERPO")
  conectar_meta
  # El número de WhatsApp de la marca y su plantilla aprobada de confirmación (los carga el dueño de las tablas, como en Chats).
  local CANAL_C; CANAL_C=$(cat /proc/sys/kernel/random/uuid)
  sql_dueno "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo, marca_id) VALUES ('$CANAL_C', '$LOG', 'whatsapp', 'Campañas', 'e2e-$CANAL_C', '$MARCA_C');
    INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ('$LOG', '$CANAL_C', '+519$(printf %08d $((RANDOM*RANDOM % 100000000)))');
    INSERT INTO conversaciones.plantillas (empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta) VALUES ('$LOG', '$CANAL_C', 'confirmacion', 'es', 'utilidad', 'Hola {{1}}, ya estás registrada', 'aprobada')"
  pedir_como "$ROSA" POST "$E/campanas" "{\"producto_id\":\"$PRODUCTO\",\"cuenta_anuncios_id\":\"$CUENTA\",\"nombre\":\"Taller E2E\",\"frase\":\"Hola, quiero el taller\",\"plantilla_confirmacion\":\"confirmacion\"}"
  esperar "Rosa crea la campaña: nace en borrador con su código" 201 '"\(.estado) \(.codigo | length)"' "borrador 8"
  C="$E/campanas/$(jq -r .id <<<"$CUERPO")"; CODIGO=$(jq -r .codigo <<<"$CUERPO")
  pedir_como "$COORDINACION" GET "$C"
  esperar "Coordinación consulta la campaña de la misma empresa" 200 .codigo "$CODIGO"
  local LANDING='{"version":1,"titular":"Taller E2E","descripcion":"Un taller","registro":"cuestionario","prefijo_eventos":"Taller",
    "etapas":[{"nombre":"Entro","disparador":"entro"}],"filtro":true,
    "consentimiento":{"version":"v1","texto":"Acepto que me escriban por WhatsApp.","cubre":[{"finalidad":"promociones","canal":"whatsapp"}]},
    "preguntas":[{"paso":1,"orden":1,"etiqueta":"Nombre","tipo":"nombre"},{"paso":1,"orden":2,"etiqueta":"WhatsApp","tipo":"whatsapp"},
      {"paso":2,"orden":3,"etiqueta":"¿Vienes?","tipo":"opcion_unica","opciones":[{"texto":"Sí","puntos":1},{"texto":"No","descalifica":true}]}]}'
  pedir_como "$ROSA" PUT "$C/landing" "$LANDING"; esperar "la landing y su cuestionario" 200 .pasos.actual 1
  P_NOMBRE=$(jq -r '.landing.preguntas[] | select(.tipo=="nombre") | .id' <<<"$CUERPO")
  P_WHATSAPP=$(jq -r '.landing.preguntas[] | select(.tipo=="whatsapp") | .id' <<<"$CUERPO")
  P_VIENES=$(jq -r '.landing.preguntas[] | select(.tipo=="opcion_unica") | .id' <<<"$CUERPO")
  probar_avisos_meta
  pedir_como "$ROSA" POST "$C/publicar"; esperar "sin la landing Publicada no se publica (409)" 409 .error.codigo falta_para_publicar
  pedir_como "$ROSA" POST "$C/pasos/aprobar"; esperar "el paso 5 antes del 4 es 409" 409 .error.codigo paso_fuera_de_orden
  ESTADO=$(curl -s -o target/e2e/cuerpo.json -w '%{http_code}' -X POST "$API$C/landing/pagina" -H "authorization: Bearer $ROSA" \
    -H 'content-type: text/html' --data-binary '<!doctype html><html lang="es"><body><h1>Taller E2E</h1><form><input name="nombre"><input type="tel"><select name="¿Vienes?"><option>Sí</option><option>No</option></select><button>Enviar</button></form></body></html>'); CUERPO=$(cat target/e2e/cuerpo.json)
  esperar "Rosa sube la página (paso 1)" 200 .pasos.actual 2
  pedir_como "$ROSA" POST "$C/landing/revision"; esperar "revisada; la medición ya está (Pixel y prefijo): toca el paso 4" 200 .pasos.actual 4
  curl -fsS "$API/l/$CODIGO/montaje.js" -o target/e2e/montaje.js
  node scripts/e2e/montaje.mjs target/e2e/montaje.js
  # El generador sustituye el HTML en edición. El registro que sigue usa la versión generada.
  local PONENTE TRABAJO CLAVE
  pedir_como "$ROSA" POST "$E/marcas/$MARCA_C/recursos" '{"tipo":"ponente","nombre":"Ana","texto":"Docente del taller","tiene_permiso":true}'
  esperar "Rosa registra una ponente autorizada" 201 .tiene_permiso true
  PONENTE=$(jq -r .id <<<"$CUERPO")
  probar_editor_local
  CLAVE=$(cat /proc/sys/kernel/random/uuid)
  pedir_como "$COORDINACION" POST "$C/generaciones" "$(jq -nc --arg p "$PONENTE" --arg k "$CLAVE" '{ponentes:[$p],clave:$k}')"
  esperar "Coordinación solicita el diseño en local" 202
  TRABAJO=$(jq -r .id <<<"$CUERPO")
  for _ in $(seq 1 60); do
    pedir_como "$COORDINACION" GET "$C/generaciones/$TRABAJO"
    case $(jq -r .estado <<<"$CUERPO") in terminado|fallido|cancelado) break;; esac
    sleep 0.2
  done
  esperar "la revisión del generador deja la propuesta lista" 200 .etapa listo
  pedir_como "$ROSA" POST "$C/pasos/enlace"; esperar "paso 4: el link del CRM" 200 .pasos.actual 5
  pedir_como "$ROSA" POST "$C/pasos/aprobar"; esperar "paso 5: aprobada" 200 .pasos.etiqueta "Aprobada · falta comprobar"
  probar_pixel_meta
  local NO_EXISTE BORRADOR
  BORRADOR=$(curl -s -w ' %{http_code}' "$API/l/$CODIGO/"); NO_EXISTE=$(curl -s -w ' %{http_code}' "$API/l/zzzzzzzz/")
  comprobar "en borrador /l/<código>/ responde el mismo 404 que un código que no existe" "$NO_EXISTE" "$BORRADOR"
  pedir_como "$ROSA" POST "$C/prueba"; esperar "el enlace para probar, con su marca de 24 horas" 200
  MARCA_P=$(jq -r .marca_prueba <<<"$CUERPO")
  comprobar "con la marca de prueba la página se abre antes de publicar" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$API/l/$CODIGO/?prueba=$MARCA_P")"
  pedir_como "$ROSA" POST "$C/comprobaciones/abrio"; esperar "comprobación 1: el CRM abrió su link" 200 .pasos.comprobaciones.abrio true
  pedir_como "$ROSA" POST "$C/comprobaciones/meta"; esperar "comprobación 2: «Ya lo vi en Meta»" 200 .pasos.comprobaciones.meta true
  R=$(cat /proc/sys/kernel/random/uuid)
  pedir_como "" POST "/l/$CODIGO/registro" "{\"registro_id\":\"$R\",\"paso\":1,\"completo\":false,\"respuestas\":{\"$P_NOMBRE\":\"Prueba\",\"$P_WHATSAPP\":\"999999999\"},\"consentimiento_version\":\"v1\",\"acepta_privacidad\":true,\"marca_prueba\":\"$MARCA_P\"}"
  esperar "la prueba parcial también recibe 202" 202 .estado recibido
  pedir_como "" POST "/l/$CODIGO/registro" "{\"registro_id\":\"$R\",\"paso\":2,\"completo\":true,\"respuestas\":{\"$P_NOMBRE\":\"Prueba\",\"$P_WHATSAPP\":\"999999999\",\"$P_VIENES\":\"Sí\"},\"consentimiento_version\":\"v1\",\"acepta_privacidad\":true,\"marca_prueba\":\"$MARCA_P\"}"
  esperar "comprobación 3: la inscripción de prueba responde como una de verdad" 202 .estado recibido
  comprobar "la inscripción de prueba no llegó a seguimiento" 0 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM seguimiento.leads WHERE id_externo = '$R';")"
  pedir_como "$ROSA" GET "$C/pasos"; esperar "con las tres comprobaciones la landing queda Publicada" 200 .etiqueta Publicada
  pedir_como "$ROSA" POST "$C/publicar"; esperar "Rosa publica la campaña" 200 .estado publicada
  comprobar "/l/<código>/ sirve la página aprobada" 200 "$(curl -s -o /dev/null -w '%{http_code}' "$API/l/$CODIGO/")"
  curl -fsS "$API/l/$CODIGO/registro/" -o target/e2e/registro.html
  comprobar "el formulario publicado exige consentimiento" si "$(grep -q 'name="acepta_privacidad" required' target/e2e/registro.html && echo si || echo no)"
  comprobar "las fuentes del diseño no se publican" 404 "$(curl -s -o /dev/null -w '%{http_code}' "$API/l/$CODIGO/_fuentes/informe.json")"
  # Aceptación: 024-A31. Se ejecuta el guion servido con un Pixel falso, sin tráfico a Meta.
  curl -fsS "$API/l/$CODIGO/medicion.js" -o target/e2e/medicion.js
  node scripts/e2e/medicion.mjs target/e2e/medicion.js

  R=$(cat /proc/sys/kernel/random/uuid)
  registro_c "$CODIGO" "$R" false 987650001 false; esperar "sin la casilla: 422 y nada se guarda" 422 .error.campo acepta_privacidad
  comprobar "sin la casilla no hay lead" 0 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM seguimiento.leads WHERE id_externo = '$R';")"
  registro_c "$CODIGO" "$R" false 987650001; esperar "el registro parcial se recibe" 202 .estado recibido
  comprobar "el parcial es un lead incompleto en seguimiento" "f" "$(sql_empresa "$LOG" <<<"SELECT completado_en IS NOT NULL FROM seguimiento.leads WHERE id_externo = '$R';")"
  comprobar "la prueba y el parcial no envían conversiones" 0 "$(informe_meta ".eventos | length")"
  registro_c "$CODIGO" "$R" true 987650001; esperar "el completo con el mismo registro_id se recibe" 202 .estado recibido
  comprobar "completa el mismo lead, con su campaña" "1 t t" "$(sql_empresa "$LOG" <<<"SELECT count(*), bool_and(completado_en IS NOT NULL), bool_and(campana_id = '${C##*/}') FROM seguimiento.leads WHERE id_externo = '$R';" | tr '|' ' ')"
  registro_c "$CODIGO" "$R" true 987650001; esperar "el completo repetido responde igual" 202 .estado recibido
  LEAD=$(sql_empresa "$LOG" <<<"SELECT id FROM seguimiento.leads WHERE id_externo = '$R';")
  probar_conversiones_meta
  comprobar "la IP del consentimiento viene de la conexión local" t "$(sql_empresa "$LOG" <<<"SELECT bool_and(c.ip IS NOT NULL AND host(c.ip) = '127.0.0.1') FROM contactos.consentimientos c JOIN seguimiento.leads l ON l.contacto_id = c.contacto_id WHERE l.id = '$LEAD' AND c.version_texto = 'v1';")"
  comprobar "repetido no duplica el lead" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM seguimiento.leads WHERE id_externo = '$R';")"
  comprobar "una sola pareja de filas para la Conversions API" "meta_lead meta_registro_completo" \
    "$(sql_empresa "$LOG" <<<"SELECT string_agg(tipo, ' ' ORDER BY tipo) FROM webhooks.eventos_salida WHERE entidad_id = '$LEAD';")"
  comprobar "una sola confirmación por WhatsApp en cola" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM conversaciones.mensajes WHERE clave_sistema = 'confirmacion:$LEAD';")"
  comprobar "la fila de recuperación quedó cerrada y sin el teléfono" "t f" \
    "$(sql_empresa "$LOG" <<<"SELECT enviado_en IS NOT NULL, contenido::text LIKE '%987650001%' FROM webhooks.eventos_salida WHERE tipo = 'registro_completo' AND entidad_id = '$R';" | tr '|' ' ')"
  registro_c "$CODIGO" "$R" true 912340000; esperar "otro teléfono con el mismo registro_id: 409 registro_nuevo" 409 .error.codigo registro_nuevo
  pedir_como "" POST "/l/zzzzzzzz/registro" "{\"registro_id\":\"$R\",\"paso\":1,\"completo\":false,\"respuestas\":{},\"consentimiento_version\":\"v1\",\"acepta_privacidad\":true}"
  esperar "un código que no existe: el mismo 404" 404 .error.codigo no_existe
  pedir_como "" GET "$C"; esperar "sin sesión, 401" 401
  probar_dominio_local
  pedir_como "$ROSA" POST "$C/terminar"; esperar "Rosa termina la campaña" 200 .estado terminada
  comprobar "terminada, /l/<código>/ ya no se sirve" 404 "$(curl -s -o /dev/null -w '%{http_code}' "$API/l/$CODIGO/")"
}
