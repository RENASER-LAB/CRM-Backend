-- 024-R29. Sin conteos no hay leido_en y una respuesta vacía sigue contando para la espera.
-- El cerrojo se libera también en ese caso. Si el lector cae, su vencimiento no indica éxito.
ALTER TABLE anuncios.recursos
    ADD COLUMN ultima_lectura_vacia_en timestamptz,
    ADD CONSTRAINT lectura_vacia_solo_pixel CHECK (tipo = 'pixel_meta' OR ultima_lectura_vacia_en IS NULL);
GRANT UPDATE (ultima_lectura_vacia_en) ON anuncios.recursos TO crm_app;
