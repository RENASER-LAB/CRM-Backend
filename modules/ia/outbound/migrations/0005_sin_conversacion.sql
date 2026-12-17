-- El chatbot lo lleva el dueño aparte del backend (16/12/2026): `ia.ia_ejecuciones.conversacion_id` solo existía para él
-- (el diseño decía «si fue el chatbot») y nada la escribe. Sale con su clave foránea `ia_ejecuciones_conversacion` y su índice
-- `ia_ejecuciones_por_conversacion` (los dos de la 0003). Corre después de la 0004 (apps/api/src/lib.rs, `migrar`).
--
-- Si alguna ejecución tiene `conversacion_id`, la migración se DETIENE a la vista, con el número de filas, y no se borra ni se
-- cambia nada: ese dato no se pierde en silencio. Quien administre la base decide qué hacer con él (guardarlo aparte si sirve)
-- y lo vacía a mano (`UPDATE ia.ia_ejecuciones SET conversacion_id = NULL WHERE conversacion_id IS NOT NULL`, con la empresa
-- fijada o como dueño) antes de volver a arrancar. Para contar todas las filas se quita FORCE solo dentro de esta
-- transacción y se vuelve a poner (como la 0003 y la 0004); si la migración falla, se deshace entera, también el FORCE.
ALTER TABLE ia.ia_ejecuciones NO FORCE ROW LEVEL SECURITY;

DO $$
DECLARE
    filas bigint;
BEGIN
    SELECT count(*) INTO filas FROM ia.ia_ejecuciones WHERE conversacion_id IS NOT NULL;
    IF filas > 0 THEN
        RAISE EXCEPTION 'hay % ejecución(es) de IA con conversacion_id (ia.ia_ejecuciones): la columna era del chatbot, que ya no es parte de este backend. No se cambió nada: guarda ese dato si sirve, vacíalo a mano (UPDATE ia.ia_ejecuciones SET conversacion_id = NULL WHERE conversacion_id IS NOT NULL) y vuelve a arrancar.', filas
            USING ERRCODE = 'check_violation';
    END IF;
END $$;

DROP INDEX ia.ia_ejecuciones_por_conversacion;
ALTER TABLE ia.ia_ejecuciones DROP CONSTRAINT ia_ejecuciones_conversacion;
ALTER TABLE ia.ia_ejecuciones DROP COLUMN conversacion_id;

ALTER TABLE ia.ia_ejecuciones FORCE ROW LEVEL SECURITY;
