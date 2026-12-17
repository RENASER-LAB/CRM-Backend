-- Issue #46: `autor_id` y `revisor_id` pasan de uuid suelto a clave foránea (diferencia 1 de la 0001, que ya no aplica).
-- Apuntan a usuarios.usuarios (id), como usuarios.membresia_marcas.asignada_por: quien crea o revisa es una persona, y un
-- admin de plataforma puede actuar sin ser miembro de la empresa (por eso no apuntan a membresías). El código ya guarda ahí el
-- id de la persona que pidió (`Actor::usuario`). Corre después de usuarios (apps/api/src/lib.rs, `migrar`). La 0001 no se edita.
--
-- Bases con datos: con la seguridad por fila FORZADA el dueño no ve ninguna fila al agregar la clave (no hay empresa fijada) y
-- PostgreSQL la daría por buena aunque haya huérfanas (ver la nota de archivos 0002). Se quita FORCE solo mientras se agregan
-- las claves, dentro de la transacción, y se vuelve a poner. Si hay una fila vieja con un autor o revisor que no es una
-- persona, la migración falla mostrando su valor y se deshace entera: el arranque se detiene a la vista y no se pierde ni se
-- cambia ningún dato. Se corrige la fila y se vuelve a arrancar.
ALTER TABLE publicaciones.publicaciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_revisiones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones
    ADD CONSTRAINT publicaciones_autor FOREIGN KEY (autor_id) REFERENCES usuarios.usuarios (id);
ALTER TABLE publicaciones.publicacion_revisiones
    ADD CONSTRAINT publicacion_revisiones_revisor FOREIGN KEY (revisor_id) REFERENCES usuarios.usuarios (id);
ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_revisiones FORCE ROW LEVEL SECURITY;
-- La clave garantiza que la persona EXISTE, no que sea de la empresa de la fila. Quien llene `revisor_id` (la spec de aprobación)
-- tiene que comprobar antes que la persona tiene una membresía activa con permiso de aprobar en esa empresa. El autor ya lo
-- comprueba el pedido (`Actor::puede` en pedido.rs).
COMMENT ON COLUMN publicaciones.publicacion_revisiones.revisor_id IS
    'Persona que revisó (usuarios.usuarios). La base solo exige que exista: quien la llene valida su membresía y su permiso en la empresa.';
CREATE INDEX publicaciones_por_autor ON publicaciones.publicaciones (autor_id);
CREATE INDEX publicacion_revisiones_por_revisor ON publicaciones.publicacion_revisiones (revisor_id);
