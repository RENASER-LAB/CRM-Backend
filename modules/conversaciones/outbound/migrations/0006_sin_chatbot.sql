-- El chatbot va aparte (decisión del dueño, 2026-12-16; AGENTS.md): lo lleva él fuera de este repositorio y conectarlo es a futuro. Esta
-- migración quita de `conversaciones` todo lo que existía para él, convirtiendo antes lo que ya está guardado:
--  1. El estado `bot` del chat desaparece. Los chats que estaban en `bot` pasan a `esperando` (los atiende una persona, que es lo que hoy
--     pasa con todo chat nuevo) y su versión sube: quien los tenía abiertos en pantalla verá el conflicto y volverá a leerlos.
--  2. El motivo de cierre `bot` desaparece. Un chat que el bot cerró sin que lo tocara una persona pasa a `no_responde`: es el motivo que
--     menos miente (no dice que se inscribió ni que no le interesó; solo que nadie del equipo habló con la persona).
--  3. El destino `bot` de un pase desaparece. Un pase «devolver al bot» (que dejó el chat sin asesor y esperando) pasa a `cola`, que es
--     donde quedó ese chat tras la conversión de (1). El motivo y la fecha del pase no se tocan: es historia.
--  4. El autor `ia` de un mensaje desaparece. Los mensajes que dijo el bot pasan a `sistema`: no los escribió una persona ni el contacto.
--     No llevan autor ni estado de entrega, así que cumplen `mensajes_solo_equipo`.
--  5. La tabla `calificaciones` (lo que la IA calificaba del contacto) se borra con sus datos: nada la lee ya.
--  6. `lineas_whatsapp` pierde `client_id` (la cuenta de servicio del bot de cada número, con su clave única) y `marca_id`: desde la spec
--     026 la marca de un número es la de su canal (`canales.marca_id`), que es la que leen la API y el filtro por marca. Antes de borrar la
--     columna, la marca de la línea pasa al canal si el canal no tenía (una marca que no existe se deja, como en la 0003).
--  7. Se borran la política `del_cliente_bot` y la función `linea_del_cliente` (con ellas, el ajuste `app.cliente_bot`): eran el único
--     camino por el que se leía un número sin fijar la empresa.
--  8. Lo que no se toca: la cola de salida (`salidas`), `conversaciones` con su `UNIQUE (empresa_id, id)`, los mensajes `sistema` y `equipo`
--     y la auditoría (sus filas viejas conservan sus acciones; `actor_tipo = 'ia'` es de la IA de publicaciones).
-- Los privilegios de `crm_app` solo se reducen: lo que se borra (la tabla `calificaciones`, las columnas de la línea) se lleva sus permisos.
-- La 0001 a la 0005 no se tocan (otras bases ya las corrieron). Como en la 0002 y la 0003, dentro de esta migración las tablas dejan de
-- estar sujetas a la seguridad por fila para el dueño (con FORCE y sin empresa fijada no vería ninguna fila para convertir) y al final se
-- vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE conversaciones.conversaciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.conversacion_pases NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.mensajes NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.lineas_whatsapp NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.canales NO FORCE ROW LEVEL SECURITY;

-- Convertir antes de apretar los CHECK.
UPDATE conversaciones.conversaciones SET estado = 'esperando', version = version + 1 WHERE estado = 'bot';
UPDATE conversaciones.conversaciones SET motivo_cierre = 'no_responde', version = version + 1 WHERE motivo_cierre = 'bot';
UPDATE conversaciones.conversacion_pases SET destino = 'cola' WHERE destino = 'bot';
UPDATE conversaciones.mensajes SET autor_tipo = 'sistema' WHERE autor_tipo = 'ia';

-- Los CHECK que nombran lo retirado se rehacen sin ello. Se buscan por su definición para no depender del nombre que les puso PostgreSQL.
DO $$
DECLARE restriccion record;
BEGIN
    FOR restriccion IN
        SELECT conrelid::regclass AS tabla, conname FROM pg_constraint
        WHERE contype = 'c' AND (
            (conrelid = 'conversaciones.conversaciones'::regclass AND pg_get_constraintdef(oid) LIKE '%''bot''%')
            OR (conrelid = 'conversaciones.conversacion_pases'::regclass AND pg_get_constraintdef(oid) LIKE '%''bot''%')
            OR (conrelid = 'conversaciones.mensajes'::regclass AND pg_get_constraintdef(oid) LIKE '%''ia''%'))
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', restriccion.tabla, restriccion.conname);
    END LOOP;
END $$;

ALTER TABLE conversaciones.conversaciones ALTER COLUMN estado SET DEFAULT 'esperando';
ALTER TABLE conversaciones.conversaciones
    ADD CONSTRAINT conversaciones_estado_valido CHECK (estado IN ('esperando', 'equipo', 'cerrada')),
    ADD CONSTRAINT conversaciones_motivo_valido CHECK (motivo_cierre IN ('inscrito', 'no_interesa', 'no_responde')),
    ADD CONSTRAINT conversaciones_estado_asesor CHECK (
        (estado = 'equipo' AND asesor_id IS NOT NULL)
        OR estado = 'cerrada'
        OR (estado = 'esperando' AND asesor_id IS NULL));
ALTER TABLE conversaciones.conversacion_pases
    ADD CONSTRAINT pases_destino_valido CHECK (destino IN ('persona', 'cola'));
ALTER TABLE conversaciones.mensajes
    ADD CONSTRAINT mensajes_autor_valido CHECK (autor_tipo IN ('contacto', 'equipo', 'sistema'));

DROP TABLE conversaciones.calificaciones;

-- La marca de la línea pasa a su canal si el canal no tenía (una marca que no existe se deja: la clave foránea la rechaza y el bloque la salta).
DO $$
DECLARE fila record;
BEGIN
    FOR fila IN
        SELECT l.empresa_id, l.canal_id, l.marca_id FROM conversaciones.lineas_whatsapp l
        JOIN conversaciones.canales c ON c.empresa_id = l.empresa_id AND c.id = l.canal_id
        WHERE l.marca_id IS NOT NULL AND c.marca_id IS NULL
    LOOP
        BEGIN
            UPDATE conversaciones.canales SET marca_id = fila.marca_id WHERE empresa_id = fila.empresa_id AND id = fila.canal_id;
        EXCEPTION WHEN foreign_key_violation THEN
            NULL;
        END;
    END LOOP;
END $$;

DROP POLICY del_cliente_bot ON conversaciones.lineas_whatsapp;
DROP FUNCTION conversaciones.linea_del_cliente(text);
ALTER TABLE conversaciones.lineas_whatsapp DROP COLUMN client_id, DROP COLUMN marca_id;

ALTER TABLE conversaciones.conversaciones FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.conversacion_pases FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.mensajes FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.lineas_whatsapp FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.canales FORCE ROW LEVEL SECURITY;
