# Datos y concurrencia

La configuración local asocia cada autoridad habilitada a una empresa y una marca. El pedido nunca elige los identificadores. El par `landings.dominio_url` y `ruta_url` es la asignación efectiva de una campaña. Cambiarlo deliberadamente exige las validaciones y la versión del PUT existente. El cambio surte efecto al confirmar el guardado. Un ajuste visual o una generación no mueven la dirección.

Una consulta limitada a la empresa obtiene el código, campaña, estado, producto y `archivo_aprobado_id`. Se comprueba empresa activa y marca del producto. Una ruta con dos interpretaciones no tiene destino. La lectura y entrega usan el mismo identificador de archivo. No se consulta una empresa alternativa si la primera no tiene coincidencia.

La comprobación de apertura solo se registra al entregar con éxito la portada de prueba, bajo una condición que comprueba la asignación y el archivo aprobado. Se reutiliza la auditoría de campañas y se evita repetir el cambio. La marca firmada y la autorización temporal de recursos no se guardan ni se imprimen. El registro utiliza el contrato y la idempotencia de la 024.

Cambiar explícitamente el dominio o la ruta invalida `abrio_en` y la fecha de verificación completa `publicada_en` de la landing. El producto conserva su campaña y su archivo aprobado. Si la campaña ya está publicada, ese archivo se sirve en la nueva dirección. En borrador la campaña no puede publicarse hasta abrir de nuevo la portada en la nueva ubicación. Un PUT con el mismo par conserva la comprobación.
