-- Spec 007: los 5 roles base ya no se crean al pedir `GET …/roles` sino al crear la empresa (lo orquesta apps/api).
-- Esta función da sus roles base a las empresas que no los tengan: la migración la corre una vez (las empresas que ya
-- existían) y `apps/api` la corre al arrancar con el dueño de las tablas (si una empresa se creó y falló el pedido de sus
-- roles, el siguiente arranque la completa). Es idempotente: `ON CONFLICT DO NOTHING` deja como están los roles que una
-- empresa ya tiene, así que repetirla no duplica nada.
-- Lee los ids de empresas.empresas solo para recorrerlos. La seguridad por fila vale también para el dueño (FORCE), así
-- que se fija app.empresa_id empresa por empresa, solo hasta el final de la transacción. Los nombres son los de
-- ROLES_BASE de usuarios-domain (una prueba comprueba que coincidan). Devuelve cuántos roles creó.
CREATE FUNCTION usuarios.completar_roles_base()
RETURNS integer
LANGUAGE plpgsql VOLATILE
AS $$
DECLARE
    una_empresa uuid;
    creados     integer := 0;
    nuevos      integer;
BEGIN
    FOR una_empresa IN SELECT id FROM empresas.empresas LOOP
        PERFORM set_config('app.empresa_id', una_empresa::text, true);
        INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
        SELECT una_empresa, nombre, true
        FROM unnest(ARRAY['Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente', 'Administrador']) AS nombre
        ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING;
        GET DIAGNOSTICS nuevos = ROW_COUNT;
        creados := creados + nuevos;
    END LOOP;
    PERFORM set_config('app.empresa_id', '', true);
    RETURN creados;
END
$$;

-- Mínimo privilegio: recorre todas las empresas, así que solo la corre el dueño de las tablas, nunca crm_app.
REVOKE EXECUTE ON FUNCTION usuarios.completar_roles_base() FROM PUBLIC;

SELECT usuarios.completar_roles_base();
