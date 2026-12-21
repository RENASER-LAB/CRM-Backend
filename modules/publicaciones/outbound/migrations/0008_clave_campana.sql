-- Spec 024, #103. La 0006 y la 0007 pertenecen a la 023. La campaña es opcional y de la misma empresa.
-- Como en la 0005, el dueño comprueba también las filas antiguas dentro de la transacción de SQLx.
ALTER TABLE publicaciones.publicaciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.campanas NO FORCE ROW LEVEL SECURITY;

ALTER TABLE publicaciones.publicaciones
    ADD CONSTRAINT publicaciones_campana FOREIGN KEY (empresa_id, campana_id)
    REFERENCES campanas.campanas (empresa_id, id);

ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.campanas FORCE ROW LEVEL SECURITY;

CREATE INDEX publicaciones_por_campana ON publicaciones.publicaciones (empresa_id, campana_id) WHERE campana_id IS NOT NULL;
