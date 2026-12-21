# Fuentes de las skills de Studios

Las seis skills (`director`, `reels`, `meta_ads`, `tiktok`, `cine` y `testimonio`) y `_comun.md` están escritas en español para
elegir y ordenar cortes de un video ya grabado. No se copió ningún fragmento de los repositorios de abajo. Solo se tomaron
ideas de método, leyendo su texto como dato (sin ejecutar ni instalar nada de ellos):

- Gancho en los primeros 1 a 3 segundos, con formas de apertura (resultado primero, pregunta abierta, cifra concreta, historia
  empezada) y final que reengancha: repositorio `sergebulaev/tiktok-skills`, skill `tt-hook-scripter` (licencia MIT,
  Copyright (c) 2026 Sergey Bulaev). https://github.com/sergebulaev/tiktok-skills
- Estructura de anuncio en video (gancho, problema, prueba, llamado a la acción) y reglas de claridad: repositorio
  `coreyhaines31/marketingskills`, skills `ad-creative` y `video` (licencia MIT, Copyright (c) 2025 Corey Haines).
  https://github.com/coreyhaines31/marketingskills
- Dirección de tiempo y ritmo (escalada, giro, respiro antes del remate, una acción por plano): repositorio
  `AustinZ21/cinematic-skills`, skill `shot-director` (licencia MIT, Copyright (c) 2026 AustinZ21).
  https://github.com/AustinZ21/cinematic-skills

## Skills del dueño (Renaser)
Tres skills propias del dueño, adaptadas a lo que hace el agente de Studios (elegir y ordenar tramos de videos ya grabados a partir de
la transcripción y los tiempos; no escribe guion, no genera imágenes ni usa HeyGen). Se tomó su texto, con permiso del dueño:
- `guiones-testimonios-renaser` → skill `testimonio`: el gancho es el resultado más llamativo y verdadero; después el problema o el miedo
  con las emociones que la persona expresa, cómo lo superó en Escuela Renaser, lo que consiguió y el llamado a la acción; unos 30 s
  (75 a 80 palabras); solo nombre de pila; nada de cifras o hechos que no se digan en el material; y la apertura fija «Estos son algunos
  resultados de aprendices en Renaser.» como texto de pantalla que se agrega después, fuera del alcance del agente. **No se incorporó**
  `references/yahaira_top.md` (son transcripciones de videos de una tercera persona).
- `editar-video` → skill `reels`: quitar pausas y muletillas dentro de los tramos (el equivalente de sus cortes de silencios), con unos
  150 a 200 ms de colchón para que los cortes no se sientan bruscos. No se tomó nada de herramientas, subtítulos ni comandos.
- `guionista-renaser` → skills `director` y `meta_ads`: el golpe inicial, la excusa de quien mira, la puerta dentro de RENASER, el eco del
  inicio al final, RENASER no es el héroe ni una terapia, nada de prometer recuperar la inversión y, en Meta, hablar del personaje y no
  señalar a quien mira. No se tomó la escritura de guion, las escenas ni los prompts de imagen.
La corrección de nombres propios en los subtítulos (RENASER, Kelin, Darren, Paraíso RENASER, Arequipa) no está en las skills: queda como
un glosario por marca en el perfil creativo (ver «Fuera de esta spec» de la spec 041).

Si en el futuro se copia un fragmento de alguno, hay que conservar su aviso de licencia MIT junto al fragmento.

## Estado de las skills
Las seis están marcadas `aprobada` en su encabezado para que el flujo completo funcione en desarrollo; **la aprobación real es
del dueño** al revisar el PR. Una skill `experimental` no se entrega a producción (041-R13).
