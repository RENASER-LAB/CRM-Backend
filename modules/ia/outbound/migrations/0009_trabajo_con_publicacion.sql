-- Issue #54: `ia_trabajos.publicacion_id` conectado de verdad, como pide el diseño (docs/bd/bd.sql): columna opcional y clave foránea
-- (empresa_id, publicacion_id) → publicaciones.publicaciones (empresa_id, id). Corre DESPUÉS de publicaciones (que migra antes que ia
-- en apps/api/src/lib.rs, `migrar`) y de campañas. La 0001, la 0003, la 0007 y la 0008 no se editan: ya están aplicadas.
--
-- Qué cambia en el flujo: el pedido (publicaciones, pedido.rs) ya NO guarda aquí el id que la publicación tendrá. Ese id sigue
-- reservado en la entrada del trabajo (`entrada->>'publicacion'`) y la publicación se crea con él cuando el trabajador termina de
-- producirla (entrega.rs). Recién entonces publicaciones llama a la API pública de ia (`VincularPublicacion`) y el trabajo llena
-- `publicacion_id`, una sola vez y con la clave garantizando que la publicación existe y es de la misma empresa (ARCH-04: publicaciones
-- nunca escribe tablas de ia). Un trabajo cuya entrega falla se queda con `publicacion_id` vacío.
--
-- `para` dice de quién es el trabajo. Hasta aquí las dos colas (publicaciones y páginas de campaña) se separaban mirando si
-- `publicacion_id` estaba lleno; ahora que un trabajo de publicación nace vacío, esa pista ya no sirve. El CHECK pasa de «exactamente
-- uno de los dos» (0007) a: un trabajo de campaña lleva campaña y nunca publicación; uno de publicación no lleva campaña y su
-- publicación puede estar todavía vacía. Con `lamina_orden` la clave de la lámina (0003, MATCH SIMPLE) no comprueba nada si
-- `publicacion_id` está vacío, así que también se exige que una lámina traiga su publicación.
--
-- Filas viejas: todo trabajo con campaña pasa a `para = 'campana'` y el resto a `'publicacion'`. Un trabajo de publicación cuyo
-- `publicacion_id` NO existe en publicaciones de su empresa (el id que se reservó al pedir y nunca llegó a crearse: un pedido que falló
-- o que sigue en cola) queda en NULL, y también uno que apunta a la publicación de otra empresa. Esa pérdida es solo de una referencia
-- que ya no servía: el id reservado sigue en la entrada del trabajo, y ningún trabajo, publicación ni archivo se borra.
--
-- Bases con datos: con la seguridad por fila FORZADA quien migra no ve ninguna fila (no hay empresa fijada), ni al actualizar ni al
-- agregar la clave, y PostgreSQL la daría por buena aunque haya huérfanas. Por eso se quita FORCE solo mientras dura esta migración,
-- dentro de su transacción, y se vuelve a poner (el patrón de ia 0003 y 0004). Publicaciones solo cambia así durante esta transacción.
-- Si algo falla, todo se deshace, también el FORCE.
ALTER TABLE ia.ia_trabajos NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones NO FORCE ROW LEVEL SECURITY;

-- Primero se quita la regla vieja (0007 y 0008): pedía exactamente uno de los dos y no dejaría vaciar `publicacion_id`.
ALTER TABLE ia.ia_trabajos DROP CONSTRAINT ia_trabajos_destino;
ALTER TABLE ia.ia_trabajos ADD COLUMN para text;
UPDATE ia.ia_trabajos SET para = CASE WHEN campana_id IS NULL THEN 'publicacion' ELSE 'campana' END;
UPDATE ia.ia_trabajos t SET publicacion_id = NULL
    WHERE t.para = 'publicacion' AND t.publicacion_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM publicaciones.publicaciones p WHERE p.empresa_id = t.empresa_id AND p.id = t.publicacion_id);

ALTER TABLE ia.ia_trabajos
    ALTER COLUMN para SET NOT NULL,
    ADD CONSTRAINT ia_trabajos_destino CHECK (
        (para = 'publicacion' AND campana_id IS NULL AND (lamina_orden IS NULL OR publicacion_id IS NOT NULL)) OR
        (para = 'campana' AND campana_id IS NOT NULL AND publicacion_id IS NULL AND lamina_orden IS NULL
            AND solicitado_por IS NOT NULL AND tarea IN ('texto', 'imagen'))
    ),
    ADD CONSTRAINT ia_trabajos_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id);

ALTER TABLE ia.ia_trabajos FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;

-- Mínimo privilegio: crm_app solo puede llenar `publicacion_id` (lo hace `VincularPublicacion`, y solo si sigue vacía por su WHERE).
-- `para`, `campana_id` y las demás siguen sin poder cambiarse después de insertar.
GRANT UPDATE (publicacion_id) ON ia.ia_trabajos TO crm_app;

COMMENT ON COLUMN ia.ia_trabajos.para IS
    'De quién es el trabajo: ''publicacion'' (cola de publicaciones) o ''campana'' (páginas y fotos de una campaña). Separa las dos colas.';
COMMENT ON COLUMN ia.ia_trabajos.publicacion_id IS
    'La publicación que produjo el trabajo (publicaciones.publicaciones). Vacía al encolar; la llena VincularPublicacion cuando la entrega la crea. Siempre vacía en un trabajo de campaña.';
-- El id reservado del pedido sigue en la entrada (`entrada->>'publicacion'`); ya no vive en la columna.
