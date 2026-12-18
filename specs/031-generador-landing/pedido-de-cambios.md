# Generar el borrador de una landing desde Campañas

Ensayo del 18 de diciembre de 2026. Rama local `feature/generador-landing` sobre la API única `e91d5ce`. Versión de código verificada `c984cda`. El cambio queda para revisión del dueño, sin fusión ni publicación externa.

## Qué puede hacer el equipo

Coordinación o Administración de la empresa elige ponentes y fotos de su marca. Rust valida los permisos, prepara el trabajo, genera el paquete y permite leerlo con sesión. El archivo en edición se mantiene separado del aprobado. El receptor conserva el identificador del registro parcial al completarlo. La campaña de prueba usa el diseñador determinista y los canales locales.

## Evidencia del arnés

| Control | Resultado y comprobante |
| --- | --- |
| Revisión T012 | Revisor independiente. Verificó el aislamiento de claves por solicitante, la lectura de claves anteriores, la conciliación del recibo tras el último reintento, los WebP y los topes de ocho operaciones. Véase [evidencia de la pieza](evidencia.md). |
| Verificación T013 | `arnes correr` en verificar ejecutó `pesado.sh scripts/verificar.sh`. Salida 0 en 220 segundos. 2.029 pruebas y 40 repeticiones. `target/qa031/verificar-independiente.MC581y/terminal.log`, líneas 194–4512 y 10949. |
| E2E T010 y T013 | `pesado.sh arnes correr` ejecutó `scripts/e2e.sh`. Salida 0 en 482 segundos. 632 comprobaciones. `target/qa031/e2e-independiente.uaKhr7/terminal.log`, líneas 677–709 y 730–740. La bitácora del arnés registra ambos resultados en las líneas 7 y 8. |
| Registro | En PostgreSQL de prueba, sin consentimiento se rechazó el envío con 422. El parcial y el completo actualizaron un solo lead. Repetir el final conservó ese lead y una confirmación en cola. El formulario marcado como prueba no creó un lead. |
| Navegador T011 | En una copia de las 23 pantallas junto con las specs web 033 y 034, la compilación con Keycloak pasó 225 pruebas. Maestro Web completó generación, menú de empresa, entrada de plataforma y registro. En `target/qa-034/` se conservan los códigos cero de `generar.rc`, `menu.rc`, `general.rc`, `registro.rc` y `serie-publica.rc`. |
| Paquete y vista | Las cuatro huellas SHA-256 coincidieron. Se decodificaron las dos fotos, se probó el carrusel con teclado y toque y se validaron cuatro páginas a 390 y 1440 px. Se observó un solo tipo de entrada, el botón visible en la primera pantalla y la casilla inicialmente desmarcada. |
| Aprobación visual | Ricardo aprobó en local la entrada única con el precio del CRM y la casilla de consentimiento desmarcada en el primer paso. La aprobación se limita a esos dos cambios. La comparación completa muestra diferencias de secciones y longitud. |

El primer intento de preparar el registro después del navegador reutilizó el segundo factor y recibió 400 de Keycloak. No alcanzó a enviar una petición a la API. Se repitió únicamente esa preparación y el recorrido público con un código vigente. En el arnés web se documentó I-003. Los comprobantes depurados, las capturas y la comparación se conservan en `.arnes/evidencia/031/`. Los registros de autenticación y los enlaces de ensayo se mantienen fuera del pedido.

## Trazas y límites

El verificador comprobó el apagado y la ausencia de pánicos o errores imprevistos. Los 11 errores de correo provocados por ZAP coinciden con el tratamiento documentado en `scripts/e2e.sh:714`. ZAP indicó una alerta baja por el tipo de contenido JavaScript de `medicion.js` y una informativa de respuestas 4xx. No hubo alertas medias ni altas. El segundo ensayo de navegador no registró errores de servicio ni 5xx. Se retiraron sus servicios, su emisor y la base efímera.

La revisión del ZIP dentro del trabajador cubre la estructura. Los ensayos de navegador aquí descritos se ejecutaron por separado. Sigue pendiente la cobertura automática completa de 024-R18 y la equivalencia visual del resto del kit. Los bloques B3, B4 y B5 de la 024 se aprueban por separado. La integración definitiva depende de la fase 5. No se usaron proveedores reales ni se alteró la arquitectura.
