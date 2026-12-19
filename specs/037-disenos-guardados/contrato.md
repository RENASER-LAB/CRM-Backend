# Diseños del estudio

Recurso bajo `/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos`. Autenticación y permisos iguales a la lectura o generación de la 031.

- GET devuelve `{campana_id,version,edicion_id,datos:[{id,nombre,creado_en,en_edicion,publicado}]}`. La versión es la de la ficha. La edición es el identificador del archivo actual o null. Las fechas son RFC 3339. Los dos indicadores son independientes. Se ordena por fecha y luego por id, del más reciente al más antiguo.
- POST con `{version,edicion_id,nombre}` guarda el paquete generado en edición. Nombre recortado de 1 a 200 caracteres. Se rechaza una referencia obsoleta. Una captura repetida conserva la fila original.
- POST `/{diseno_id}/usar` con `{version,edicion_id}` recupera ese diseño de la misma campaña. Revisa compatibilidad y cambia la edición con control de concurrencia. Al confirmar la selección cambia la versión de la ficha. Las escrituras devuelven 204. Se vuelve a consultar tras el cambio.
- GET `/{diseno_id}/descargar?formato=html` o `?formato=zip` entrega la portada o el paquete. La vista previa usa el HTML en un marco aislado y sin conexiones de red. Ninguna ruta pública recibe identificadores de diseño.
