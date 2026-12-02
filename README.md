# NetScope

Monitor local de redes autorizadas para macOS y Windows. Incluye descubrimiento pasivo ARP en macOS, monitoreo, persistencia SQLite, alertas y una interfaz de escritorio inicial. Consulta el [plan de trabajo](docs/PLAN_TRABAJO.md) para conocer el estado y los próximos pasos.

## Verificación

Con Rust estable, Cargo, rustfmt, Clippy y un compilador C disponibles, descargue primero las dependencias del lockfile con `cargo fetch --locked`. Después ejecute sin conexión:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
cargo test --workspace --offline --locked
```

Las pruebas usan datos simulados y conexiones de loopback local; no requieren acceso a redes externas. En algunos entornos restringidos, las pruebas de loopback necesitan que se habilite el acceso local. SQLite se compila desde el código incluido por la dependencia de Rust.

### Ventana de alertas

La pantalla de escritorio permite crear una base SQLite nueva o abrir una existente, crear redes privadas y consultar o reconocer las alertas de su buzón persistente. La lista se actualiza cada diez segundos mientras se muestra la primera página y también puede actualizarse manualmente. Abrir la pantalla recupera un lote de hasta 1000 alertas pendientes; se puede volver a actualizar para procesar más. El reconocimiento se conserva en la base al reiniciar.

Con Rust y las dependencias descargadas, desde la raíz del proyecto:

```sh
cargo run --offline --locked -p netscope-desktop
```

Use «Crear base» o «Elegir archivo». Seleccione una interfaz IPv4 privada e introduzca un CIDR contenido en su subred para crear una red. En macOS, «Preparar descubrimiento» revisa pasivamente la caché ARP; las entradas pueden ser antiguas y la caché puede estar vacía. También puede agregar una dirección manualmente sin emitir tráfico; no se presenta como un dispositivo observado. Seleccione destinos y métodos para preparar el monitoreo. Cada trabajo muestra un resumen y exige escribir `SI` antes de empezar. «Detener trabajo» solicita la cancelación y conserva los resultados parciales. Al cerrar la ventana se solicita detener el trabajo activo.

Al abrir una base, NetScope adquiere un bloqueo entre instancias compatibles y marca como interrumpidos los trabajos que quedaron activos, sin reiniciarlos ni borrar sus resultados. El archivo `*.netscope.lock` permanece junto a la base y no debe eliminarse mientras esté abierta. El bloqueo no coordina aplicaciones externas ni versiones anteriores que no lo implementen.

Solo sondee dispositivos y rangos para los que tenga autorización. En Windows el adaptador de monitoreo implementa TCP con un puerto autorizado; ICMP y el descubrimiento ARP reales aún no están disponibles. El 1 de diciembre de 2026 pasaron las pruebas nativas Windows GNU, incluida TCP con loopback, y se verificó la ventana con adaptadores ficticios y SQLite real. Esto no acredita sondeos en interfaces físicas, empaquetado ni firma. En macOS, las pruebas de los adaptadores utilizan loopback y pueden necesitar que el entorno permita conexiones locales.

### Comprobación adicional en macOS

Copie al Mac el proyecto con todos los cambios locales, incluidos los archivos que Git aún muestra como no rastreados. Un clon del repositorio remoto solo contendrá los cambios que se hayan publicado.

Desde la raíz del proyecto, con Rust estable, Cargo, rustfmt y Clippy disponibles, registre el entorno y ejecute:

```sh
uname -sm
rustc --version
cargo --version
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
cargo test --workspace --offline --locked
cargo run --offline --locked -p netscope-cli
```

La última orden ejecuta la demostración con fixtures. Las pruebas del adaptador utilizan salidas sintéticas y no consultan las interfaces ni la caché ARP del equipo. Anote los resultados reales en `docs/STATUS.md`, incluido cualquier fallo. La lectura pasiva de ARP es una comprobación separada y requiere una sesión autorizada.

Para ejecutar el descubrimiento simulado use `cargo run --offline --locked -p netscope-cli`. La CLI utiliza fixtures incluidos y acepta Enter para cancelar.

En macOS, `cargo run --offline --locked -p netscope-cli -- macos en0 192.168.1.5 192.168.1.0/24` solicita confirmación antes de leer la caché ARP de forma pasiva. Sustituya interfaz, dirección y CIDR por los de la sesión autorizada. Enter cancela el procesamiento. Las entradas de la caché pueden ser antiguas.

El procesamiento secuencial limita la tasa a entre 1 y 20 destinos por segundo y conserva resultados parciales al cancelar. El adaptador macOS lee una instantánea ARP y comprueba la interfaz antes y después de la lectura y antes de publicar resultados. Los sondeos activos requieren un contrato por destino con cancelación y límites aplicados a cada operación.

La fase 0 inventaría el entorno y documenta el alcance y las amenazas. La fase 1 define el dominio y valida los CIDR. La fase 2 incorpora descubrimiento simulado y lectura pasiva de vecinos en macOS.

```text
NetScope/
  Cargo.toml
  Cargo.lock
  crates/
    domain/        # Tipos, política CIDR y pruebas
    application/   # Autorización, monitoreo y alertas
    network/       # Adaptadores y pruebas de red
    storage/       # Persistencia y migraciones SQLite
    desktop/       # Aplicación Tauri e interfaz
    cli/           # CLI y fixtures
    windows-bridge/ # Integración específica de Windows
  docs/
  .github/workflows/rust.yml
