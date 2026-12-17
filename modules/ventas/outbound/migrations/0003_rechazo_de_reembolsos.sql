-- Rechazar una devolución pendiente (spec 020, aclarado 24 del dueño, 2026-12-17). No es una tabla nueva: `ventas.reembolsos`
-- suma tres columnas, nulas mientras no se rechace.
--
-- Diferencia con el diseño (docs/bd/modelo.txt), aprobada por el dueño: `rechazado_por` (quién la rechazó: una clave foránea
-- compuesta a usuarios.membresias, como aprobado_por), `rechazado_en` y `motivo_rechazo`. CHECK:
--   * las tres van juntas (las tres o ninguna);
--   * una devolución no puede estar aprobada y rechazada a la vez;
--   * quien la rechaza no es quien la pidió (la misma regla que para aprobar; también la aplica el dominio);
--   * el motivo tiene de 1 a 500 caracteres, como el de pedirla.
-- Una devolución rechazada libera su monto: ya no cuenta como reservada (lo hacen el dominio y la lectura del cobro).
ALTER TABLE ventas.reembolsos
    ADD COLUMN rechazado_por  uuid,
    ADD COLUMN rechazado_en   timestamptz,
    ADD COLUMN motivo_rechazo text,
    ADD CONSTRAINT reembolsos_rechazo_completo
        CHECK ((rechazado_por IS NULL) = (rechazado_en IS NULL) AND (rechazado_por IS NULL) = (motivo_rechazo IS NULL)),
    ADD CONSTRAINT reembolsos_aprobado_o_rechazado CHECK (aprobado_por IS NULL OR rechazado_por IS NULL),
    ADD CONSTRAINT reembolsos_rechazador_distinto CHECK (rechazado_por IS NULL OR rechazado_por <> solicitado_por),
    ADD CONSTRAINT reembolsos_motivo_rechazo CHECK (motivo_rechazo IS NULL OR char_length(motivo_rechazo) BETWEEN 1 AND 500),
    ADD CONSTRAINT reembolsos_rechazado_por FOREIGN KEY (empresa_id, rechazado_por)
        REFERENCES usuarios.membresias (empresa_id, usuario_id);

GRANT UPDATE (rechazado_por, rechazado_en, motivo_rechazo) ON ventas.reembolsos TO crm_app;
