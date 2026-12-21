#!/usr/bin/env bash
# Crea bd.sql en un PostgreSQL temporal (Docker, sin puertos abiertos) y comprueba que la base rechaza lo que debe.
# Sale con 0 solo si todo pasa. El contenedor se borra al terminar.
set -uo pipefail
cd "$(dirname "$0")"
IMAGEN=${IMAGEN:-pgvector/pgvector:0.8.7-pg17}
C=crm-bd-ensayo-$$
docker run -d --rm --name "$C" --memory 1g -e POSTGRES_PASSWORD=ensayo "$IMAGEN" >/dev/null || exit 1
trap 'docker stop "$C" >/dev/null 2>&1' EXIT
for _ in $(seq 1 60); do docker exec "$C" pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1 && break; sleep 1; done
P() { docker exec -i -e PGPASSWORD=ensayo "$C" psql -h 127.0.0.1 -U postgres -v ON_ERROR_STOP=1 -q -At "$@"; }
# PostgreSQL 17 no trae uuidv7(): en la prueba la reemplaza un identificador al azar.
echo "DO \$\$ BEGIN PERFORM uuidv7(); EXCEPTION WHEN undefined_function THEN CREATE FUNCTION uuidv7() RETURNS uuid LANGUAGE sql AS 'select gen_random_uuid()'; END \$\$;" | P
P < bd.sql || { echo "✘ bd.sql no se pudo crear"; exit 1; }
FALLAS=0
R() { # R si|no "descripción" "sql"
  local o s; o=$(echo "$3" | P 2>&1); s=$?
  if { [ "$1" = no ] && [ $s -ne 0 ]; } || { [ "$1" = si ] && [ $s -eq 0 ]; }; then [ "$1" = si ] && echo "  ✔ acepta: $2" || echo "  ✔ rechaza: $2"
  else echo "  ✘ $2 · $(echo "$o" | head -1)"; FALLAS=$((FALLAS+1)); fi; }
