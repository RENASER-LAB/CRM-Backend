-- La página de pago (spec 029, plan aprobado por el dueño el 2026-12-17). Sin tablas ni columnas nuevas: el código opaco de la
-- página va en `enlaces_pago.id_externo`, que hasta hoy nadie escribía.
--
-- El código es único en todas las empresas: quien abre la página no dice de qué empresa es, sale del código.
CREATE UNIQUE INDEX enlaces_pago_codigo_unico ON ventas.enlaces_pago (id_externo) WHERE id_externo IS NOT NULL;

-- Saber de qué empresa es un código sin tener una fijada. Es el patrón de `conversaciones.empresa_del_canal`: la política solo le
-- vale al dueño de la tabla, dentro de la función; crm_app no gana nada fijando `app.codigo_enlace` por su cuenta. La función
-- devuelve solo el id de la empresa: lo demás se lee después con la empresa fijada y la política de siempre.
CREATE POLICY enlace_del_codigo ON ventas.enlaces_pago FOR SELECT TO CURRENT_USER
    USING (id_externo = NULLIF(current_setting('app.codigo_enlace', true), ''));

CREATE FUNCTION ventas.empresa_del_enlace(codigo text)
RETURNS uuid
LANGUAGE sql VOLATILE SECURITY DEFINER STRICT
SET search_path = pg_catalog, pg_temp
AS $$
    SELECT set_config('app.codigo_enlace', codigo, true);
    SELECT e.empresa_id FROM ventas.enlaces_pago e WHERE e.id_externo = codigo;
$$;
REVOKE ALL ON FUNCTION ventas.empresa_del_enlace(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION ventas.empresa_del_enlace(text) TO crm_app;
