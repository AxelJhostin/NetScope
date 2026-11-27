# NetScope

Proyecto de monitor local de redes para Windows y macOS. Las fases 0 y 1 contienen la documentación, el dominio IPv4 y un adaptador que devuelve observaciones desde fixtures en memoria.

## Verificación

Con Rust estable, Cargo, rustfmt y Clippy disponibles:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
cargo test --workspace --offline --locked
```

Las pruebas no requieren acceso a una red, privilegios elevados ni dependencias de terceros.

La fase 0 inventaría el entorno y documenta el alcance y las amenazas. La fase 1 define el dominio, valida los CIDR y comprueba el adaptador con fixtures. El trabajo sobre el motor de descubrimiento comienza en la fase 2, previa instrucción.

```text
NetScope/
  Cargo.toml
  Cargo.lock
  crates/
    domain/        # Tipos, política CIDR y pruebas
    application/   # Puertos para reloj y observaciones
    network/       # Adaptador simulado y prueba con fixtures
  docs/
  .github/workflows/rust.yml
```

Consulta la [especificación](02_monitor_redes_especificacion_codex.md), el [modelo de amenazas](docs/threat-model.md) y el [estado de verificación](docs/STATUS.md).
