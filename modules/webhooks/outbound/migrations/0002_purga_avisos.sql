-- Los avisos con error también caducan (024-A81). crm_app carece de DELETE directo.
CREATE FUNCTION webhooks.purgar_avisos(antes timestamptz) RETURNS bigint
LANGUAGE sql SECURITY DEFINER STRICT
SET search_path = pg_catalog, pg_temp
AS $$
    WITH borradas AS (
        DELETE FROM webhooks.webhooks_recibidos
        WHERE current_setting('app.trabajador', true) = 'webhooks'
          AND NULLIF(current_setting('app.empresa_id', true), '') IS NULL
          AND (procesado_en IS NOT NULL OR error IS NOT NULL)
          AND COALESCE(procesado_en, recibido_en) < LEAST(antes, now() - interval '90 days')
        RETURNING 1
    )
    SELECT count(*) FROM borradas;
$$;
REVOKE ALL ON FUNCTION webhooks.purgar_avisos(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION webhooks.purgar_avisos(timestamptz) TO crm_app;
