# NetScope

Proyecto de monitor local de redes para Windows y macOS. Incluye el dominio IPv4, descubrimiento con fixtures y un adaptador de lectura pasiva ARP para macOS.

## Verificación

Con Rust estable, Cargo, rustfmt, Clippy y un compilador C disponibles, descargue primero las dependencias del lockfile con `cargo fetch --locked`. Después ejecute sin conexión:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
cargo test --workspace --offline --locked
```

Las pruebas usan datos simulados y conexiones de loopback local; no requieren acceso a redes externas ni privilegios elevados. SQLite se compila desde el código incluido por la dependencia de Rust.

### Ventana de alertas

La pantalla de escritorio permite crear una base SQLite nueva o abrir una existente, crear redes privadas y consultar o reconocer las alertas de su buzón persistente. La lista se actualiza cada diez segundos mientras se muestra la primera página y también puede actualizarse manualmente. Abrir la pantalla recupera un lote de hasta 1000 alertas pendientes; se puede volver a actualizar para procesar más. El reconocimiento se conserva en la base al reiniciar.

Con Rust y las dependencias descargadas, desde la raíz del proyecto:

```sh
cargo run --offline --locked -p netscope-desktop
```

Use «Crear base» o «Elegir archivo». Seleccione una interfaz IPv4 privada e introduzca un CIDR contenido en su subred para crear una red. En macOS, «Preparar descubrimiento» revisa pasivamente la caché ARP; las entradas pueden ser antiguas y la caché puede estar vacía. También puede agregar una dirección manualmente sin emitir tráfico; no se presenta como un dispositivo observado. Seleccione destinos y métodos para preparar el monitoreo. Cada trabajo muestra un resumen y exige escribir `SI` antes de empezar. «Detener trabajo» solicita la cancelación y conserva los resultados parciales. Al cerrar la ventana se solicita detener el trabajo activo.

Al abrir una base, NetScope adquiere un bloqueo entre instancias compatibles y marca como interrumpidos los trabajos que quedaron activos, sin reiniciarlos ni borrar sus resultados. El archivo `*.netscope.lock` permanece junto a la base y no debe eliminarse mientras esté abierta. El bloqueo no coordina aplicaciones externas ni versiones anteriores que no lo implementen.

Solo sondee dispositivos y rangos para los que tenga autorización. En Windows el adaptador de monitoreo implementa TCP con un puerto autorizado; ICMP y el descubrimiento ARP aún no están disponibles. El código y sus pruebas se comprobaron mediante compilación cruzada, pero falta ejecutarlos de forma nativa en Windows. En macOS, las pruebas de los adaptadores utilizan loopback y pueden necesitar que el entorno permita conexiones locales.

### Comprobación pendiente en macOS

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
    application/   # Puertos para reloj y observaciones
    network/       # Adaptador simulado y prueba con fixtures
    storage/       # Persistencia SQLite en construcción
  docs/
  .github/workflows/rust.yml
```

Consulta la [especificación](02_monitor_redes_especificacion_codex.md), el [modelo de amenazas](docs/threat-model.md) y el [estado de verificación](docs/STATUS.md).
