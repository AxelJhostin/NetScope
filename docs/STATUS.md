# Estado de NetScope

## Fase 0 · Entorno y diseño

- 27 de noviembre de 2026. Windows x64, compilación 10.0.26300. Git 2.56.1.windows.1, Node.js 26.13.1 y npm 11.20.0 detectados. Rust, Cargo y rustup no estaban disponibles al iniciar.
- Se inicializó un repositorio Git local. El README documenta cómo reproducir las comprobaciones. El ADR 0001 registra la estructura y la política de alcance. El modelo de amenazas cubre los límites de confianza y los controles aplicables a esta fase.
- Se añadió CI para Windows y macOS. La matriz remota queda pendiente de ejecución. Tauri y sus requisitos de plataforma se verificarán cuando se integre el escritorio. [Requisitos oficiales de Tauri 2](https://v2.tauri.app/start/prerequisites/)

## Fase 1 · Workspace y dominio

- Workspace con tres crates y sin dependencias externas. El dominio contiene el alcance IPv4, dispositivos, observaciones, resultados de sondeo y estados de trabajo.
- Se verificaron CIDR inválido, límite de 256 direcciones, RFC1918, contención, `/31`, `/32`, exclusión de extremos y metadatos de interfaz inválidos. La prueba del adaptador usa un reloj fijo y verifica el filtrado y la conservación de datos opcionales.
- No se realizaron escaneos de red. La autorización de alcance en sesión, la combinación de estados y la persistencia de trabajos están especificadas para sus fases posteriores.

## Verificación local

Rust y Cargo 1.100.0, host `x86_64-pc-windows-gnu`, con toolchain temporal y sin cambios globales.

| Comando | Resultado |
|---|---|
| `cargo generate-lockfile --offline` | Correcto |
| `cargo fmt --all -- --check` | Correcto |
| `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | Correcto |
| `cargo test --workspace --offline --locked` | 18 pruebas aprobadas, 0 fallos |
| `cargo check --workspace --all-targets --offline --locked` con cfg macOS forzada | Correcto en Windows; no sustituye compilación nativa macOS |
| `cargo run --offline --locked -p netscope-cli` | Finalizó y mostró los dos fixtures |

## Fase 2 · Descubrimiento simulado

- Se añadió una CLI de fixtures, cancelación cooperativa y procesamiento secuencial con tasa limitada entre 1 y 20 destinos por segundo. Las pruebas verifican límites y resultados parciales ante cancelación.
- La separación entre dominio, aplicación, adaptador y CLI facilita sustituir componentes y ampliar las pruebas. CI ejecuta formato, Clippy y pruebas del workspace.
- Se añadió un adaptador macOS que consulta pasivamente la tabla ARP con `/usr/sbin/arp -an`, sin shell ni resolución de nombres. El analizador filtra por interfaz y alcance, y se probó en Windows con salida sintética válida, incompleta y malformada. Una entrada ARP no confirma disponibilidad actual.
- La CLI integra el modo macOS pasivo con selección de interfaz y IPv4, validación CIDR, confirmación explícita y autorización efímera. Comprueba interfaz, dirección y prefijo antes y después de leer ARP y antes de publicar resultados. Se añadieron pruebas simuladas de selección, confirmación, cambio de interfaz y análisis de ifconfig.
- Se verificó en Windows el flujo integrado con salida sintética de ifconfig y ARP, autorización, filtrado y cancelación. La prueba no ejecuta comandos del sistema ni accede a la red.
- El adaptador entrega una instantánea antes del ciclo. La tasa limita el procesamiento de esa instantánea y no controla sondeos activos. Las comprobaciones de interfaz son puntuales y no detectan un cambio que se revierta entre ellas. No se ejecutaron escaneos reales.

## Fase 3 · En curso

- Se añadió un crate SQLite con migración inicial transaccional, claves foráneas, registro de sondeos, recuperación de trabajos interrumpidos, retención de sondeos y deduplicación básica de cambios de estado. La prueba usa una base de datos en memoria.
- Se añadieron cálculo de métricas por método, estados agregados, comprobación de alcance para un adaptador de sondeos y una política de programación que omite ciclos solapados.
- En Windows se ejecutaron formato, Clippy y las 18 pruebas sin conexión usando Rust 1.100.0 y un compilador C Zig temporal. SQLite se compiló desde el código incluido en la dependencia. Las pruebas utilizan datos simulados y no escanean redes.
- La fase 3 aún no está completada. Faltan el servicio que conecte monitoreo, autorización, persistencia y alertas, la consulta histórica y de métricas desde SQLite, la prueba de reapertura de una base en disco, y pruebas de concurrencia y recuperación integral. El esquema no incluye todavía todas las tablas del modelo previsto. El control de alcance por sí solo no constituye autorización para sondeos.

## Pendiente

La verificación nativa en macOS sigue pendiente: el entorno actual es Windows y los cambios locales no han sido ejecutados por el runner macOS. El README contiene los comandos para verificar con fixtures en el Mac y registrar los resultados. Para trasladar la versión actual hay que incluir también los archivos aún no rastreados por Git. La fase 4 requiere una nueva instrucción.
