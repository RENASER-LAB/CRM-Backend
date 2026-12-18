# Prueba web con una sola API

La sesión del 18 de diciembre de 2026 usó el conjunto local del frontend `0bf29cc`, el binario de Rust `6e1cab1`, PostgreSQL 18 y Keycloak locales. Los siete guiones documentan recorridos con estado. No crean una empresa ni arrancan servicios.

## Preparación

- Apunta el frontend a la única API de ensayo. Debe responder en `http://localhost:3000/ingresar` y ofrecer el botón «Entrar». Usa un navegador de ensayo con cámara simulada y una pantalla de 1440 × 960 para el menú de Marketing.
- Usa una empresa de prueba con los cinco usuarios del realm local. Prepara el taller «Taller Maestro local», a Carla Prueba sin llegada con comprobante por revisar, el chat del curso de marzo y las oportunidades de Lucía Paredes y Marco Ríos. Para repetir el registro de la puerta, vuelve a partir de una base de ensayo sin esa llegada.
- Para Campañas, crea la cuenta publicitaria «Cuenta local Escuela» y la campaña «Escuela Diciembre» con una landing local. Para Marketing, deja una publicación entregada a un simulador con medición diaria y otra en revisión titulada «Un precio claro para tus clientes». Para Conexiones, registra desde el formulario de alta de Instagram la cuenta «Cuenta local Escuela» sin marca ni autorización externa. Esta última es una cuenta social distinta de la publicitaria.
- Mantén los proveedores externos simulados y el buzón local. Las cuentas y nombres de los guiones son de prueba. No uses datos de producción.

## Ejecución

Desde esta carpeta, elige un guion por sesión. Usa la contraseña local en `CLAVE` y el segundo factor vigente de la cuenta en `SEGUNDO`. Los registros de depuración pueden contener ambos. Guárdalos en una carpeta privada, fuera de git. No reutilices el mismo código para dos sesiones.

```bash
maestro test -p web --headless --screen-size 1440x960 \
  -e "CLAVE=$CLAVE" -e "SEGUNDO=$SEGUNDO" marketing.yaml
```

| Guion | Usuario | Resultado comprobado |
|---|---|---|
| marketing.yaml | mia | Perfil y métricas de la autora. Generación de contenido con archivo registrado para revisión. |
| equipo.yaml | luis | Biblioteca y métricas diarias del equipo. |
| gerencia.yaml | juan | Resumen, pagos, oportunidad, reportes y campañas. |
| campanas.yaml | luis | Cuenta publicitaria, listado y pasos de la campaña. |
| coordena.yaml | luis | Confirmación de la aprobación y calendario. Ejecutar una sola vez por pieza pendiente. |
| atencion.yaml | ana | Texto recuperado al volver al chat, comprobante y llegada. |
| conexion.yaml | rosa | Apertura de la cuenta sin autorización externa y relectura tras navegar a Usuarios. |

Las mutaciones de seguimiento, borrador y registro de cuenta se comprobaron además con Chromium y recarga. El guion de Conexiones parte de la cuenta ya creada. La prueba de chat comprueba el estado que devuelve el CRM. La entrega en WhatsApp queda fuera de este ensayo.
