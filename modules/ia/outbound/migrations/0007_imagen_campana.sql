-- Una foto de ensayo tiene campaña y solicitante. Nunca ocupa una lámina de una publicación.
ALTER TABLE ia.ia_trabajos
    DROP CONSTRAINT ia_trabajos_destino,
    ADD CONSTRAINT ia_trabajos_destino CHECK (
        num_nonnulls(publicacion_id, campana_id) = 1 AND
        (campana_id IS NULL OR
            (lamina_orden IS NULL AND solicitado_por IS NOT NULL AND tarea IN ('texto','imagen')))
    );
