-- Spec 018, decisión del dueño del 2026-12-16: mientras un contacto tenga una oportunidad abierta (que no sea `cliente` ni `perdido`)
-- en una marca, no se crea otra. Lo hace cumplir la base, no solo el código: un índice único parcial también aguanta dos pedidos a
-- la vez (uno gana, el otro recibe la violación y responde 409 con el id de la existente) y rechaza reabrir una cerrada si ya hay
-- otra abierta de esa persona y marca. Cerrar libera el lugar. Si una base ya tuviera duplicados abiertos, esta migración falla y
-- hay que cerrar uno antes de aplicarla.
CREATE UNIQUE INDEX oportunidades_una_abierta_por_marca
    ON seguimiento.oportunidades (empresa_id, contacto_id, marca_id)
    WHERE etapa NOT IN ('cliente', 'perdido');