```

Consulta la [guía para agentes](AGENTS.md), el [plan de trabajo](docs/PLAN_TRABAJO.md), la [especificación](02_monitor_redes_especificacion_codex.md), el [modelo de amenazas](docs/threat-model.md) y el [estado de verificación](docs/STATUS.md).

Las herramientas opcionales para explorar el proyecto se documentan en [Herramientas locales](docs/HERRAMIENTAS.md).

### Prueba simulada de interfaz

Con Node 24 y npm, instala las dependencias de prueba locales y ejecuta:

```sh
npm ci --prefix crates/desktop/ui-tests --ignore-scripts --no-audit --no-fund
node --test crates/desktop/ui-tests/flow.test.cjs crates/desktop/ui-tests/inventory.test.cjs
```

La prueba simula los comandos Tauri; no inicia el motor Rust ni envía tráfico de red.

### Ventana Tauri con motor simulado

Para desarrollar sin acceder a la red, compila la aplicación con `cargo build -p netscope-desktop --features simulated-ui --offline --locked`. Esta compilación muestra «SIMULACIÓN · SIN TRÁFICO», ofrece únicamente la interfaz ficticia `fixture · 10.0.0.1/24` y utiliza descubrimiento y respuestas ficticias con el motor y SQLite reales. Usa una base de prueba separada. La compilación normal, sin la característica `simulated-ui`, utiliza los adaptadores de la plataforma y requiere autorización explícita para cada trabajo.

En Windows, el [entorno Rust portátil](docs/HERRAMIENTAS.md#rust-portátil-en-windows--1-de-diciembre-de-2026) se activa en PowerShell con `. ./tools/windows-env.ps1`. El modo simulado admite descubrimiento e ICMP/TCP ficticios también en Windows; las restricciones de ARP e ICMP del adaptador real se mantienen. Ejecuta además `cargo test -p netscope-desktop --features simulated-ui --offline --locked` para verificar el recorrido del adaptador simulado con SQLite.

La configuración de monitoreo se guarda en la base abierta y se aplica a la siguiente autorización; editarla no reinicia un trabajo.

La concurrencia se configura entre 1 y 32 sondeos simultáneos y sigue sujeta al límite de tasa. La retención se guarda por base: 0 conserva todos los sondeos; un valor positivo elimina los sondeos más antiguos de toda la base al iniciar un monitoreo autorizado. Se conservan inventario, eventos y rachas. La pantalla muestra esta consecuencia antes de autorizar.

La exportación CSV incluye los sondeos conservados de la red elegida en el rango indicado, con horas locales y límite final exclusivo. Elige un nombre que no exista; la aplicación no sobrescribe archivos. Los campos se escapan para su uso en hojas de cálculo.
