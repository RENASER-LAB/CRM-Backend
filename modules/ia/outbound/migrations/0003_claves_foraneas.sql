-- Issue #46: las relaciones del diseño (docs/bd/bd.sql) que la 0001 dejó como uuid suelto y cuyo destino ya existe. Corre
-- DESPUÉS de usuarios, publicaciones y conversaciones (apps/api/src/lib.rs, `migrar`); ellos no dependen de ia. La 0001 no se
-- edita: ya está aplicada.
--
-- Quién actuó (`titular_id`, `solicitado_por`, `aprobada_por`) apunta a usuarios.usuarios (id), como
-- usuarios.membresia_marcas.asignada_por: un admin de plataforma puede actuar sin ser miembro de la empresa, así que no apunta a
-- membresías. `conversacion_id` y la lámina llevan empresa_id: la base impide mezclar filas de otra empresa.
--
-- NO se agrega `ia_trabajos (empresa_id, publicacion_id) → publicaciones`: la publicación todavía no existe cuando se encola el
-- trabajo. `publicaciones` reserva el id al recibir el pedido (pedido.rs, `entrada.publicacion` → `referencia`) y crea la fila
-- cuando el trabajador termina de generarla (entrega.rs); si el trabajo falla, nunca existe. Una clave foránea rechazaría cada
-- pedido. `ia_trabajos.publicacion_id` sigue siendo la referencia de quien pide; ver el informe del issue #46.
--
-- Bases con datos: con la seguridad por fila FORZADA el dueño no ve ninguna fila al agregar una clave (no hay empresa fijada), ni
-- en la tabla que apunta ni en la apuntada, y PostgreSQL la daría por buena aunque haya huérfanas, o la rechazaría aunque no
-- (se probó con huérfanas: ADD CONSTRAINT y VALIDATE pasan en vacío). Por eso se quita FORCE solo mientras se agregan las
-- claves, dentro de la transacción de la migración (como hacen usuarios 0002 y conversaciones 0003), y se vuelve a poner. Las
-- dos tablas ajenas (publicacion_laminas y conversaciones) solo cambian así durante esta transacción. Si hay una fila vieja que
-- no cumple, la migración falla mostrando su valor y se deshace entera, también el FORCE: el arranque se detiene a la vista y
-- no se pierde ni se cambia ningún dato. Se corrige la fila (o se pone en NULL) y se vuelve a arrancar.
ALTER TABLE ia.conexiones_ia NO FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_trabajos NO FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_ejecuciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_llamadas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_laminas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.conversaciones NO FORCE ROW LEVEL SECURITY;

ALTER TABLE ia.conexiones_ia
    ADD CONSTRAINT conexiones_ia_titular FOREIGN KEY (titular_id) REFERENCES usuarios.usuarios (id);
ALTER TABLE ia.ia_trabajos
    ADD CONSTRAINT ia_trabajos_solicitado_por FOREIGN KEY (solicitado_por) REFERENCES usuarios.usuarios (id);
-- Con `lamina_orden` vacío la clave no se comprueba (MATCH SIMPLE): hoy ningún código la llena. Cuando un trabajo sea de una
-- lámina, esa lámina ya existe (la publicación las crea sin imagen y la IA las llena).
ALTER TABLE ia.ia_trabajos
    ADD CONSTRAINT ia_trabajos_lamina FOREIGN KEY (empresa_id, publicacion_id, lamina_orden)
    REFERENCES publicaciones.publicacion_laminas (empresa_id, publicacion_id, orden);
ALTER TABLE ia.ia_ejecuciones
    ADD CONSTRAINT ia_ejecuciones_solicitado_por FOREIGN KEY (solicitado_por) REFERENCES usuarios.usuarios (id);
ALTER TABLE ia.ia_ejecuciones
    ADD CONSTRAINT ia_ejecuciones_conversacion FOREIGN KEY (empresa_id, conversacion_id)
    REFERENCES conversaciones.conversaciones (empresa_id, id);
ALTER TABLE ia.ia_llamadas
    ADD CONSTRAINT ia_llamadas_aprobada_por FOREIGN KEY (aprobada_por) REFERENCES usuarios.usuarios (id);

ALTER TABLE ia.conexiones_ia FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_trabajos FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_ejecuciones FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_llamadas FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_laminas FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.conversaciones FORCE ROW LEVEL SECURITY;

-- La clave garantiza que la persona EXISTE, no que sea de la empresa de la fila (apunta a usuarios, no a membresías). Quien llene
-- estas columnas tiene que comprobar antes que la persona tiene una membresía activa en esa empresa.
COMMENT ON COLUMN ia.conexiones_ia.titular_id IS
    'Persona titular de la cuenta (usuarios.usuarios). La base solo exige que exista: quien la llene valida su membresía en la empresa.';
COMMENT ON COLUMN ia.ia_llamadas.aprobada_por IS
    'Persona que aprobó la llamada (usuarios.usuarios). La base solo exige que exista: quien la llene valida su membresía en la empresa.';

-- Un índice por clave, parcial donde la columna casi siempre va vacía. Los que ya sirven no se repiten: la clave de la lámina
-- empieza igual que ia_trabajos_por_publicacion (empresa_id, publicacion_id).
CREATE INDEX conexiones_ia_por_titular_persona ON ia.conexiones_ia (titular_id) WHERE titular_id IS NOT NULL;
CREATE INDEX ia_trabajos_por_solicitante ON ia.ia_trabajos (solicitado_por) WHERE solicitado_por IS NOT NULL;
CREATE INDEX ia_ejecuciones_por_solicitante ON ia.ia_ejecuciones (solicitado_por) WHERE solicitado_por IS NOT NULL;
CREATE INDEX ia_ejecuciones_por_conversacion ON ia.ia_ejecuciones (empresa_id, conversacion_id) WHERE conversacion_id IS NOT NULL;
CREATE INDEX ia_llamadas_por_aprobador ON ia.ia_llamadas (aprobada_por) WHERE aprobada_por IS NOT NULL;
