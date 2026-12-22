# E2E de Studios (spec 041). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a `probar_studios` (con el servicio ya
# arrancado, encendido el trabajador de Studios y el agente de publicaciones ya probado). Usa lo que define e2e.sh y agente.sh: $API,
# $LOG (la empresa con Rosa, Administradora, y Juan, que para entonces ya pasó a Atención al cliente, sin permisos de Studios), $AJENA (otra empresa), $MARCA_A, $ROSA2, $JUAN2, $FALSO_TEXTO,
# `esperar`, `comprobar`, `pedir_como`, `pedir_id` y `sql_empresa`; y lo que arma e2e.sh para Studios: $STUDIOS_ENTRADA.
#
# Qué prueba, contra el servicio real, FFmpeg real, un Whisper de mentira (un script que escribe cuatro palabras) y la IA simulada
# de los servicios falsos (que devuelve un plan de dos cortes):
#   - registrar un material de la carpeta de entrada (y que repetirlo devuelve el mismo; rutas que salen de la carpeta, 422);
#   - pedir una producción (202), repetir el pedido con el mismo x-request-id (la misma producción) y esperar su revisión;
#   - descargar el MP4 y comprobarlo con ffprobe (1080x1920, con audio, unos 30 s);
#   - devolver con una nota (vuelve a la cola y a revisión) y aprobar (queda lista);
#   - 403 para Atención al cliente (Juan, que agente.sh ya pasó a ese rol), 404 para otra empresa y 401 sin token, y la auditoría.

# esperar_estado_de_produccion ID ESTADO SEGUNDOS → espera, con tope de tiempo, a que la producción llegue a ESTADO. Sale en 1 si
# se acaba el tiempo o si la producción quedó fallida (no tiene sentido seguir esperando).
esperar_estado_de_produccion() {
  local i
  for ((i = 0; i < $3; i++)); do
    pedir_como "$ROSA2" GET "/v1/empresas/$LOG/studios/producciones/$1"
    [[ $(jq -r .estado <<<"$CUERPO") == "$2" ]] && return 0
    [[ $(jq -r .estado <<<"$CUERPO") == fallida ]] && { echo "  (fallida: $(jq -r .motivo_fallo <<<"$CUERPO"))"; return 1; }
    sleep 1
  done
  return 1
}

