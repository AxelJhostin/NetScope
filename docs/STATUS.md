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
| `cargo test --workspace --offline --locked` | 7 pruebas aprobadas, 0 fallos |

## Pendiente

La verificación en runners de Windows y macOS queda pendiente. La fase 2 requiere una nueva instrucción.
