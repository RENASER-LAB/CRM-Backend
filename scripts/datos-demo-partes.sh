# Datos de cada parte del CRM para la demo LOCAL. No se corre solo: scripts/datos-demo.sh lo carga con `source` y llama a
# `cargar_partes`. Usa lo que define ese script: `api` (pide como la plataforma), $API, $REALM, $EMP, $ESCUELA, $CONSULTING y $LINEA; y $STUDIOS_ENTRADA, la carpeta de
# entrada de Studios que arma scripts/demo.sh. Todo se crea como Rosa (Administradora), por la API real; solo las conexiones con
# servicios externos van por SQL, porque la API no las crea. Se puede repetir: lo que ya existe queda como está.

# token USUARIO → el token de una persona de prueba, con su segundo factor. Vacío si no pudo entrar.
token() {
  curl -s -d grant_type=password -d client_id=crm-pruebas -d "username=$1" -d password=solo-pruebas \
    -d "totp=$(scripts/codigo-otp.sh)" "$REALM/protocol/openid-connect/token" | jq -r '.access_token // empty'
}

# rosa MÉTODO RUTA [CUERPO] → pide como Rosa a la empresa de la demo; deja el estado en $EST y el cuerpo en $RES.
rosa() {
  local r
  r=$(curl -s -w '\n%{http_code}' -X "$1" "$API/v1/empresas/$EMP$2" -H "authorization: Bearer $ROSA" \
    -H "x-request-id: ${PEDIDO:-demo-$RANDOM$RANDOM}" -H 'content-type: application/json' ${3:+-d "$3"})
  EST=${r##*$'\n'}; RES=${r%$'\n'*}
}

# campo FILTRO → un dato de la última respuesta, o vacío.
campo() { jq -r "$1 // empty" <<<"$RES" 2>/dev/null || true; }

# contar FILTRO → un número de la última respuesta; 0 si no trae lo que se busca (un 403 o un 503 no tumban la demo).
contar() { jq -r "$1" <<<"$RES" 2>/dev/null || echo 0; }

# fallo QUÉ → avisa qué no se pudo cargar, con lo que respondió la API, y marca la parte como incompleta. Las demás siguen.
fallo() { MAL=1; echo "  ✘ $1: estado $EST · $(jq -r '.error.mensaje // empty' <<<"$RES" 2>/dev/null | cut -c1-160)" >&2; }

# sql_demo → corre como crm_app, con la empresa fijada, el SQL de la entrada estándar. Solo contra la base de deploy/local.
sql_demo() {
  { printf "SET app.empresa_id = '%s';\n" "$EMP"; cat; } | docker compose -f deploy/local/compose.yaml exec -T \
    -e PGPASSWORD=solo-desarrollo bd psql -h 127.0.0.1 -U crm_app -d crm -X -q -t -A -v ON_ERROR_STOP=1 "$@"
}

# fallo_sql QUÉ → como `fallo`, para lo que va por SQL: el detalle ya lo escribió psql.
fallo_sql() { MAL=1; echo "  ✘ $1: la base no aceptó el cambio" >&2; }

# parte NOMBRE FUNCIÓN → carga una parte y dice cómo quedó: ✔ con lo que la función dejó en $RESUMEN, o ✘ si algo falló en el camino.
# Suma las incompletas en $INCOMPLETAS.
parte() {
  MAL=0 RESUMEN=""
  "$2" || MAL=1
  if [[ $MAL -eq 0 ]]; then echo "  ✔ $1: $RESUMEN"; else echo "  ✘ $1: quedó incompleta" >&2; INCOMPLETAS=$((INCOMPLETAS+1)); fi
}

# conectar_ia → la cuenta de ChatGPT y la clave de OpenAI de mentira (las dos las atiende el simulador), sus rutas y los topes por red.
conectar_ia() {
  sql_demo >/dev/null <<SQL || { fallo_sql "las conexiones de IA"; return 0; }
INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, cuenta, secreto_ref, estado, vinculada_en)
SELECT '$EMP', v.nombre, 'openai', v.metodo, 'cuenta-demo', v.ref, 'activa', now()
  FROM (VALUES ('ChatGPT (simulado)', 'siwc', 'demo-chatgpt'), ('OpenAI con clave (simulado)', 'clave_api', 'demo-openai')) AS v (nombre, metodo, ref)
 WHERE NOT EXISTS (SELECT 1 FROM ia.conexiones_ia c WHERE c.secreto_ref = v.ref);
INSERT INTO ia.ia_rutas (empresa_id, tarea, marca_id, orden, conexion_id, proveedor, metodo, modelo)
SELECT c.empresa_id, t.tarea, NULL, 1, c.id, c.proveedor, c.metodo, t.modelo
  FROM ia.conexiones_ia c
  JOIN (VALUES ('demo-chatgpt', 'texto', 'gpt-6.2-sol'), ('demo-chatgpt', 'analisis', 'gpt-6.2-sol'), ('demo-chatgpt', 'imagen', 'gpt-image-2'),
               ('demo-openai', 'embeddings', 'text-embedding-3-small')) AS t (ref, tarea, modelo) ON t.ref = c.secreto_ref
 WHERE NOT EXISTS (SELECT 1 FROM ia.ia_rutas r WHERE r.tarea = t.tarea AND r.marca_id IS NULL);
SQL
  sql_demo -v empresa_id="$EMP" -f - <specs/012-agente-publicaciones/datos/topes-renaser.sql >/dev/null || fallo_sql "los topes de cada red"
  RESUMEN="texto, imágenes y vectores, con los topes de cada red"
}

