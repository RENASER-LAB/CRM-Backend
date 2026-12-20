-- La referencia de publicaciones sigue reservada (#54). Una página siempre tiene campaña y solicitante.
ALTER TABLE ia.ia_trabajos
    ALTER COLUMN publicacion_id DROP NOT NULL,
    ADD COLUMN campana_id uuid,
    ADD CONSTRAINT ia_trabajos_destino CHECK (
        num_nonnulls(publicacion_id, campana_id) = 1 AND
        (campana_id IS NULL OR (lamina_orden IS NULL AND solicitado_por IS NOT NULL AND tarea = 'texto'))
    ),
    ADD CONSTRAINT ia_trabajos_campana FOREIGN KEY (empresa_id, campana_id)
        REFERENCES campanas.campanas (empresa_id, id);
CREATE INDEX ia_trabajos_por_campana ON ia.ia_trabajos (empresa_id, campana_id) WHERE campana_id IS NOT NULL;
