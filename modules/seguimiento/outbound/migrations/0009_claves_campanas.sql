-- Spec 024, #103. Las campañas y preguntas acaban de migrar. Como en la 0007, el dueño comprueba las filas
-- antiguas de todas las empresas dentro de la transacción de SQLx. Una huérfana detiene la migración completa.
ALTER TABLE seguimiento.leads NO FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.lead_respuestas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.campanas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.formulario_preguntas NO FORCE ROW LEVEL SECURITY;

ALTER TABLE seguimiento.leads
    ADD CONSTRAINT leads_campana FOREIGN KEY (empresa_id, campana_id)
    REFERENCES campanas.campanas (empresa_id, id);
ALTER TABLE seguimiento.lead_respuestas
    ADD CONSTRAINT lead_respuestas_pregunta FOREIGN KEY (empresa_id, pregunta_id)
    REFERENCES campanas.formulario_preguntas (empresa_id, id);

ALTER TABLE seguimiento.leads FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.lead_respuestas FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.campanas FORCE ROW LEVEL SECURITY;
ALTER TABLE campanas.formulario_preguntas FORCE ROW LEVEL SECURITY;

CREATE INDEX leads_por_campana ON seguimiento.leads (empresa_id, campana_id) WHERE campana_id IS NOT NULL;
CREATE INDEX lead_respuestas_por_pregunta ON seguimiento.lead_respuestas (empresa_id, pregunta_id);