# cargar_documentos → dos textos para la IA, visibles para quienes piden publicaciones; espera a que tengan sus vectores.
cargar_documentos() {
  local roles n i listos=0
  rosa GET /roles
  [[ $EST == 200 ]] || { fallo "los roles"; return 0; }
  roles=$(jq -c '[.[] | select(.nombre | IN("Administrador", "Gerencia", "Coordinación de marketing", "Marketing")) | .id]' <<<"$RES")
  for n in 1 2; do
    rosa POST /documentos "$(jq -nc --argjson r "$roles" --arg n "$n" '{titulo: ("Cómo cobrar lo que vale tu trabajo, parte " + $n),
      origen: ("demo:precios-" + $n), tema: "precios", roles: $r,
      texto: ("Un precio claro se construye con el valor que entregas al cliente y no con las horas que trabajas. Parte " + $n + ".")}')"
    [[ $EST == 20[02] ]] || { fallo "documentos de la IA"; return 0; }
  done
  for i in $(seq 1 40); do
    rosa GET '/documentos?limite=50'; listos=$(contar '[.datos[] | select(.estado == "listo")] | length')
    [[ $listos -ge 2 ]] && break; sleep 0.5
  done
  [[ $listos -ge 2 ]] || fallo "los vectores de los documentos"
  RESUMEN="$listos listos"
}

# cargar_publicaciones → una cuenta por red y tres pedidos al agente, que quedan por aprobar.
cargar_publicaciones() {
  local red tema='Cómo fijar tu precio de consultoría' i n=0
  for red in instagram facebook tiktok; do
    rosa POST /canales "{\"plataforma\":\"$red\",\"nombre\":\"Escuela en $red\",\"id_externo\":\"demo-$red\",\"marca_id\":\"$ESCUELA\"}"
    [[ $EST == 201 || $EST == 409 ]] || fallo "la cuenta de $red"
  done
  PEDIDO=demo-carrusel rosa POST /publicaciones/pedidos "{\"marca\":\"$ESCUELA\",\"formato\":\"carrusel\",\"tema\":\"$tema\",\"laminas\":4}"
  [[ $EST == 202 ]] || fallo "el carrusel del agente"
  PEDIDO=demo-imagen rosa POST /publicaciones/pedidos "{\"marca\":\"$ESCUELA\",\"formato\":\"imagen\",\"tema\":\"Tu precio dice quién eres\"}"
  [[ $EST == 202 ]] || fallo "la imagen del agente"
  PEDIDO=demo-flyer rosa POST /publicaciones/pedidos "{\"marca\":\"$ESCUELA\",\"formato\":\"flyer\",\"evento\":{\"titulo\":\"Taller de precios\",\"fecha\":\"20 de enero\",\"hora\":\"7 pm\",\"lugar\":\"Lima\",\"precio\":\"S/ 280\",\"inscripcion\":\"renaser.pe/taller\",\"tipo\":\"taller\"}}"
  [[ $EST == 202 ]] || fallo "el flyer del agente"
  for i in $(seq 1 60); do
    rosa GET '/publicaciones?limite=50'; n=$(contar '[.datos[] | select(.estado != "borrador")] | length'); [[ $n -ge 3 ]] && break; sleep 1
  done
  [[ $n -ge 3 ]] || fallo "las piezas del agente"
  RESUMEN="tres cuentas de redes y $n piezas del agente"
}

