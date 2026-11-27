# ADR 0001 · Workspace y alcance IPv4

**Estado** · Aceptado para la fase 1.

El workspace usa Rust 2021 y resolver 2. El dominio depende de la biblioteca estándar. Application define puertos síncronos para leer observaciones simuladas e inyectar el reloj. Network implementa esos puertos mediante fixtures en memoria. Se difieren Tokio, SQLite, CLI y Tauri hasta sus fases respectivas. [Rust Edition Guide](https://doc.rust-lang.org/edition-guide/rust-2021/default-cargo-resolver.html)

Un alcance validado conserva una copia de los metadatos de la interfaz y expone solamente los destinos utilizables. Se rechaza `/31` en el MVP y se acepta `/32` como destino único sujeto al prefijo de interfaz. El valor de dominio representa validación estática. La autorización efímera y la comprobación contra una interfaz vigente corresponden a capas posteriores.
