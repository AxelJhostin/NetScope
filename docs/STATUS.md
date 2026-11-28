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
- Se incorporó consulta paginada de sondeos por dispositivo y ventana temporal, ordenada por ID de inserción, con límite de 1 a 1000 registros. La ventana usa milisegundos UTC y es inclusiva al inicio y exclusiva al final; la persistencia trunca el timestamp a milisegundos. Una prueba cierra y reabre una base en disco, recupera el trabajo interrumpido y comprueba el historial.
- Se añadió un servicio de ciclos secuenciales con confirmación efímera de alcance y métodos (un solo puerto TCP), verificación puntual de interfaz, cancelación, programación y resultados simulados. SQLite verifica red y dispositivos, limita a un trabajo activo por interfaz mediante una migración y guarda cada sondeo junto al cambio concluyente de disponibilidad en una transacción. Las alertas son eventos persistidos deduplicados, aún sin notificación al usuario. Se probaron migración, recuperación, dos inicios concurrentes, revocación, cancelación y errores de persistencia.
- Se añadió un ejecutor cooperativo, un limitador compartible dentro del proceso, lectura de interfaces macOS, entrega de eventos a un consumidor o canal acotado, consultas de métricas por método y ventana, historial paginado de observaciones y eventos, y reconocimiento de eventos. Una tercera migración crea la tabla de observaciones. Se verificaron el ejecutor con fixtures, el reintento de notificaciones, la cancelación, la tasa compartida y las consultas.
- Se añadió un adaptador TCP para macOS: vincula el socket al índice de interfaz con `IP_BOUND_IF` y a la dirección IPv4 confirmada, usa conexión no bloqueante y revisa cancelación y plazo durante la espera. Se probó conexión local en `lo0` y la espera con timeout y cancelación mediante un par de sockets locales. Una conexión rechazada u otro error local no se clasifica como falta de respuesta. El servicio rechaza métodos no admitidos o interfaz distinta. No se probaron interfaces físicas ni se sondearon redes reales.
- Una cuarta migración añade una cola de entrega persistente: inserta el evento y su entrada en una transacción, conserva pendientes tras reiniciar y distingue entrega de reconocimiento del usuario. Una transacción de escritura serializa el callback y la confirmación entre consumidores de la misma base; se comprobó con dos conexiones simultáneas y con un callback fallido. El callback debe ser breve: mantiene bloqueados otros escritores mientras se ejecuta. La entrega es al menos una vez: un cierre después de notificar y antes del commit puede repetirla; cada evento incluye su ID para deduplicar. La migración considera pendientes los eventos históricos de disponibilidad, por lo que pueden notificarse nuevamente.
- Una quinta migración incorpora un buzón local persistente con clave única por evento. `run_durable` mueve las alertas al buzón de forma transaccional; un reintento no crea otra entrada. Se probaron reapertura antes y después del commit, reposición de la cola y lectura persistente. La interfaz consume el buzón por ID. El ejecutor anterior que llama a un consumidor externo sigue teniendo semántica de al menos una vez; el consumidor externo debe deduplicar por ID, pues SQLite no puede confirmar atómicamente un efecto externo.
- A petición del usuario se adelantó una pantalla de escritorio en Tauri: crea una base sin sobrescribir archivos, abre bases existentes, registra redes privadas, pagina y reconoce alertas y prepara descubrimiento y monitoreo. La confirmación de un solo uso muestra interfaz, alcance, métodos y destinos y exige escribir `SI`. El descubrimiento lee pasivamente ARP; el monitoreo utiliza solo los dispositivos seleccionados. Ambos trabajan en segundo plano y se pueden detener. Las observaciones con la misma IP y MAC distinta se conservan por separado. Se probaron confirmaciones, validaciones, persistencia parcial, creación de base y cancelación con adaptadores simulados. La prueba visual creó una red en una base temporal y canceló la vista previa sin leer ARP.
- Se añadió ICMP para macOS mediante `/sbin/ping` sin shell, con `-b` y `-S` para fijar interfaz y dirección, una solicitud por operación y cancelación mediante terminación y espera del proceso. Al vencer el plazo se envía SIGINT para obtener los contadores de ping, con hasta 150 ms adicionales para cerrar; solo se registra ausencia de respuesta cuando el código y resumen confirman una solicitud transmitida sin respuesta. Sin evidencia suficiente, o si el proceso requiere terminación forzada, se registra error local. Las pruebas usan `lo0`, interfaz inválida y procesos locales controlados para plazo y cancelación. El adaptador combinado admite ICMP y el puerto TCP autorizado en una misma sesión.
- La fase 3 aún no está completada. No hay adaptador activo Windows. Los plazos de red se probaron con procesos y sockets locales, no frente a un destino físico que no responda. El limitador solo es global entre trabajos que comparten la misma instancia dentro del proceso. La interfaz se comprueba en puntos concretos y un cambio revertido entre comprobaciones puede pasar inadvertido. La recuperación de trabajos solo debe ejecutarse al arrancar con acceso exclusivo, no mientras otra instancia pueda estar activa; la ventana aún no la ejecuta automáticamente. Las rachas se reinician en cada sesión. Faltan alertas de dispositivo nuevo, otros flujos de escritorio, tablas y pruebas integrales previstas.

## Pendiente

El 27 de noviembre de 2026 se verificó en `Darwin arm64` el clon basado en `8f19a22`, con Rust y Cargo 1.100.1 instalados temporalmente en `/private/tmp` y las herramientas de línea de comandos de Apple. `cargo fmt --all -- --check`, Clippy con `-D warnings` y las pruebas sin conexión pasaron; se ejecutaron 53 pruebas, todas aprobadas. La ventana Tauri se compiló y se verificó con una base temporal de prueba. Las pruebas ICMP y TCP usaron únicamente loopback; el sandbox predeterminado bloqueó el listener TCP y se ejecutaron con acceso local habilitado. La CLI con fixtures mostró dos dispositivos y finalizó. No se consultó la caché ARP ni se escaneó una red real durante esta verificación. `xcodebuild` indica que no hay un Xcode completo seleccionado; no se verificó el empaquetado ni la distribución firmada. El clon contiene únicamente los cambios publicados; cualquier trabajo local anterior no publicado debe recuperarse por separado.