# cargar_ventas → los datos de cobro de la Escuela, un taller con dos inscritos, una captura por revisar y un enlace de pago.
cargar_ventas() {
  local fecha evento contactos lucia marco captura pedido otro i
  rosa PUT "/marcas/$ESCUELA/cobros" '{"yape":{"celular":"900000009","titular":"Escuela Renaser"},"cuentas":[{"banco":"BCP","moneda":"PEN","numero":"191-0000000-0-09","titular":"Escuela Renaser"}],"medios":["yape","transferencia"],"version":null}'
  [[ $EST == 200 || $EST == 409 ]] || fallo "los datos de cobro"
  rosa GET /eventos
  [[ $EST == 200 ]] || { fallo "los eventos"; return 0; }
  if grep -q '"Taller de precios"' <<<"$RES"; then RESUMEN="el taller ya estaba"; return 0; fi
  rosa POST /eventos "{\"marca_id\":\"$ESCUELA\",\"nombre\":\"Taller de precios\",\"precio_centimos\":28000,\"moneda\":\"PEN\",\"porcentaje_separacion\":50,\"fecha\":{\"inicia_en\":\"$(date -u -d '+30 days' +%Y-%m-%dT15:00:00Z)\",\"modalidad\":\"presencial\",\"lugar\":\"Lima\",\"cupos\":20}}"
  [[ $EST == 201 ]] || { fallo "el taller"; return 0; }
  evento=$(campo .producto_id); fecha=$(campo '.fechas[0].id')
  rosa GET '/contactos?limite=100'; contactos=$RES
  lucia=$(jq -r '[.datos[] | select(.nombre == "Lucía Paredes") | .id][0] // empty' <<<"$contactos")
  marco=$(jq -r '[.datos[] | select(.nombre == "Marco Ríos") | .id][0] // empty' <<<"$contactos")
  for i in "$lucia" "$marco"; do
    rosa POST /inscripciones "{\"fecha_id\":\"$fecha\",\"contacto_id\":\"$i\",\"acompanantes\":0}"; [[ $EST == 201 ]] || fallo "una inscripción"
  done
  rosa GET "/eventos/$evento/inscripciones"
  pedido=$(jq -r --arg c "$lucia" '[.inscripciones[] | select(.contacto.id == $c) | .pedido_id][0] // empty' <<<"$RES")
  otro=$(jq -r --arg c "$marco" '[.inscripciones[] | select(.contacto.id == $c) | .pedido_id][0] // empty' <<<"$RES")
  command -v ffmpeg >/dev/null || { fallo "la captura (falta ffmpeg)"; return 0; }
  captura=$(mktemp --suffix=.png)
  ffmpeg -v error -y -f lavfi -i color=c=0x742284:s=540x960 -frames:v 1 "$captura"
  EST=$(curl -s -o /dev/null -w '%{http_code}' -X POST "$API/v1/empresas/$EMP/pedidos/$pedido/pagos?via=yape&monto_centimos=14000&operacion=DEMO-1" \
    -H "authorization: Bearer $ROSA" -H 'content-type: image/png' --data-binary "@$captura"); RES='{}'; rm -f "$captura"
  [[ $EST == 201 ]] || fallo "la captura por revisar"
  rosa POST "/pedidos/$otro/enlaces" '{"tipo":"total","enviado":true}'; [[ $EST == 201 ]] || fallo "el enlace de pago"
  RESUMEN="Taller de precios, Lucía con una captura por revisar y Marco con su enlace: $(campo .url)"
}

