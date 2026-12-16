# Datos de la spec 012

## `topes-renaser.sql`

Carga los topes de hashtags y de caracteres que hoy usa n8n para Renaser, por red y formato (spec 012, aclarado 17). Son
datos de la empresa, no una migración: después los cambia el cliente.

| Formato | Instagram | Facebook | TikTok |
|---|---|---|---|
| carrusel e imagen | 10 hashtags, 2200 caracteres | 15, 5000 | 5, 4000 |
| flyer | 5, 2200 | 3, 5000 | 5, 4000 |

Se inserta una fila en `publicaciones.reglas_red` por cada marca **activa** de la empresa (9 por marca).

```bash
psql "$URL_CRM_APP" -v ON_ERROR_STOP=1 -v empresa_id=<uuid de la empresa> \
  -f specs/012-agente-publicaciones/datos/topes-renaser.sql
```

- `URL_CRM_APP` es la conexión del usuario **`crm_app`** (el de la aplicación, no superusuario). El script fija
  `app.empresa_id` para la seguridad por fila; con un superusuario se saltaría y no probaría nada.
- Antes deben estar migrados `empresas`, `archivos` y `publicaciones`.
- Se puede repetir: `ON CONFLICT DO NOTHING` no pisa lo que el cliente ya cambió, y una marca nueva se completa al
  volver a correrlo.
- Al final imprime cuántos topes tiene cada marca activa.
- Local y pruebas: base de `scripts/bd-prueba.sh`. Contra la base real, solo con la aprobación del dueño.
