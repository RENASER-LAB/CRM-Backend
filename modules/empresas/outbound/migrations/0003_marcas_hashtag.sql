-- Spec 012: el hashtag propio de cada marca, que el agente de publicaciones pone primero (#EscuelaRenaser). Decisión del
-- dueño el 2026-12-15. Opcional: una marca puede no tenerlo. El dominio (HashtagMarca) valida letras, números y _; aquí
-- la base asegura al menos la forma: un # y de 1 a 49 caracteres sin espacios ni otro #.
ALTER TABLE empresas.marcas
    ADD COLUMN hashtag text CONSTRAINT marcas_hashtag_forma CHECK (hashtag ~ '^#[^[:space:]#]{1,49}$');