# cargar_campana → el Pixel, la cuenta de anuncios conectada al Meta simulado (que solo acepta la referencia «meta_b3_local»), la plantilla de confirmación, una ponente y una campaña
# en borrador con su cuestionario, lista para generar la landing.
cargar_campana() {
  local producto pixel cuenta plantilla campana
  rosa GET '/campanas?limite=50'
  [[ $EST == 200 ]] || { fallo "las campañas"; return 0; }
  if grep -q '"Taller de precios"' <<<"$RES"; then RESUMEN="ya estaba"; return 0; fi
  rosa GET /eventos; [[ $EST == 200 ]] || { fallo "el producto de la campaña"; return 0; }
  producto=$(jq -r '[(if type == "array" then . else (.datos // .eventos) end)[] | select(.nombre == "Taller de precios") | .producto_id][0] // empty' <<<"$RES")
  # Si una corrida anterior se quedó a medias, la cuenta ya existe: se usa esa.
  rosa GET /anuncios/cuentas; cuenta=$(campo '[.datos[] | select(.nombre == "Cuenta de la demo") | .id][0]')
  if [[ -z $cuenta ]]; then
    rosa POST "/marcas/$ESCUELA/recursos" '{"tipo":"pixel_meta","nombre":"pixel","texto":"100000000000001","detalle":"Pixel de la demo"}'; pixel=$(campo .id)
    rosa POST /anuncios/cuentas "{\"plataforma\":\"meta\",\"nombre\":\"Cuenta de la demo\",\"id_externo\":\"act_100000000000001\",\"pixel_recurso_id\":\"$pixel\"}"
    [[ $EST == 201 ]] || { fallo "la cuenta de anuncios"; return 0; }
    cuenta=$(campo .id)
  fi
  sql_demo >/dev/null <<SQL || { fallo_sql "la conexión de Meta"; return 0; }
WITH nueva AS (
  INSERT INTO integraciones.integraciones (empresa_id, proveedor, tipo_token, id_externo, secreto_ref, conectada_por, estado, conectada_en)
  SELECT m.empresa_id, 'meta', 'usuario', '1234567', 'meta_b3_local', m.id, 'activa', now()
    FROM usuarios.membresias m JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
   WHERE r.nombre = 'Administrador'
     AND NOT EXISTS (SELECT 1 FROM integraciones.integraciones i WHERE i.proveedor = 'meta' AND i.id_externo = '1234567')
   LIMIT 1 RETURNING id)
UPDATE anuncios.cuentas_anuncios SET integracion_id = nueva.id FROM nueva WHERE cuentas_anuncios.id = '$cuenta';
SQL
  rosa POST /canales "{\"plataforma\":\"facebook\",\"nombre\":\"Página de la Escuela\",\"id_externo\":\"1234567\",\"marca_id\":\"$ESCUELA\"}"; [[ $EST == 201 || $EST == 409 ]] || fallo "la página de Facebook"
  rosa POST /plantillas "{\"linea_id\":\"$LINEA\",\"nombre\":\"confirmacion\",\"idioma\":\"es\",\"categoria\":\"utilidad\",\"cuerpo\":\"Hola {{1}}, ya estás registrada\"}"; [[ $EST == 201 || $EST == 409 ]] || fallo "la plantilla de confirmación"
  plantilla=$(campo .id); 
  # Aprobarla es de la plataforma (en la vida real lo dice Meta), no del Administrador. En una corrida repetida puede estar ya aprobada.
  [[ -n $plantilla ]] || { rosa GET /plantillas; plantilla=$(campo '[.[] | select(.nombre == "confirmacion" and .estado_meta != "aprobada") | .id][0]'); }
  if [[ -n $plantilla ]]; then
    EST=$(api -o /dev/null -w '%{http_code}' -X PATCH "$API/v1/empresas/$EMP/plantillas/$plantilla" -d '{"version":1,"estado_meta":"aprobada"}'); RES='{}'
    [[ $EST == 200 ]] || fallo "aprobar la plantilla"
  fi
  rosa POST "/marcas/$ESCUELA/recursos" '{"tipo":"ponente","nombre":"Ana","texto":"Docente del taller","tiene_permiso":true}'; [[ $EST == 201 || $EST == 409 ]] || fallo "la ponente"
  rosa POST /campanas "{\"producto_id\":\"$producto\",\"cuenta_anuncios_id\":\"$cuenta\",\"nombre\":\"Taller de precios\",\"frase\":\"Hola, quiero el taller\",\"plantilla_confirmacion\":\"confirmacion\"}"
  [[ $EST == 201 ]] || { fallo "la campaña"; return 0; }
  campana=$(campo .id)
  rosa PUT "/campanas/$campana/landing" '{"version":1,"titular":"Taller de precios","descripcion":"Aprende a cobrar lo que vale tu trabajo","registro":"cuestionario","prefijo_eventos":"Taller","etapas":[{"nombre":"Entro","disparador":"entro"}],"filtro":true,"consentimiento":{"version":"v1","texto":"Acepto que me escriban por WhatsApp.","cubre":[{"finalidad":"promociones","canal":"whatsapp"}]},"preguntas":[{"paso":1,"orden":1,"etiqueta":"Nombre","tipo":"nombre"},{"paso":1,"orden":2,"etiqueta":"WhatsApp","tipo":"whatsapp"},{"paso":2,"orden":3,"etiqueta":"¿Vienes?","tipo":"opcion_unica","opciones":[{"texto":"Sí","puntos":1},{"texto":"No","descalifica":true}]}]}'
  [[ $EST == 200 ]] || { fallo "la landing de la campaña"; return 0; }
  RESUMEN="Taller de precios en borrador, lista para generar su landing"
}

