-- El chatbot lo lleva el dueño aparte del backend (16/12/2026): la tarea `chatbot` y su regla salen de las rutas de IA. Corre
-- después de la 0003 (apps/api/src/lib.rs, `migrar`). Las migraciones ya aplicadas no se editan: sus comentarios sobre el
-- chatbot (0001, 0002) quedan como historia.
--
-- 1. Si hay una ruta con la tarea `chatbot`, la migración se DETIENE a la vista, con el número de rutas, y no se borra ni se
--    cambia nada: quien administre la base decide si las borra a mano (`DELETE FROM ia.ia_rutas WHERE tarea = 'chatbot'`,
--    con la empresa fijada o como dueño) y vuelve a arrancar. Con la seguridad por fila FORZADA el dueño no ve ninguna fila
--    sin empresa fijada, así que se quita FORCE solo dentro de esta transacción y se vuelve a poner (como usuarios 0002 y
--    ia 0003); si la migración falla, se deshace entera, también el FORCE.
-- 2. Se quitan la regla `ia_rutas_chatbot_deepseek` y el valor `chatbot` del CHECK de `tarea`.
--
-- DeepSeek sigue siendo un proveedor válido (conexiones_ia). `ia_rutas.proveedor` y `ia_rutas.metodo` se quedan: `metodo` lo usa
-- `ia_rutas_embeddings_con_clave` (los vectores solo con clave de API) y los dos juntos amarran la ruta a su conexión en la
-- clave foránea `ia_rutas_conexion (empresa_id, conexion_id, proveedor, metodo)`.
ALTER TABLE ia.ia_rutas NO FORCE ROW LEVEL SECURITY;

DO $$
DECLARE
    rutas bigint;
BEGIN
    SELECT count(*) INTO rutas FROM ia.ia_rutas WHERE tarea = 'chatbot';
    IF rutas > 0 THEN
        RAISE EXCEPTION 'hay % ruta(s) de IA con la tarea chatbot (ia.ia_rutas): el chatbot ya no es parte de este backend. No se borró nada: bórralas a mano (DELETE FROM ia.ia_rutas WHERE tarea = ''chatbot'') y vuelve a arrancar.', rutas
            USING ERRCODE = 'check_violation';
    END IF;
END $$;

ALTER TABLE ia.ia_rutas DROP CONSTRAINT ia_rutas_chatbot_deepseek;
ALTER TABLE ia.ia_rutas DROP CONSTRAINT ia_rutas_tarea_check;
ALTER TABLE ia.ia_rutas
    ADD CONSTRAINT ia_rutas_tarea_valida CHECK (tarea IN ('texto', 'imagen', 'analisis', 'embeddings'));

ALTER TABLE ia.ia_rutas FORCE ROW LEVEL SECURITY;

COMMENT ON COLUMN ia.ia_rutas.proveedor IS
    'Se repite de la conexión: la clave foránea ia_rutas_conexion amarra la ruta a su conexión con proveedor y método.';
COMMENT ON COLUMN ia.ia_rutas.metodo IS
    'Se repite de la conexión: la base solo acepta los vectores (embeddings) con clave de API (ia_rutas_embeddings_con_clave).';

-- PENDIENTE de la respuesta del dueño: ia_ejecuciones.conversacion_id (y su clave ia_ejecuciones_conversacion y su índice
-- ia_ejecuciones_por_conversacion, de la 0003) era «si fue el chatbot». Si el dueño dice que se quita, se descomenta esto (borrar
-- la columna borra también su clave y su índice) y se quita la clave de `NUEVAS` en ia/outbound/tests/catalogo_claves_pg.rs:
--
--   ALTER TABLE ia.ia_ejecuciones DROP COLUMN conversacion_id;
--
-- Hasta entonces no se toca.
