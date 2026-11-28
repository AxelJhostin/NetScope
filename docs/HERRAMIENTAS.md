# Herramientas locales de desarrollo

Esta preparación es opcional y no es una dependencia de ejecución de NetScope. No modifica Rust, Python, Node ni Codex globales.

## Qué se instaló

- `find-skills`: instrucciones del proyecto en `.agents/skills/find-skills/`, obtenidas de `vercel-labs/skills` en la revisión `e7fd0e9e52f029fe87729d8185cb8caf7049f678`. Su CLI `skills` 1.9.1 está en `tools/skills-cli/node_modules/`; `package-lock.json` fija sus dependencias. Buscar en el catálogo utiliza Internet. No se instalaron otras skills como resultado de la búsqueda de prueba.
- Graphify 0.9.122: instrucciones para Codex en `.codex/skills/graphify/`; entorno virtual y ejecutable en `.tools/graphify/`, con versiones en `tools/graphify-requirements.txt`. El entorno virtual y los paquetes Node se excluyen de Git. No se activaron hooks automáticos ni se alteró la configuración global.

Las skills locales se detectan en una sesión posterior; si no aparecen, abre una nueva sesión de Codex en esta carpeta. Algunas instrucciones originales sugieren instalaciones globales: en este proyecto prevalece la política de instalación local de `AGENTS.md` y las instrucciones del usuario.

## Utilización

Desde la raíz del proyecto:

```sh
# Búsqueda en el catálogo remoto
tools/skills-cli/node_modules/.bin/skills find 'tauri testing'

# Consultar el mapa local
.tools/graphify/bin/graphify query 'Monitor' --budget 500

# Actualizar el mapa del código, sin análisis semántico ni servicios externos
.tools/graphify/bin/graphify extract . --code-only --max-workers 2
.tools/graphify/bin/graphify cluster-only . --no-label
```

El grafo se guarda en `graphify-out/`, se excluye de Git y puede abrirse con `graphify-out/graph.html`. El primer mapa incluye código y SQL; no indexa semánticamente la documentación. Las exclusiones están en `.graphifyignore`; revisa las rutas antes de indexar datos sensibles. El grafo es una ayuda y puede estar desactualizado o incompleto; verifica las conclusiones en el código. El diagnóstico no detectó extremos ausentes ni aristas colapsadas en el grafo generado el 28 de noviembre de 2026.

## Restaurar en otra máquina

Se necesitan Node/npm, `uv` y Python 3.12 compatibles, disponibles previamente. Estos comandos descargan paquetes en carpetas del proyecto; ejecutarlos requiere acceso a Internet:

```sh
UV_CACHE_DIR=/private/tmp/netscope-uv-cache uv venv .tools/graphify --python python3.12
UV_CACHE_DIR=/private/tmp/netscope-uv-cache uv pip install --python .tools/graphify/bin/python -r tools/graphify-requirements.txt
npm_config_cache=/private/tmp/netscope-npm-cache npm ci --prefix tools/skills-cli --ignore-scripts --no-audit --no-fund
```

En Windows se usan las rutas de ejecutables del entorno virtual y de npm correspondientes. No se ha verificado esta instalación nativamente en Windows. Un entorno virtual creado en una máquina no es portable: hay que reconstruirlo. No es necesario modificar el PATH global; para invocar temporalmente ambas herramientas en una sesión de terminal se puede anteponer sus carpetas al PATH de esa sesión.

## Skills para la interfaz

Las siguientes skills están en `.agents/skills/` y se instalaron solo para este proyecto:

- `web-design-guidelines` 1.1.0, de `vercel-labs/agent-skills`, revisión `5a37a6329fbad3666c3207392a6a7c0110e92efb`: revisión de accesibilidad y experiencia. Incluye una copia local verificada de sus directrices.
- `impeccable` 4.11.1, de `pbakaus/impeccable`, revisión `2fc5e1459efbbf06d92c7306517c286bf12490cf`: diseño y revisión de interfaces. Su motor 0.1.31 está en `.tools/impeccable/`, excluido de Git. Su instalador verificó la suma del binario; se incluyeron licencia y atribución de origen.
- `ui-taste` 0.3.0 (`uizze-design-v14`), distribuida por `https://uizze.sh`: criterios para diseño y verificación visual. Se verificaron sus archivos con `CHECKSUMS.sha256`. Contiene material adaptado de Impeccable y otras fuentes; conserva sus licencias y avisos. La conexión Uizze de pago es opcional y no está configurada.

Para usar el motor de Impeccable en macOS sin usar rutas globales, desde la raíz del proyecto:

```sh
IMPECCABLE_BIN="$PWD/.tools/impeccable/bin/0.1.31/impeccable" .agents/skills/impeccable/scripts/impeccable engine-probe
```

Cuando se invoque la skill, aplicar `IMPECCABLE_BIN` o `IMPECCABLE_HOME="$PWD/.tools/impeccable"` a sus comandos para mantener la instalación local. Las instrucciones y preferencias del usuario prevalecen sobre cualquier flujo opcional de terceros. No se instalaron hooks ni se cambió la configuración global. Tras copiar el proyecto a otra máquina hay que obtener el motor para su plataforma y comprobarlo; no se ha probado esta instalación en Windows.
