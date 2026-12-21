# Revisión de B3 del 19 de diciembre de 2026

El revisor independiente de T5 revisó el conjunto desde `312f090`. Confirmó las correcciones en `c3a8145` y el control `git diff --check f82d319..c3a8145` terminó con salida 0.

| Hallazgo | Cambio | Prueba |
| --- | --- | --- |
| Una página podía aportar consentimiento para un aviso de Lead Ads. | `5e81695` exige un formulario sin archivo y `cd95e1b` exige campaña publicada. | `modules/campanas/outbound/tests/pixel_aprobacion.rs:150` compara página, cuestionario, borrador, publicación y cierre. |
| El identificador de marca reemplazaba al de canal en la resolución inicial. | `17d5110` limita el resultado a empresa y canal tras la firma. | `modules/webhooks/outbound/tests/cola_pg/avisos.rs:19` comprueba ambos identificadores. |
| Un Pixel de otra marca podía acreditar una página. | `f82d319` valida la marca del producto en lectura manual y periódica. | `modules/anuncios/outbound/tests/pixel_pg.rs:315` comprueba el rechazo antes de reservar. |
| Con el simulador apagado, se podía intentar una comprobación de Pixel. | `1a32a30` impide la escritura incluso con sesión y página aprobada. | `apps/api/tests/campanas.rs` espera 503. |
| Una caída entre dos confirmaciones podía dejar el aviso detenido. | `792dc64` despierta los avisos dentro de la transacción de la campaña. `8198692` cubre al trabajador que estaba procesando el aviso. | `modules/webhooks/outbound/tests/cola_pg/avisos.rs:180` comprueba la reversión y el cruce. |
| Cambiar el Pixel predeterminado podía redirigir un evento pendiente. | `c3a8145` conserva el destino efectivo, comprueba la coincidencia antes de entregar y completa el doble de pruebas. | `apps/api/tests/campanas.rs` y `apps/api/tests/conversiones_meta.rs` comprueban el cambio y la ausencia de destino. |

Las filas anteriores a B3 sin cuenta o Pixel verificables se cierran con `sin_destino` y se vacía su contenido. Se evita enviar los identificadores de un registro antiguo al destino actual por suposición.

## Comprobaciones de contraste en carpetas separadas

- Eliminar el control de firma hizo fallar la prueba que exige rechazar el aviso antes de localizar una empresa. La comprobación pasó al restaurarlo.
- Desactivar la seguridad por fila en la base desechable hizo visible una integración ajena. La comprobación falló y pasó al restablecer la política.
- El cruce de una declaración con una reserva en curso falló antes de comprobar la versión de la fila. Se verificó de nuevo con el tratamiento del cruce.
- Al retirar por separado los controles de hash de contacto, Pixel y credencial, falló la prueba correspondiente.

## Dependencias de las pruebas de integración

El primer paso por el verificador completo detectó una dependencia de prueba de captación hacia la aplicación de webhooks. En `6f828e9` se trasladó el mismo archivo de pruebas, sin cambios de contenido, a la raíz de composición de la API. T5 confirmó que la selección de dependencias respeta el límite entre módulos. El cambio afecta solo las pruebas.
