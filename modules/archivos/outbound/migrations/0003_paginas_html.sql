-- Spec 024 (T0, B1): las páginas de una landing subidas a mano son HTML, así que `archivos` acepta `text/html` (la misma lista
-- que `TipoMime` del dominio). El zip (`application/zip`) entra con el bloque que lo usa (B2), no antes. Una migración fusionada
-- no se edita: se reemplaza el CHECK por otro con la lista nueva.
ALTER TABLE archivos.archivos DROP CONSTRAINT archivos_tipo_permitido;
ALTER TABLE archivos.archivos ADD CONSTRAINT archivos_tipo_permitido
    CHECK (tipo_mime IN ('image/png', 'image/jpeg', 'image/webp', 'video/mp4', 'text/html'));
