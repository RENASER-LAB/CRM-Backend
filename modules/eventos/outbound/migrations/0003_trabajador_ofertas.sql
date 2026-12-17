-- El trabajo que vence las ofertas de la lista de espera (020-E12) recorre las colas de todas las empresas para encontrar las
-- fechas con una oferta vencida que nadie atendió. Solo VE lista_espera, y solo en una transacción que fije
-- app.trabajador = 'eventos' (lo fija únicamente `OfertasVencidasPg`); no inserta ni actualiza nada con este permiso. El cambio
-- (ofrecer al siguiente) va después por la transacción de la empresa (`transaccion_de`), con la política por_empresa de siempre.
-- Es el mismo mecanismo de notificaciones.envios e ia.ia_trabajos. Sin tablas ni columnas nuevas.
CREATE POLICY del_trabajador_ver ON eventos.lista_espera FOR SELECT
    USING (current_setting('app.trabajador', true) = 'eventos');
