-- El generador entrega archivos de campaña empaquetados. Los tipos de B1 conservan su validez.
ALTER TABLE archivos.archivos DROP CONSTRAINT archivos_tipo_permitido;
ALTER TABLE archivos.archivos ADD CONSTRAINT archivos_tipo_permitido
    CHECK (tipo_mime IN ('image/png', 'image/jpeg', 'image/webp', 'video/mp4', 'text/html', 'application/zip'));
