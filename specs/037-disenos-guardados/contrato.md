# Diseños del estudio

Recurso bajo `/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos`. Autenticación y permisos iguales a la lectura o generación de la 031.

- GET devuelve `{campana_id,version,edicion_id,datos:[{id,nombre,creado_en,en_edicion,publicado}]}`. La versión es la de la ficha. La edición es el identificador del archivo actual o null. Las fechas son RFC 3339. Los dos indicadores son independientes. Se ordena por fecha y luego por id, del más reciente al más antiguo.
- POST con `{version,edicion_id,nombre}` guarda el paquete generado en edición. Nombre recortado de 1 a 200 caracteres. Se rechaza una referencia obsoleta. Una captura repetida conserva la fila original.
- POST `/{diseno_id}/usar` con `{version,edicion_id}` recupera ese diseño de la misma campaña. Revisa compatibilidad y cambia la edición con control de concurrencia. Al confirmar la selección cambia la versión de la ficha. Las escrituras devuelven 204. Se vuelve a consultar tras el cambio.
- GET `/{diseno_id}/descargar?formato=html` o `?formato=zip` entrega la portada o el paquete. La vista previa usa el HTML en un marco aislado y sin conexiones de red. Ninguna ruta pública recibe identificadores de diseño.

## Compatibilidad con generaciones anteriores

Al entregar una generación, la auditoría de la campaña asocia el identificador del trabajo y del archivo con una huella del material utilizado. Guardar y usar vuelven a consultar por ese trabajo los datos de la campaña, la agenda, el precio y las autorizaciones de sus recursos. Una diferencia devuelve 409 y deja la edición intacta. La auditoría conserva la huella sin copiar textos ni formularios.

Una página generada antes de registrar estas huellas conserva las lecturas y descargas disponibles. Para archivarla como diseño hace falta volver a generarla. La captura se rechaza con 409 si falta la constancia verificable. La publicación anterior y los diseños guardados no se sustituyen al elegir una edición.

## Revisión de la edición

Al revisar o aprobar un diseño guardado, el servicio vuelve a verificar el material de la generación con los permisos del paso. Si varía la fecha, el precio o el permiso de un recurso, el servicio devuelve 409. Elegir de nuevo el mismo archivo crea otra edición. Una revisión o aprobación iniciada antes del cambio no se aplica a la nueva versión.
