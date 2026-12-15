# Spec 009 · Tema de Keycloak con el diseño del CRM

**Estado:** en curso · **Fecha:** 2026-12-15 · **Rama:** `feature/tema-keycloak`

## Qué y por qué
Decidido por el dueño (en la sesión del frontend): el login del realm «crm» de Keycloak se ve con el diseño de la
pantalla `/ingresar` del CRM (`../crm-prototipo`, solo lectura), para que quien entre por Keycloak no sienta que sale
del producto. Es un tema de tipo `login` llamado `crm` en `deploy/local/keycloak/themes/crm/`.

## Decisiones tomadas
- **Extiende el tema `keycloak.v2`** (el predeterminado de 26.8.2) con `parent=keycloak.v2`: solo CSS, un logo y los
  textos en español. No se reescribe ninguna plantilla FreeMarker (el manual de Keycloak recomienda usar las
  integradas siempre que se pueda, porque las propias hay que rehacer en cada actualización).
- **Español:** el realm activa la internacionalización con `es` como único idioma, y el tema ajusta con
  `messages_es.properties` solo los textos del diseño (título, botón, etiquetas). El resto lo trae Keycloak.
- **Colores y radios** tomados de `src/app/globals.css` del frontend; **claro u oscuro** según `prefers-color-scheme`,
  oscuro por defecto. El tema fija `darkMode=false` para que Keycloak no agregue su propia clase oscura y mande solo
  este CSS.
- **Fondo simple:** degradado fijo en CSS (base `#050507`, cian `#00b4ff`, hielo `#7ff3ff`, oro `#fad85d`; claro:
  base `#f4f6fb`), sin JavaScript. En pantalla ancha ocupa la mitad derecha, como en `/ingresar`; en celular no se ve.
- **Sin red externa:** ni Google Fonts ni CDN. La tipografía es una pila de respaldo del sistema:
  `"Poppins", system-ui, sans-serif`.
- **Sin «accesos de demostración»:** son del prototipo y aquí no existen.

## Requisitos
1. **[009-R1]** El tema `crm` existe como tema `login` (`theme.properties` con `parent=keycloak.v2`) y el realm «crm»
   lo usa (`loginTheme`), con español como único idioma.
2. **[009-R2]** La página de login del cliente `crm-frontend` (Authorization Code + PKCE) responde 200, enlaza el CSS
   del tema y el servidor entrega ese CSS y el logo.
3. **[009-R3]** El HTML trae los textos del diseño: «Ingresa a tu cuenta», «Correo», «Contraseña», el botón
   «Ingresar», «¿Olvidaste tu contraseña?» y el botón para mostrar la contraseña.
4. **[009-R4]** Los colores salen de los valores del frontend y cambian con `prefers-color-scheme`; sin
   `<link>` ni `url(http…)` a ningún origen externo (se comprueba con `grep` sobre el tema).
5. **[009-R5]** Compose y `scripts/keycloak-prueba.sh` montan el tema en `/opt/keycloak/themes/crm`, de solo lectura.
6. **[009-R6]** El E2E (`scripts/e2e.sh`) comprueba que la página de login del realm devuelve 200 y enlaza el CSS del
   tema.

## Terminado
- `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` en 0.
- `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh` en 0, con la comprobación de 009-R6.
- Comprobación real contra Keycloak 26.8.2: `curl` a la página de login (con PKCE) y al CSS y al logo del tema; capturas
  claro y oscuro, escritorio y celular, en `target/tema-keycloak/` (con el navegador sin cabeza de Playwright).

## Pendientes del dueño (no los decidió el agente)
- **Recuperar contraseña:** `resetPasswordAllowed: true` muestra «¿Olvidaste tu contraseña?», pero el realm de prueba no
  tiene SMTP y no envía el correo. Configurar SMTP o dejarlo en `false` hasta tenerlo.
- **Tipografía:** empaquetar los archivos de Poppins e Inter (licencia SIL OFL 1.1) dentro del tema. Hoy se usa la
  pila de respaldo del sistema; sin empaquetarlas, el login no se ve con la misma letra que el CRM.
- **Fondo animado:** el de `/ingresar` es un sombreador animado (`fondo-animado.tsx`); aquí va el degradado fijo. Si
  se quiere la versión animada, se consulta con Ricardo (requeriría JavaScript propio en el tema).
- Texto «Mostrar»/«Ocultar» de la contraseña: Keycloak usa un botón con ícono (con etiqueta accesible en español).
  Igualar el texto exige copiar una plantilla FreeMarker.
- Subtítulo («Usa tu correo corporativo…») y firma «Renaser» en script: no se copiaron; necesitan plantilla o texto en CSS.

## Referencias
- Temas (estructura, `theme.properties`, `parent`, `styles`, despliegue en `themes/`, activación `loginTheme`): https://www.keycloak.org/ui-customization/themes
- Directorio de temas y plantillas integradas (README dentro de la imagen, `/opt/keycloak/themes/README.md`):
  «Themes within this directory do not require the build command»; en `start-dev` los temas no se cachean.
- Tema padre `keycloak.v2`: se leyó dentro de `org.keycloak.keycloak-themes-26.8.2.jar` de la imagen
  `quay.io/keycloak/keycloak:26.8.2` (`theme/keycloak.v2/login/theme.properties`, `template.ftl`, `login.ftl`, `field.ftl`);
  los mensajes en español, en `theme/base/login/messages/messages_es.properties`.
