# Herramientas locales de desarrollo

Esta preparación es opcional y no es una dependencia de ejecución de NetScope. No modifica Rust, Python, Node ni Codex globales.

## Rust portátil en Windows · 1 de diciembre de 2026

Se preparó `.tools/rust/` con una copia de Rust/Cargo 1.100.0 para `x86_64-pc-windows-gnu`, rustfmt y Clippy, recuperados de la toolchain temporal existente en `%TEMP%/netscope-rustup`. La caché de Cargo también se copió y completó con `cargo fetch --locked`. No se usa la carpeta de proxies rustup copiada: los ejecutables se invocan desde la toolchain directamente.

El compilador C, enlazador y compilador de recursos están en `.tools/rust/w64devkit/`: [w64devkit 2.11.0, publicación oficial](https://github.com/skeeto/w64devkit/releases/tag/v2.11.0), GCC 16.2.0. Se verificó el archivo `w64devkit-x64-2.11.0.7z.exe` contra el SHA256 de la publicación: `54c2bb9962e8a30c8270e34c5efc3d5fee579f53087fa7d435b95fbba2af7b2b`. El autoextraíble se descomprimió solo bajo `.tools/rust`. Las herramientas y cachés están excluidas de Git.

En una terminal PowerShell abierta en la raíz:

```powershell
. ./tools/windows-env.ps1
rustc -Vv
cargo --version
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --offline --locked -- -D warnings
cargo test --workspace --offline --locked
cargo test -p netscope-desktop --features simulated-ui --offline --locked
cargo build -p netscope-desktop --features simulated-ui --offline --locked
```

El script solo cambia variables de ese proceso: PATH, CARGO_HOME, compilador/enlazador GNU y `RUSTFLAGS=-C link-self-contained=yes`. Esta última opción selecciona las bibliotecas CRT y de desenrollado que incluye Rust; sin ella el primer enlace falló por `libgcc_eh`. Un intento previo con LLVM-MinGW tampoco encontró las bibliotecas GCC; no se utiliza en el entorno final. Cierra la terminal para descartar sus variables. No se cambió el PATH del usuario, el registro, ni se instaló Visual Studio.

En otra máquina hay que restaurar las herramientas: `.tools` no se transfiere mediante Git. Usa el [instalador oficial de rustup](https://rust-lang.github.io/rustup/installation/other.html), verifica su SHA256 y configura `RUSTUP_HOME` y `CARGO_HOME` en carpetas del proyecto antes de ejecutarlo con `--no-modify-path --default-host x86_64-pc-windows-gnu --default-toolchain 1.100.0 --profile minimal --component rustfmt,clippy`. Copia la toolchain resultante a `.tools/rust/toolchain`, conserva los paquetes en `.tools/rust/cargo` sin proxies rustup en su subcarpeta `bin`, y extrae la versión verificada de w64devkit en `.tools/rust`. La preparación de esta sesión reutilizó Rust existente; no se ensayó esa restauración desde cero.

La aplicación simulada requiere WebView2; se detectó la versión instalada 158.0.4370.45. GNU portátil es el entorno de desarrollo comprobado aquí; no acredita empaquetado, firma ni la ruta MSVC recomendada por los [prerrequisitos de Tauri](https://v2.tauri.app/start/prerequisites/).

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
