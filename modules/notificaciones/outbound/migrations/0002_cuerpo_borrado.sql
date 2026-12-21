-- Un correo ya enviado no guarda su texto (issue #58): puede traer un enlace con su token, y quedaba en la cola y en los
-- respaldos. Los pendientes lo conservan porque falta mandarlos, y los fallidos, porque se pueden reintentar.
--
-- Lo borra un disparador y no el trabajador: así crm_app sigue sin permiso para cambiar el texto de un correo (0001).
CREATE FUNCTION notificaciones.borrar_cuerpo_enviado() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
    NEW.cuerpo := '(cuerpo borrado tras el envío)';
    RETURN NEW;
END $$;

CREATE TRIGGER borrar_cuerpo_enviado BEFORE INSERT OR UPDATE ON notificaciones.envios
    FOR EACH ROW WHEN (NEW.estado = 'enviado') EXECUTE FUNCTION notificaciones.borrar_cuerpo_enviado();

-- Los enviados de antes. El dueño de la tabla también está bajo la seguridad por fila: se le quita solo durante este cambio,
-- dentro de la transacción de la migración. El disparador pone el texto fijo.
ALTER TABLE notificaciones.envios NO FORCE ROW LEVEL SECURITY;
UPDATE notificaciones.envios SET estado = estado WHERE estado = 'enviado';
ALTER TABLE notificaciones.envios FORCE ROW LEVEL SECURITY;
