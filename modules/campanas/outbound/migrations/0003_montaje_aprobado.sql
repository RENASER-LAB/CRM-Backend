-- El editor de la página en curso no modifica el montaje que acompaña al último archivo aprobado.
ALTER TABLE campanas.landings ADD COLUMN montaje_aprobado jsonb
    CONSTRAINT montaje_de_subida CHECK (montaje_aprobado IS NULL OR
        (archivo_aprobado_id IS NOT NULL AND jsonb_typeof(montaje_aprobado) = 'object'));
GRANT UPDATE (montaje_aprobado) ON campanas.landings TO crm_app;
