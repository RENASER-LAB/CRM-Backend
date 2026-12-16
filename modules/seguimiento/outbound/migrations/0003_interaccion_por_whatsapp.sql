-- Spec 018, decisión del dueño del 2026-12-16: además de la llamada, la nota y el correo, el equipo anota un WhatsApp. La llamada, el
-- correo y el WhatsApp marcan la primera atención; la nota no (lo decide el dominio, no la base).
ALTER TABLE seguimiento.interacciones DROP CONSTRAINT interacciones_tipo_check;
ALTER TABLE seguimiento.interacciones
    ADD CONSTRAINT interacciones_tipo_check CHECK (tipo IN ('llamada', 'nota', 'correo', 'whatsapp'));