id() { printf "'%s-0000-0000-0000-%012d'" "$1" "$2"; }
A=$(id 00000000 10); B=$(id 00000000 11)
P <<SQL >/dev/null || { echo "✘ datos de ensayo"; exit 1; }
insert into empresas(id,nombre,slug,plan,estado,zona_horaria) values ($A,'A','a','x','activa','America/Lima'),($B,'B','b','x','activa','America/Lima');
insert into marcas(id,empresa_id,nombre,nombre_corto,color,estado) values ($(id 10000000 1),$A,'M1','m','c','activa'),($(id 10000000 2),$A,'M2','m','c','activa'),($(id 10000000 3),$B,'M3','m','c','activa');
insert into productos(id,empresa_id,marca_id,nombre,tipo,precio,moneda,estado) values ($(id 20000000 1),$A,$(id 10000000 1),'P','evento',10,'PEN','borrador');
insert into contactos(id,empresa_id,nombre,version,actualizado_en) values ($(id 30000000 1),$A,'Ana',1,now()),($(id 30000000 2),$A,'Luz',1,now()),($(id 30000000 3),$B,'Eva',1,now());
insert into leads(id,empresa_id,contacto_id,origen,recibido_en) values ($(id 40000000 1),$A,$(id 30000000 1),'landing',now());
insert into usuarios(id,email,nombre,estado) values ($(id 50000000 1),'a@example.invalid','a','activo');
insert into roles(id,empresa_id,nombre,es_sistema) values ($(id 50000000 2),$A,'r',false);
insert into membresias(id,empresa_id,usuario_id,rol_id,estado) values ($(id 50000000 3),$A,$(id 50000000 1),$(id 50000000 2),'activa');
insert into publicaciones(id,empresa_id,marca_id,autor_id,formato,origen,proporcion,titulo,texto,destino,estado) values ($(id 50000000 4),$A,$(id 10000000 1),$(id 50000000 3),'carrusel','ia','retrato','t','t','ninguno','borrador');
insert into publicacion_laminas(empresa_id,publicacion_id,orden) values ($A,$(id 50000000 4),1),($A,$(id 50000000 4),2);
insert into conexiones_ia(id,empresa_id,nombre,proveedor,metodo,estado) values ($(id 60000000 1),$A,'ChatGPT','openai','codex','activa'),($(id 60000000 2),$A,'DeepSeek','deepseek','clave_api','activa'),($(id 60000000 3),$A,'OpenAI clave','openai','clave_api','activa'),($(id 60000000 4),$B,'DeepSeek','deepseek','clave_api','activa');
insert into integraciones(id,empresa_id,proveedor,tipo_token,id_externo,secreto_ref,conectada_por,estado,conectada_en) values ($(id 70000000 1),$A,'meta','bisu','111','secreto/a/meta',$(id 50000000 3),'activa',now());
create role app login; grant select,insert,update,delete on all tables in schema public to app;
SQL
echo "Tablas: $(echo "select count(*) from pg_tables where schemaname='public'" | P) · relaciones: $(echo "select count(*) from pg_constraint where contype='f'" | P) · con candado: $(echo "select count(*) from pg_class where relforcerowsecurity" | P) · relaciones sin índice: $(echo "select count(*) from pg_constraint c where contype='f' and not exists (select 1 from pg_index i where i.indrelid=c.conrelid and (i.indkey::int2[])[0:cardinality(c.conkey)-1] @> c.conkey)" | P)"
echo "Empresas separadas"
R no "producto de A con la marca de B" "insert into productos(empresa_id,marca_id,nombre,tipo,precio,moneda,estado) values($A,$(id 10000000 3),'X','curso',1,'PEN','borrador')"
R si "sin empresa elegida no ve nada" "set role app; select 1/(1-count(*))::int from contactos"
R si "con la empresa A ve solo sus 2 contactos" "set role app; set app.empresa_id=$A; select 1/(count(*)-1)::int/(3-count(*))::int from contactos"
R no "desde A, escribir en B" "set role app; set app.empresa_id=$A; insert into contactos(empresa_id,nombre,version,actualizado_en) values($B,'X',1,now())"
echo "Datos coherentes"
R no "oportunidad con marca distinta a la del producto" "insert into oportunidades(empresa_id,contacto_id,marca_id,producto_id,etapa) values($A,$(id 30000000 1),$(id 10000000 2),$(id 20000000 1),'nuevo')"
R no "oportunidad de Luz con el lead de Ana" "insert into oportunidades(empresa_id,contacto_id,marca_id,lead_id,etapa) values($A,$(id 30000000 2),$(id 10000000 1),$(id 40000000 1),'nuevo')"
R si "oportunidad correcta" "insert into oportunidades(empresa_id,contacto_id,marca_id,producto_id,lead_id,etapa) values($A,$(id 30000000 1),$(id 10000000 1),$(id 20000000 1),$(id 40000000 1),'nuevo')"
R no "precio negativo" "insert into productos(empresa_id,marca_id,nombre,tipo,precio,moneda,estado) values($A,$(id 10000000 1),'X','curso',-1,'PEN','borrador')"
echo "Inteligencia artificial"
I="insert into ia_rutas(empresa_id,tarea,orden,conexion_id,proveedor,metodo,modelo) values"
R no "el chatbot ya no es una tarea, ni con DeepSeek y clave" "$I($A,'chatbot',1,$(id 60000000 2),'deepseek','clave_api','x')"
R si "texto de A con su DeepSeek" "$I($A,'texto',1,$(id 60000000 2),'deepseek','clave_api','x')"
R si "vectores de B con su DeepSeek" "$I($B,'embeddings',1,$(id 60000000 4),'deepseek','clave_api','x')"
R no "vectores con la suscripción" "$I($A,'embeddings',1,$(id 60000000 1),'openai','codex','x')"
R no "texto que dice DeepSeek con una conexión de OpenAI" "$I($A,'texto',2,$(id 60000000 3),'deepseek','clave_api','x')"
R si "imágenes con la suscripción" "$I($A,'imagen',1,$(id 60000000 1),'openai','codex','x')"
R no "dos rutas principales para imágenes" "$I($A,'imagen',1,$(id 60000000 3),'openai','clave_api','x')"
R no "B usando la suscripción de A" "$I($B,'imagen',1,$(id 60000000 1),'openai','codex','x')"
R no "DeepSeek con suscripción" "insert into conexiones_ia(empresa_id,nombre,proveedor,metodo,estado) values($A,'z','deepseek','codex','activa')"
T="insert into ia_trabajos(empresa_id,tarea,publicacion_id,lamina_orden,conexion_id,estado,entrada,intentos) values"
R si "trabajo en curso para la lámina 2" "$T($A,'imagen',$(id 50000000 4),2,$(id 60000000 1),'en_curso','{}',0)"
R no "otro trabajo a la vez en la misma cuenta" "$T($A,'imagen',$(id 50000000 4),1,$(id 60000000 1),'en_curso','{}',0)"
R no "trabajo para una lámina que no existe" "$T($A,'imagen',$(id 50000000 4),9,null,'en_cola','{}',0)"
echo "Redes"
R si "canal de A con la autorización de A" "insert into canales(empresa_id,plataforma,nombre,id_externo,estado,requiere_autorizacion,integracion_id) values($A,'instagram','@a','ig1','conectado',false,$(id 70000000 1))"
R no "canal de B con la autorización de A" "insert into canales(empresa_id,plataforma,nombre,id_externo,estado,requiere_autorizacion,integracion_id) values($B,'instagram','@b','ig2','conectado',false,$(id 70000000 1))"
R no "la misma cartera de Meta dos veces en A" "insert into integraciones(empresa_id,proveedor,tipo_token,id_externo,secreto_ref,conectada_por,estado,conectada_en) values($A,'meta','bisu','111','x',$(id 50000000 3),'activa',now())"
M3=$(id 50000000 3)
R si "el cobro directo de una marca, sin token" "insert into integraciones(empresa_id,proveedor,id_externo,marca_id,datos,medios,conectada_por,estado,conectada_en) values($A,'cobro_directo','m1',$(id 10000000 1),'{}','{yape}',$M3,'activa',now())"
R no "Meta sin su token" "insert into integraciones(empresa_id,proveedor,tipo_token,id_externo,conectada_por,estado,conectada_en) values($A,'meta','bisu','222',$M3,'activa',now())"
R no "cobro directo con un token" "insert into integraciones(empresa_id,proveedor,tipo_token,id_externo,secreto_ref,datos,medios,conectada_por,estado,conectada_en) values($A,'cobro_directo','bisu','x','s','{}','{yape}',$M3,'activa',now())"
R no "cobro directo con un medio desconocido" "insert into integraciones(empresa_id,proveedor,id_externo,datos,medios,conectada_por,estado,conectada_en) values($A,'cobro_directo','empresa','{}','{niubiz}',$M3,'activa',now())"
R no "Meta con datos de cobro" "insert into integraciones(empresa_id,proveedor,tipo_token,id_externo,secreto_ref,datos,medios,conectada_por,estado,conectada_en) values($A,'meta','bisu','333','s','{}','{yape}',$M3,'activa',now())"
R no "cobro directo de A con la marca de B" "insert into integraciones(empresa_id,proveedor,id_externo,marca_id,datos,medios,conectada_por,estado,conectada_en) values($A,'cobro_directo','m3',$(id 10000000 3),'{}','{yape}',$M3,'activa',now())"
echo "Studios"
U1=$(id 50000000 1); H=$(printf 'a%.0s' $(seq 64))
MAT="insert into materiales(id,empresa_id,marca_id,ruta,huella,duracion_ms,con_permiso_uso,registrado_por) values"
PRO="insert into producciones(id,empresa_id,marca_id,solicitante_id,modo,formato,orden,duracion_ms,clave,estado,etapa,intento,correcciones,pasos,reintentos,tokens,version,actualizado_en) values"
R si "un material de la marca M1" "$MAT($(id 80000000 1),$A,$(id 10000000 1),'a.mp4','$H',9000,true,$U1)"
R si "un material de la marca M2" "$MAT($(id 80000000 2),$A,$(id 10000000 2),'b.mp4','b$H',9000,true,$U1)"
R no "el mismo archivo dos veces en A" "$MAT($(id 80000000 3),$A,$(id 10000000 1),'c.mp4','$H',9000,true,$U1)"
R no "un material de A con la marca de B" "$MAT($(id 80000000 4),$A,$(id 10000000 3),'d.mp4','d$H',9000,true,$U1)"
R si "una producción de M1" "$PRO($(id 90000000 1),$A,$(id 10000000 1),$U1,'reels','vertical','x',30000,'k1','pendiente','transcribir',0,0,0,0,0,1,now())"
R no "el mismo pedido dos veces" "$PRO($(id 90000000 2),$A,$(id 10000000 1),$U1,'reels','vertical','x',30000,'k1','pendiente','transcribir',0,0,0,0,0,1,now())"
R no "una tercera corrección" "$PRO($(id 90000000 3),$A,$(id 10000000 1),$U1,'reels','vertical','x',30000,'k3','pendiente','transcribir',0,3,0,0,0,1,now())"
R si "la producción usa material de su marca" "insert into produccion_materiales(empresa_id,marca_id,produccion_id,material_id,orden) values($A,$(id 10000000 1),$(id 90000000 1),$(id 80000000 1),1)"
R no "la producción de M1 con material de M2" "insert into produccion_materiales(empresa_id,marca_id,produccion_id,material_id,orden) values($A,$(id 10000000 1),$(id 90000000 1),$(id 80000000 2),2)"
[ $FALLAS -eq 0 ] && echo "✔ todo pasó" || echo "✘ $FALLAS fallas"
exit $FALLAS
