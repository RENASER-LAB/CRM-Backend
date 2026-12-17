-- Issue #46: `subido_por` pasa de uuid suelto a clave foránea. Apunta a usuarios.usuarios (id), igual que
-- usuarios.membresia_marcas.asignada_por: quien sube es una persona, y un admin de plataforma puede subir sin ser miembro de
-- la empresa (por eso no apunta a membresías). El código ya guarda ahí el id de la persona (`Actor::usuario`). Corre después
-- de usuarios (apps/api/src/lib.rs, `migrar`). La 0001 no se edita: ya está aplicada.
--
-- Bases con datos: PostgreSQL comprueba las filas viejas al agregar la clave, pero con la seguridad por fila FORZADA el dueño
-- (que corre la migración) no ve ninguna fila —no hay empresa fijada— y la comprobación pasaría en vacío aunque haya huérfanas
-- (se probó: ADD CONSTRAINT y VALIDATE dan por buena una fila sin persona). Por eso se quita FORCE solo mientras se agrega la
-- clave, dentro de la transacción de la migración (como hacen usuarios 0002 y conversaciones 0003), y se vuelve a poner. Si hay
-- una fila vieja cuyo `subido_por` no es una persona, la migración falla mostrando su valor y se deshace entera (también el
-- FORCE): el arranque se detiene a la vista y no se pierde ni se cambia ningún dato. Se corrige la fila (o se pone en NULL,
-- que es «no se sabe quién») y se vuelve a arrancar.
ALTER TABLE archivos.archivos NO FORCE ROW LEVEL SECURITY;
ALTER TABLE archivos.archivos
    ADD CONSTRAINT archivos_subido_por FOREIGN KEY (subido_por) REFERENCES usuarios.usuarios (id);
ALTER TABLE archivos.archivos FORCE ROW LEVEL SECURITY;
-- Para saber qué subió una persona; parcial porque casi todo archivo lo sube el sistema o el agente sin persona.
CREATE INDEX archivos_por_subido_por ON archivos.archivos (subido_por) WHERE subido_por IS NOT NULL;
