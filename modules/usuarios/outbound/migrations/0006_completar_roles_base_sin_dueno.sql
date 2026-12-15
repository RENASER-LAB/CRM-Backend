-- Spec 007: un trabajo en segundo plano de la app (cada 60 s) completa los roles base de las empresas que no los tengan,
-- p. ej. una empresa cuyos roles fallaron al crearla. La app corre como crm_app, que no es dueña de las tablas ni puede
-- saltarse la seguridad por fila, así que la función de la migración 0005 pasa a ser SECURITY DEFINER: corre con los
-- derechos de quien la creó (crm_migraciones, dueño de las tablas), y crm_app solo recibe EXECUTE sobre ella.
--
-- Por qué es segura con mínimo privilegio:
--  - No recibe argumentos ni devuelve filas: crm_app no puede elegir empresa, nombres ni valores. Lo único que puede
--    hacer con ella es pedir que se completen los 5 roles base (nombres fijos, es_sistema = true) donde falten.
--  - Solo escribe si a una empresa le falta alguno (lee antes de insertar) y `ON CONFLICT DO NOTHING` no pisa nada.
--  - La seguridad por fila sigue valiendo para quien la creó (FORCE): fija app.empresa_id empresa por empresa y deja el
--    valor que tenía al terminar.
--  - search_path fijo (pg_catalog, pg_temp) y todo con nombre de esquema: nadie puede hacerla llamar a un objeto suyo.
--  - EXECUTE se le quita a PUBLIC y se le da solo a crm_app (y el dueño la sigue corriendo al migrar).
CREATE OR REPLACE FUNCTION usuarios.completar_roles_base()
RETURNS integer
LANGUAGE plpgsql VOLATILE
SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    nombres     constant text[] := ARRAY['Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente', 'Administrador'];
    previo      text := coalesce(pg_catalog.current_setting('app.empresa_id', true), '');
    una_empresa uuid;
    creados     integer := 0;
    nuevos      integer;
BEGIN
    FOR una_empresa IN SELECT id FROM empresas.empresas LOOP
        PERFORM pg_catalog.set_config('app.empresa_id', una_empresa::text, true);
        IF (SELECT count(*) FROM usuarios.roles r WHERE r.empresa_id = una_empresa AND r.nombre = ANY (nombres))
           < cardinality(nombres) THEN
            INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
            SELECT una_empresa, nombre, true FROM unnest(nombres) AS nombre
            ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING;
            GET DIAGNOSTICS nuevos = ROW_COUNT;
            creados := creados + nuevos;
        END IF;
    END LOOP;
    PERFORM pg_catalog.set_config('app.empresa_id', previo, true);
    RETURN creados;
END
$$;

REVOKE EXECUTE ON FUNCTION usuarios.completar_roles_base() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION usuarios.completar_roles_base() TO crm_app;
