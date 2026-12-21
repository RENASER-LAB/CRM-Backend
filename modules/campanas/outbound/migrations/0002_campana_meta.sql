-- Un aviso de Lead Ads nunca debe elegir arbitrariamente entre dos campañas de la misma empresa.
CREATE UNIQUE INDEX campanas_meta_unica ON campanas.campanas (empresa_id, id_externo)
    WHERE id_externo IS NOT NULL;
