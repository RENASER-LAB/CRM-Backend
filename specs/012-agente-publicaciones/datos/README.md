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

## `importar-biblioteca.sh`

Pasa la biblioteca de n8n (tablas `source_item` y `source_chunk`) a `ia.documentos` y `ia.documento_fragmentos` de una
empresa, para que el agente investigue en ella (spec 012, T7; aclarado P5). La búsqueda usa el texto completo de
PostgreSQL en español; **no se importan los embeddings** (el CRM no tiene modelo ni dimensión decididos).

> **La corrida real contra la base de n8n la autoriza el dueño.** El script se probó solo con tablas de mentira en una
> base desechable (`modules/ia/outbound/tests/importacion_biblioteca.rs`). Antes de la real: `--simular`.

```bash
URL_N8N=<base de n8n> URL_CRM_APP=<base del CRM como crm_app> \
MARCAS_POR_CUENTA="kellin_merma=<uuid marca>,escuela_renaser=<uuid marca>" \
  specs/012-agente-publicaciones/datos/importar-biblioteca.sh <uuid de la empresa> [--simular] [--publicadas]
```

| Qué | Cómo |
|---|---|
| `URL_N8N` | La base de n8n. Solo se **lee**: la sesión corre con `default_transaction_read_only = on`. |
| `URL_CRM_APP` | El CRM con el usuario **`crm_app`**, no superusuario: el script fija `app.empresa_id` y rige la seguridad por fila. Antes deben estar migrados `empresas` e `ia` (0002). |
| `MARCAS_POR_CUENTA` | Opcional. A qué marca va cada `account_hint` de n8n. Sin mapa (o con una cuenta sin marca), el documento queda **común** a toda la empresa. Una marca de otra empresa hace fallar todo. |
| `--simular` | Hace todo y deshace al final. Muestra cuántos documentos y fragmentos entrarían. |
| `--publicadas` | Anota qué fuentes ya usó cada marca según `known_published_source` de n8n (migración 033: marca y fuente). La cuenta de n8n pasa a marca con `MARCAS_POR_CUENTA`; una cuenta sin marca no se puede anotar y se cuenta como omitida. Esa fuente deja de servirle **solo a esa marca**. |
| `PSQL` | El cliente. Por defecto `psql`; sin él instalado: `PSQL="docker run --rm -i --network host postgres:18 psql"`. |

- Qué entra: cada `source_item` **con fragmentos**. `origen` = `n8n:<id>`, `titulo` = `title`, `tema` = `theme`, `enlace` =
  `media_url` (o `transcript_url`) y el estado: `INDEXED` pasa a `listo`, `PENDING` a `procesando` y el resto a `fallido`.
  Solo los `listo` se buscan. Cada `source_chunk` pasa a un fragmento (`orden` = `idx`, `texto` = `content`).
- **Se puede repetir.** Lo ya importado no se duplica ni se pisa (clave única `empresa + origen` y `documento + orden`);
  un fragmento nuevo en n8n entra solo. Lo hace en una sola transacción: si algo falla, no queda nada a medias.
- Se omiten (y se cuentan) los fragmentos vacíos o de más de 20000 caracteres, que la tabla no admite.
- Al terminar imprime: documentos nuevos, fragmentos nuevos, omitidos, fuentes marcadas como usadas y usos omitidos.
- Los archivos intermedios van a una carpeta temporal privada que se borra sola; las URL nunca se imprimen (aun así, en
  la máquina de otra persona las URL con clave se ven en la lista de procesos mientras corre).