# cargar_studios → un video de prueba de 75 s (alcanza para pedir hasta 60) en la carpeta de entrada de la empresa, ya registrado.
cargar_studios() {
  local video="${STUDIOS_ENTRADA:-}/$EMP/taller.mp4"
  [[ -n ${STUDIOS_ENTRADA:-} ]] || { RESUMEN="sin carpeta de entrada (la arma scripts/demo.sh)"; return 0; }
  command -v ffmpeg >/dev/null || { fallo "el video de prueba (falta ffmpeg)"; return 0; }
  mkdir -p "${video%/*}"
  [[ -s $video ]] || ffmpeg -v error -y -f lavfi -i testsrc=duration=75:size=640x360:rate=25 -f lavfi -i sine=frequency=440:duration=75 \
    -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest "$video"
  rosa POST /studios/materiales "{\"marca_id\":\"$ESCUELA\",\"ruta\":\"taller.mp4\",\"con_permiso_uso\":true}"
  [[ $EST == 20[01] ]] || fallo "el material de Studios"
  RESUMEN="un material de 75 s registrado, listo para pedir un video"
}

# cargar_partes → todo lo anterior, en orden: las campañas usan el taller de las ventas. Sale en 1 si alguna parte quedó incompleta.
cargar_partes() {
  INCOMPLETAS=0
  ROSA=$(token rosa)
  [[ -n $ROSA ]] || { echo "  ✘ no se pudo entrar como rosa (¿se usó ya este código? reintenta en 30 s)" >&2; return 1; }
  parte "IA simulada" conectar_ia
  parte documentos cargar_documentos
  parte publicaciones cargar_publicaciones
  parte ventas cargar_ventas
  parte campañas cargar_campana
  parte Studios cargar_studios
  [[ $INCOMPLETAS -eq 0 ]]
}