probar_studios() {
  echo "Studios: producciones de video"
  local base="/v1/empresas/$LOG/studios" video="$STUDIOS_ENTRADA/$LOG/curso.mp4" id version
  # Un video de 40 s con imagen y audio, hecho con FFmpeg, en la carpeta de entrada DE LA EMPRESA (`<entrada>/<empresa>/`).
  mkdir -p "$STUDIOS_ENTRADA/$LOG"
  ffmpeg -v error -y -f lavfi -i testsrc=duration=40:size=640x360:rate=25 -f lavfi -i sine=frequency=440:duration=40 \
    -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest "$video"
  comprobar "FFmpeg genera el video de prueba" true "$([[ -s $video ]] && echo true || echo false)"
  # Aceptación: 041-R4
  pedir_como "$ROSA2" POST "$base/materiales" "{\"marca_id\":\"$MARCA_A\",\"ruta\":\"curso.mp4\",\"con_permiso_uso\":true}"
  esperar "el Administrador registra el material de la carpeta de entrada (201)" 201 .nuevo true
  MATERIAL=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ROSA2" POST "$base/materiales" "{\"marca_id\":\"$MARCA_A\",\"ruta\":\"curso.mp4\",\"con_permiso_uso\":true}"
  esperar "el mismo archivo no se registra dos veces" 200 .id "$MATERIAL"
  # Seguridad: una ruta que sale de la carpeta no entra.
  for mala in '../etc/passwd' '/etc/passwd' 'no-existe.mp4'; do
    pedir_como "$ROSA2" POST "$base/materiales" "{\"marca_id\":\"$MARCA_A\",\"ruta\":\"$mala\",\"con_permiso_uso\":true}"
    esperar "la ruta «$mala» se rechaza" 422
  done
  pedir_como "$JUAN2" POST "$base/materiales" "{\"marca_id\":\"$MARCA_A\",\"ruta\":\"curso.mp4\",\"con_permiso_uso\":true}"
  esperar "Atención al cliente no registra material (403)" 403 .error.codigo sin_permiso
  # Aceptación: 041-R1
  local cuerpo="{\"marca_id\":\"$MARCA_A\",\"modo\":\"reels\",\"formato\":\"vertical\",\"orden\":\"Un reel de bienvenida\",\"duracion_ms\":30000,\"material_ids\":[\"$MATERIAL\"]}"
  pedir_id "$ROSA2" e2e-studios-1 "$base/producciones" "$cuerpo"
  esperar "el Administrador pide una producción (202)" 202 .estado pendiente; id=$(jq -r .id <<<"$CUERPO")
  pedir_id "$ROSA2" e2e-studios-1 "$base/producciones" "$cuerpo"
  esperar "repetir el pedido con el mismo x-request-id devuelve la misma producción" 202 .id "$id"
  comprobar "una sola producción en la base" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM studios.producciones WHERE clave = 'e2e-studios-1';")"
  pedir_id "$JUAN2" e2e-studios-403 "$base/producciones" "$cuerpo"
  esperar "Atención al cliente no pide producciones (403)" 403 .error.codigo sin_permiso
  # Aceptación: 041-R3
  if esperar_estado_de_produccion "$id" revision 120; then echo "  ✔ la producción llega a revisión"; else echo "  ✘ la producción no llegó a revisión"; FALLAS=$((FALLAS+1)); fi
  pedir_como "$JUAN2" GET "$base/producciones/$id"; esperar "Atención al cliente no ve producciones (403)" 403 .error.codigo sin_permiso
  pedir_como "$ROSA2" GET "$base/producciones/$id"
  esperar "el Administrador ve la producción en revisión, con video y su skill" 200 '"\(.estado) \(.tiene_video) \(.skill) \(.skill_version != null)"' "revision true reels true"
  # Aceptación: 041-R8
  curl -s -o target/e2e/studios.mp4 -D target/e2e/studios.cabeceras -H "authorization: Bearer $ROSA2" "$API$base/producciones/$id/video"
  comprobar "el video se descarga como video/mp4" true "$(grep -qi '^content-type: video/mp4' target/e2e/studios.cabeceras && echo true || echo false)"
  local sonda
  sonda=$(ffprobe -v error -show_entries stream=codec_type,width,height -show_entries format=duration -of json target/e2e/studios.mp4)
  comprobar "el MP4 mide 1080x1920" "1080x1920" "$(jq -r '[.streams[] | select(.codec_type=="video")][0] | "\(.width)x\(.height)"' <<<"$sonda")"
  comprobar "el MP4 trae pista de audio" 1 "$(jq '[.streams[] | select(.codec_type=="audio")] | length' <<<"$sonda")"
  comprobar "el MP4 dura unos 30 s (entre 26 y 34)" true "$(jq '.format.duration | tonumber | (. >= 26 and . <= 34)' <<<"$sonda")"
  pedir_como "$JUAN2" GET "$base/producciones/$id/video"; esperar "sin permiso de ver no hay video (403)" 403 .error.codigo sin_permiso
  # Aceptación: 041-R8 — los subtítulos van quemados en la imagen: el mismo plan sin ellos (orden con SIN-SUBTITULOS) da otro fotograma.
  local otro_id
  pedir_id "$ROSA2" e2e-studios-sin-subtitulos "$base/producciones" "${cuerpo/Un reel de bienvenida/Un reel SIN-SUBTITULOS}"
  esperar "el Administrador pide el mismo reel sin subtítulos (202)" 202 .estado pendiente; otro_id=$(jq -r .id <<<"$CUERPO")
  if esperar_estado_de_produccion "$otro_id" revision 120; then
    curl -s -o target/e2e/studios-sin.mp4 -H "authorization: Bearer $ROSA2" "$API$base/producciones/$otro_id/video"
    ffmpeg -v error -y -ss 1 -i target/e2e/studios.mp4 -frames:v 1 target/e2e/fotograma-con.png
    ffmpeg -v error -y -ss 1 -i target/e2e/studios-sin.mp4 -frames:v 1 target/e2e/fotograma-sin.png
    comprobar "el video con subtítulos se ve distinto al mismo plan sin ellos (fotograma a 1 s)" distintos \
      "$(cmp -s target/e2e/fotograma-con.png target/e2e/fotograma-sin.png && echo iguales || echo distintos)"
  else
    echo "  ✘ el reel sin subtítulos no llegó a revisión"; FALLAS=$((FALLAS+1))
  fi
  # Seguridad: sin token no hay video, y otra empresa no lo ve.
  pedir_como "" GET "$base/producciones/$id/video"; esperar "sin token es 401" 401
  pedir_como "$ROSA2" GET "/v1/empresas/$AJENA/studios/producciones/$id"; esperar "una empresa ajena es 404" 404
  pedir_como "$ROSA2" GET "/v1/empresas/$AJENA/studios/producciones/$id/video"; esperar "el video de una empresa ajena es 404" 404
  # Aceptación: 041-R10
  pedir_como "$ROSA2" GET "$base/producciones/$id"; version=$(jq -r .version <<<"$CUERPO")
  pedir_como "$JUAN2" POST "$base/producciones/$id/devolver" "{\"version\":$version,\"nota\":\"x\"}"; esperar "Atención al cliente no devuelve (403)" 403 .error.codigo sin_permiso
  pedir_como "$ROSA2" POST "$base/producciones/$id/devolver" "{\"version\":$version,\"nota\":\"Más corto y con mejor gancho\"}"
  esperar "el Administrador devuelve con una nota y vuelve a la cola" 200 .estado pendiente
  if esperar_estado_de_produccion "$id" revision 120; then echo "  ✔ devuelta, llega otra vez a revisión"; else echo "  ✘ la devolución no volvió a revisión"; FALLAS=$((FALLAS+1)); fi
  pedir_como "$ROSA2" GET "$base/producciones/$id"; version=$(jq -r .version <<<"$CUERPO")
  pedir_como "$ROSA2" POST "$base/producciones/$id/aprobar" "{\"version\":$((version - 1))}"
  esperar "aprobar con una versión vieja es 409" 409
  pedir_como "$ROSA2" POST "$base/producciones/$id/aprobar" "{\"version\":$version}"
  esperar "el Administrador aprueba (queda lista)" 200 .estado lista
  # Seguridad: una marca de la MISMA empresa que la persona no ve es 404 (spec 019). Juan pasa a Marketing con solo la marca B y
  # después vuelve a como estaba (Atención al cliente y sin marcas asignadas), porque lo que sigue en el E2E cuenta con eso.
  local marketing atencion juan_id juan_version
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/roles"
  marketing=$(jq -r '.[] | select(.nombre == "Marketing") | .id' <<<"$CUERPO"); atencion=$(jq -r '.[] | select(.nombre == "Atención al cliente") | .id' <<<"$CUERPO")
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan_id=$(jq -r '.datos[] | select(.correo == "juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  juan_version=$(jq -r '.datos[] | select(.correo == "juan@renaser.pe") | .version' <<<"$CUERPO")
  pedir_como "$ROSA2" PATCH "/v1/empresas/$LOG/usuarios/$juan_id" "{\"version\":$juan_version,\"rol_id\":\"$marketing\"}"
  esperar "Juan pasa a Marketing" 200 .rol.nombre Marketing
  pedir_como "$ROSA2" PUT "/v1/empresas/$LOG/usuarios/$juan_id/marcas" "{\"marcas\":[\"$MARCA_B\"]}"
  esperar "y solo ve la marca B" 200 '.marcas | join(" ")' "$MARCA_B"
  pedir_como "$JUAN2" GET "$base/producciones/$id"; esperar "una producción de la marca A que no ve es 404" 404
  pedir_como "$JUAN2" GET "$base/producciones/$id/video"; esperar "su video también es 404" 404
  pedir_como "$JUAN2" GET "$base/marcas/$MARCA_A/perfil"; esperar "el perfil de la marca A que no ve es 404" 404
  pedir_id "$JUAN2" e2e-studios-oculta "$base/producciones" "$cuerpo"; esperar "pedir para la marca A que no ve es 404" 404
  pedir_como "$JUAN2" GET "$base/marcas/$MARCA_B/perfil"; esperar "el perfil de la marca B que sí ve es 200" 200 .version 0
  pedir_como "$ROSA2" PUT "/v1/empresas/$LOG/usuarios/$juan_id/marcas" '{"marcas":[]}'; esperar "se le quitan las marcas asignadas" 200 '.marcas | length' 0
  # Dos cambios de marcas de Juan (asignar la B y quitarla) que scripts/e2e/marcas_por_persona.sh debe contar en la auditoría.
  ASIGNACIONES_DE_STUDIOS=2
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan_version=$(jq -r '.datos[] | select(.correo == "juan@renaser.pe") | .version' <<<"$CUERPO")
  pedir_como "$ROSA2" PATCH "/v1/empresas/$LOG/usuarios/$juan_id" "{\"version\":$juan_version,\"rol_id\":\"$atencion\"}"
  esperar "y Juan vuelve a Atención al cliente" 200 .rol.nombre "Atención al cliente"
  # Aceptación: 041-R14
  comprobar "pedir (dos), devolver y aprobar dejan auditoría" "2 1 1" "$(sql_empresa "$LOG" <<<"SELECT
    (SELECT count(*) FROM studios.auditoria WHERE accion = 'pedir_produccion') || ' ' ||
    (SELECT count(*) FROM studios.auditoria WHERE accion = 'devolver_produccion') || ' ' ||
    (SELECT count(*) FROM studios.auditoria WHERE accion = 'aprobar_produccion');")"
  # Aceptación: 013-R10 — la pantalla de Auditoría junta lo de todos los módulos (issue #132). Aquí ya hubo marcas, documentos, publicaciones y videos.
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/auditoria?limite=100"
  esperar "la Auditoría muestra marcas, documentos, publicaciones y videos" 200 \
    '[.datos[].entidad] | unique | map(select(IN("marca", "documento", "publicacion", "produccion"))) | join(",")' "documento,marca,produccion,publicacion"
  RESUMEN=$(curl -s "$FALSO_TEXTO/_resumen")
  comprobar "la IA simulada planeó tres veces (los dos pedidos y la devolución)" 3 "$(jq -r '.["texto.plan_video"] // 0' <<<"$RESUMEN")"
  comprobar "la nota de devolver llegó al agente simulado, una vez" 1 \
    "$(jq -r '.["texto.plan_video.correccion=Más corto y con mejor gancho"] // 0' <<<"$RESUMEN")"
  comprobar "la transcripción se hizo una sola vez" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM studios.transcripciones;")"
}
