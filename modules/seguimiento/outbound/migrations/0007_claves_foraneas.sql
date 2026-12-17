-- Issue #51: las relaciones del diseño (docs/bd/bd.sql) que la 0001 dejó como uuid suelto y cuyo destino ya existe. Corre DESPUÉS
-- de empresas, usuarios y conversaciones, que ya se migran antes (apps/api/src/lib.rs, `migrar`); ellos no dependen de seguimiento.
-- La 0001 no se edita: ya está aplicada, y su comentario («sin clave foránea, porque la tabla todavía no existe») deja de valer para
-- las cinco columnas de abajo. Esta migración lo corrige. No crea tablas.
--
-- Hacia las marcas, el canal y la publicación van claves compuestas con `empresa_id`: la base impide guardar una marca, un canal o una
-- publicación de OTRA empresa (aislamiento entre empresas):
--   oportunidades (empresa_id, marca_id)       → empresas.marcas (empresa_id, id)
--   leads (empresa_id, canal_id)               → conversaciones.canales (empresa_id, id)
--   leads (empresa_id, publicacion_id)         → publicaciones.publicaciones (empresa_id, id)
-- Quién HIZO algo (`oportunidad_etapas.cambiado_por`, `interacciones.autor_id`) apunta a usuarios.usuarios (id), como en las
-- migraciones de ia y publicaciones del issue #46, y NO a la membresía: un admin de plataforma actúa en una empresa donde su persona no
-- trabaja y eso no debe tumbar el cambio. La clave garantiza que la persona EXISTE, no que sea de la empresa de la fila: quien actúa
-- ya pasó el permiso del caso de uso.
-- A quien se ASIGNA algo (`asesor_id`, `responsable_id`) ya lo obliga la 0001 a ser de la empresa (usuarios.membresias).
--
-- Quedan sin clave, porque su tabla no existe en esta base: `oportunidades.producto_id` (productos), `leads.campana_id` (campañas) y
-- `lead_respuestas.pregunta_id` (formulario_preguntas). `leads.marca_id` ya nació con su clave en la 0006 y no se repite aquí.
--
-- Bases con datos: con la seguridad por fila FORZADA quien migra no ve ninguna fila al agregar una clave (no hay empresa fijada), ni en
-- la tabla que apunta ni en la apuntada, y PostgreSQL la daría por buena aunque haya huérfanas (se probó: ADD CONSTRAINT y VALIDATE
-- pasan en vacío). Por eso se quita FORCE solo mientras se agregan las claves, dentro de la transacción de la migración, y se vuelve a
-- poner (el patrón de ia 0003 y usuarios 0002). Las tres tablas ajenas (marcas, canales y publicaciones) solo cambian así durante esta
-- transacción. Si hay una fila vieja que no cumple, la migración falla mostrando la clave y se deshace entera, también el FORCE: el
-- arranque se detiene a la vista y no se pierde ni se cambia ningún dato. Se corrige la fila y se vuelve a arrancar.
ALTER TABLE seguimiento.oportunidades NO FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.leads NO FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.oportunidad_etapas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.interacciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE empresas.marcas NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.canales NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones NO FORCE ROW LEVEL SECURITY;

ALTER TABLE seguimiento.oportunidades
    ADD CONSTRAINT oportunidades_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id);
-- Con `canal_id` o `publicacion_id` vacíos la clave no se comprueba (MATCH SIMPLE): un lead puede no venir de un canal ni de una
-- publicación.
ALTER TABLE seguimiento.leads
    ADD CONSTRAINT leads_canal FOREIGN KEY (empresa_id, canal_id) REFERENCES conversaciones.canales (empresa_id, id);
ALTER TABLE seguimiento.leads
    ADD CONSTRAINT leads_publicacion FOREIGN KEY (empresa_id, publicacion_id)
    REFERENCES publicaciones.publicaciones (empresa_id, id);
ALTER TABLE seguimiento.oportunidad_etapas
    ADD CONSTRAINT etapas_cambiado_por FOREIGN KEY (cambiado_por) REFERENCES usuarios.usuarios (id);
ALTER TABLE seguimiento.interacciones
    ADD CONSTRAINT interacciones_autor FOREIGN KEY (autor_id) REFERENCES usuarios.usuarios (id);

ALTER TABLE seguimiento.oportunidades FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.leads FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.oportunidad_etapas FORCE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.interacciones FORCE ROW LEVEL SECURITY;
ALTER TABLE empresas.marcas FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.canales FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;

COMMENT ON COLUMN seguimiento.oportunidad_etapas.cambiado_por IS
    'Persona que cambió la etapa (usuarios.usuarios). La base solo exige que exista: un admin de plataforma puede no ser miembro de la empresa.';
COMMENT ON COLUMN seguimiento.interacciones.autor_id IS
    'Persona del equipo que la registró (usuarios.usuarios); nula si la escribió el bot. La base solo exige que exista: un admin de plataforma puede no ser miembro de la empresa.';

-- Un índice por clave donde ninguno ya sirve. Las consultas filtran por marca dentro de la empresa (spec 028); el canal y la
-- publicación casi siempre van vacíos (parciales); `cambiado_por` y `autor_id` no tienen índice que empiece por ellos. La clave de
-- `leads_marca` (0006) no lo trae y no es de este issue.
CREATE INDEX oportunidades_por_marca ON seguimiento.oportunidades (empresa_id, marca_id);
CREATE INDEX leads_por_canal ON seguimiento.leads (empresa_id, canal_id) WHERE canal_id IS NOT NULL;
CREATE INDEX leads_por_publicacion ON seguimiento.leads (empresa_id, publicacion_id) WHERE publicacion_id IS NOT NULL;
CREATE INDEX etapas_por_persona ON seguimiento.oportunidad_etapas (cambiado_por) WHERE cambiado_por IS NOT NULL;
CREATE INDEX interacciones_por_autor ON seguimiento.interacciones (autor_id) WHERE autor_id IS NOT NULL;
