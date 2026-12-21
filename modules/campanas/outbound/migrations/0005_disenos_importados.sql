-- Todos los diseños guardados por 037 eran paquetes ZIP del generador.
ALTER TABLE campanas.landing_disenos
    ADD COLUMN origen text NOT NULL DEFAULT 'generador',
    ADD COLUMN formato text NOT NULL DEFAULT 'zip',
    ADD CONSTRAINT landing_disenos_tipo CHECK (
        (origen = 'generador' AND formato = 'zip') OR
        (origen = 'subida' AND formato IN ('html', 'zip'))
    );
