-- La cuenta es única por plataforma. Solo el dueño dentro de la función puede resolverla sin una empresa.
CREATE POLICY canal_del_aviso ON conversaciones.canales FOR SELECT TO CURRENT_USER
    USING (estado = 'conectado'
        AND plataforma = NULLIF(current_setting('app.red_aviso', true), '')
        AND id_externo = NULLIF(current_setting('app.canal_aviso', true), ''));

CREATE FUNCTION conversaciones.empresa_del_canal(red text, externo text)
RETURNS TABLE (empresa_id uuid, marca_id uuid)
LANGUAGE sql VOLATILE SECURITY DEFINER STRICT
SET search_path = pg_catalog, pg_temp
SET app.red_aviso = ''
SET app.canal_aviso = ''
AS $$
    SELECT set_config('app.red_aviso', red, true), set_config('app.canal_aviso', externo, true);
    SELECT c.empresa_id, c.marca_id FROM conversaciones.canales c
    WHERE c.plataforma = red AND c.id_externo = externo AND c.estado = 'conectado'
      AND NULLIF(current_setting('app.empresa_id', true), '') IS NULL;
$$;
REVOKE ALL ON FUNCTION conversaciones.empresa_del_canal(text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION conversaciones.empresa_del_canal(text,text) TO crm_app;
