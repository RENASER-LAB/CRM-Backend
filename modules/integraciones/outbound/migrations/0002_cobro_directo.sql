-- Con qué cobra una empresa sin pasarela (spec 029, R3 y R6): su Yape y sus cuentas bancarias. Va en `integraciones` y no en una
-- tabla nueva, por decisión del dueño (2026-12-17).
--
-- Diferencias con el diseño (docs/bd/modelo.txt), aprobadas por el dueño:
--   * `datos` (lo público de los medios) y `medios` (cuáles ofrece), del 2026-12-17;
--   * `marca_id`, del 2026-12-20: vacía = sirve a toda la empresa, como en `canales`.
-- Por confirmar con el dueño: el proveedor `cobro_directo` no tiene token, así que `tipo_token` y `secreto_ref` dejan de ser
-- obligatorios SOLO para él. Un CHECK los sigue exigiendo a los demás.
ALTER TABLE integraciones.integraciones
    ADD COLUMN marca_id uuid,
    ADD COLUMN datos    jsonb,
    ADD COLUMN medios   text[],
    ALTER COLUMN tipo_token DROP NOT NULL,
    ALTER COLUMN secreto_ref DROP NOT NULL,
    DROP CONSTRAINT integraciones_proveedor_valido,
    ADD CONSTRAINT integraciones_proveedor_valido CHECK (proveedor IN ('meta', 'tiktok', 'cobro_directo')),
    ADD CONSTRAINT integraciones_secreto_segun_proveedor CHECK (
        CASE WHEN proveedor = 'cobro_directo' THEN tipo_token IS NULL AND secreto_ref IS NULL
             ELSE tipo_token IS NOT NULL AND secreto_ref IS NOT NULL END),
    ADD CONSTRAINT integraciones_cobro_segun_proveedor CHECK (
        CASE WHEN proveedor = 'cobro_directo'
             THEN datos IS NOT NULL AND jsonb_typeof(datos) = 'object' AND medios IS NOT NULL
                  AND medios <@ ARRAY['yape', 'transferencia'] AND array_position(medios, NULL) IS NULL
                  -- Una fila por marca y una para toda la empresa: lo asegura integraciones_externa_unica.
                  AND id_externo = COALESCE(marca_id::text, 'empresa')
             ELSE datos IS NULL AND medios IS NULL AND marca_id IS NULL END),
    ADD CONSTRAINT integraciones_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id);

CREATE INDEX integraciones_por_marca ON integraciones.integraciones (empresa_id, marca_id) WHERE marca_id IS NOT NULL;

GRANT UPDATE (datos, medios) ON integraciones.integraciones TO crm_app;
