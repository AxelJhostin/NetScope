# Monitor de redes local — especificación maestra para Codex

**Versión:** 0.2 del documento | **Estado:** propuesta inicial para implementación incremental | **Nombre provisional:** NetScope (no se ha verificado disponibilidad comercial de la marca).

## 1. Instrucciones de trabajo para Codex

Actúa como ingeniero de software senior, arquitecto y responsable de QA. Construiremos un producto real, no una demo desechable. El propietario estudia Ingeniería de Software, tiene conocimientos de TCP/IP, IPv4/IPv6 y utiliza macOS Apple Silicon (MacBook Air M4) y Windows. Explica decisiones técnicas en español; código e identificadores en inglés. Usa Git, cambios pequeños, documentación y pruebas. Antes de editar, inspecciona el repositorio y el entorno; conserva trabajo existente. No inventes ejecuciones ni resultados. No instales dependencias globales, eleves privilegios, borres archivos o cambies configuraciones del sistema sin aprobación explícita. No escanees ninguna red real sin autorización explícita para esa red y rango; usa fixtures, loopback y laboratorio aislado en desarrollo. No ejecutes comandos de red externos por defecto.

**Primer encargo:** únicamente fase 0 y fase 1 (esqueleto y dominio). Entrega plan, árbol, decisiones, comandos reproducibles, resultados reales de pruebas y pendientes. No implementes todo de una vez. Al cerrar cada fase, registra estado en `docs/STATUS.md` y presenta criterios de aceptación verificados; espera instrucción para iniciar la siguiente fase.

## 2. Visión y problema

Aplicación de escritorio local para supervisar dispositivos de redes domésticas o pequeñas empresas bajo autorización del operador. Permite saber qué dispositivos se han observado, cuáles responden, cómo cambia la latencia y cuándo ocurren eventos. No es antivirus, IDS completo, herramienta de explotación ni sustituto de administración profesional.

**Objetivos:** producto funcional, modular, portable, medible, seguro por defecto y publicable. Aprovechar Rust como núcleo de concurrencia, IO de red y persistencia; conservar una interfaz web moderna. No usar Python en el MVP: se reserva para analítica/ML si existe necesidad demostrada.

**Usuarios:** propietario/administrador local, técnico de soporte y estudiante en laboratorio. Un solo usuario local por instalación inicialmente; no autenticación remota ni plataforma multiempresa en MVP.

## 3. Alcance MVP y límites

- Configurar interfaz y un rango IPv4 privado autorizado de hasta 256 direcciones totales, con confirmación explícita y posibilidad de cancelar.
- Descubrimiento mediante adaptadores de sistema para vecinos ARP, y sondeos ICMP o comprobaciones TCP a un puerto explícitamente configurado y autorizado. No barrido de puertos. La ausencia de respuesta no demuestra desconexión.
- IPv4 completo en MVP; detectar y mostrar IPv6 disponible en metadatos, sin barrer prefijos IPv6. Descubrimiento IPv6 por vecinos/NDP en versión posterior.
- Inventario con IP, MAC si el sistema la proporciona, nombre si disponible, primera/última observación, etiqueta y estado de confianza. No inventar campos ausentes.
- Monitoreo periódico, latencia por método, pérdida de respuestas ICMP cuando sea aplicable, historial, alertas locales y mapa lógico aproximado.
- Dashboard, filtros, configuración, exportación CSV y persistencia SQLite.
- Fuera de alcance: captura de paquetes, inspección de contenido, exploits, credenciales, escaneo público, ataques, agentes remotos, IA, SNMP, administración de routers y sincronización cloud. Nada de ejecución silenciosa en segundo plano ni telemetría externa por defecto.

## 4. Arquitectura y stack

Rust estable + Cargo workspace; Tokio para tareas asíncronas y cancelación; Tauri 2 como contenedor de escritorio propuesto; React + TypeScript + Vite para UI; SQLite con migraciones (SQLx como opción inicial, evaluar compatibilidad); Serde para DTO; tracing para logs locales. CLI opcional mediante clap para validar motor. Vitest/Testing Library para UI; pruebas Rust y CI multiplataforma. Verifica versiones y requisitos de compilación en documentación oficial antes de fijarlos; no asumas que la versión propuesta es la última. Lockfiles versionados. Si una dependencia requiere permisos especiales, documenta alternativa no privilegiada.

```mermaid
flowchart TD
  UI[React TypeScript] --> IPC[Tauri commands and events]
  CLI[CLI local] --> APP[Application services]
  IPC --> APP
  APP --> CORE[Domain and policies]
  APP --> NET[Network adapter ports]
  APP --> DB[Repository ports]
  NET --> OS[macOS Windows adapters]
  DB --> SQL[SQLite]
  APP --> EVENTS[Bounded event channel]
  EVENTS --> IPC
```

La UI no accede directamente al sistema ni a SQLite. El dominio no depende de Tauri, SQLx ni Tokio si no es necesario. Application coordina casos de uso; infraestructura implementa puertos. IPC valida toda entrada, incluso desde el frontend propio. Estado compartido mínimo; no mantener locks durante IO asíncrona. Separar consulta de inventario de ejecución de trabajos.

### Estructura objetivo

```text
netscope/
  Cargo.toml
  Cargo.lock
  crates/
    domain/src/
    application/src/
    network/src/
    storage/src/
    cli/src/
  apps/desktop/
    src/
    src-tauri/
    package.json
  migrations/
  fixtures/
  docs/
    architecture.md
    requirements.md
    threat-model.md
    testing.md
    STATUS.md
    adr/
  .github/workflows/
  README.md
  .gitignore
```

Los nombres son orientativos; registrar desviaciones mediante ADR. Usar adaptadores `FakeNetworkAdapter` y `Clock` inyectable para pruebas deterministas. Los adaptadores de macOS y Windows pueden diferir; compartir contrato y pruebas, no forzar implementación idéntica.

## 5. Requisitos funcionales

| ID | Requisito | Criterio de aceptación |
|---|---|---|
| RF01 | Listar interfaces y prefijos | Muestra datos disponibles y errores de permisos sin bloquear UI. |
| RF02 | Autorizar alcance | Rechaza rangos públicos, inválidos, demasiado amplios o fuera de interfaz; requiere confirmación. |
| RF03 | Descubrir dispositivos | Registra observaciones parciales, deduplica con criterios explícitos y cancela el trabajo. |
| RF04 | Inventario | Permite consultar, filtrar, etiquetar y marcar dispositivo como conocido. |
| RF05 | Monitorear | Solo destinos autorizados; intervalo configurable; no solapa ciclos. |
| RF06 | Medir latencia | Registra duración monotónica, método, resultado y timestamp UTC; no mezcla métodos. |
| RF07 | Estados | Distingue observado, alcanzable, no responde, desconocido y error; aplica umbral configurable. |
| RF08 | Historial | Consulta observaciones y eventos por dispositivo y período, con paginación. |
| RF09 | Alertas | Notifica nuevo dispositivo observado y cambios persistentes; deduplica y permite reconocer. |
| RF10 | Dashboard | Totales y gráficas proceden de datos reales; estados vacíos y errores claros. |
| RF11 | Topología | Muestra agrupación por interfaz/subred y gateway conocido; etiqueta enlaces inferidos. |
| RF12 | Exportar | CSV local con rango temporal y escape de fórmulas para hojas de cálculo. |
| RF13 | Configurar | Guarda intervalo, timeout, concurrencia y retención dentro de límites. |
| RF14 | Detener | Cancela sondeos y libera recursos; cerrar aplicación detiene monitoreo. |
| RF15 | Limpiar datos | Borrado explícito de historial local con confirmación; sin eliminar configuración accidentalmente. |

## 6. Reglas de negocio y seguridad

- RB01: exigir CIDR en forma canónica, con prefijo decimal sin signo ni ceros iniciales, y rechazar bits de host activos. El límite de 256 direcciones cuenta el bloque completo antes de excluir destinos, por lo que `/23` se rechaza. Admitir `/24` a `/30` y excluir sus direcciones de red y broadcast. Rechazar `/31` en el MVP. Admitir `/32` como destino único siempre que sea utilizable dentro del prefijo real de la interfaz. El bloque completo debe pertenecer a RFC1918 (10/8, 172.16/12, 192.168/16) y estar contenido en la subred de la interfaz seleccionada. Excluir también la dirección de red y broadcast de la interfaz cuando su prefijo sea `/30` o más amplio. Revalidar cada IP efectiva antes de sondear. Los fixtures pueden representar loopback; la política del MVP rechaza loopback. No permitir destinos ingresados como argumentos de shell.
- RB02: la confirmación efímera vincula CIDR, identificador de interfaz, dirección y prefijo IPv4 de la interfaz, conjunto de métodos autorizados y, si incluye TCP, un único puerto TCP exacto. La configuración de trabajo debe conservar el alcance y solo puede usar métodos confirmados. Al iniciar un trabajo y durante su ejecución se exige que esos datos coincidan con la sesión y con la interfaz vigente. Un cambio de cualquiera de esos datos, la pérdida de la interfaz o el fin de la sesión invalida el permiso y obliga a detener el trabajo y confirmar de nuevo. Los destinos de monitoreo deben ser un subconjunto del alcance efectivo confirmado. No escanear al abrir la aplicación.
- RB03: MAC e IP no identifican infaliblemente a una persona ni a un dispositivo físico. MAC puede rotar, IP puede cambiar o reutilizarse. Correlacionar MAC dentro de la misma red cuando exista; en ausencia de MAC, identidad provisional por red/IP. Registrar conflictos sin fusionar automáticamente identidades ambiguas.
- RB04: un equipo puede bloquear ICMP, dormir o estar detrás de aislamiento Wi-Fi. Mostrar «no responde» en lugar de «desconectado» salvo evidencia suficiente. Una entrada ARP antigua no confirma disponibilidad actual. El primer evento de desconocido no implica intrusión. Mantener las rachas por método y, en TCP, por puerto. Una respuesta válida reinicia su racha; una ausencia de respuesta válida la incrementa. Las cancelaciones y errores locales conservan la racha y el último estado de disponibilidad concluyente; registrar los errores por separado. Mostrar «alcanzable» si algún método activo tiene una respuesta vigente según la ventana de monitoreo configurada. Mostrar «no responde» si todos los métodos activos han alcanzado el umbral y ninguno tiene respuesta vigente. En los demás casos, mostrar «observado» si existe una observación, o «desconocido» si no existe. Mostrar «error» cuando todos los métodos activos estén impedidos por errores locales y no haya un estado concluyente vigente. Las alertas de disponibilidad usan el estado agregado.
- RB05: latencia ICMP RTT y tiempo de conexión TCP son métricas diferentes. Calcular pérdida ICMP = solicitudes sin respuesta / solicitudes válidas enviadas en ventana, excluyendo cancelaciones y errores locales; si no hay datos, mostrar N/D. No etiquetar fallos TCP como pérdida de paquetes.
- RB06: límites iniciales propuestos: concurrencia 16 (1–32), tasa global 10 sondeos/s (máximo 20), timeout 1 s (0,25–5 s), intervalo 60 s (mínimo 30 s), tres fallos consecutivos para no responde, retención 30 días. Ajustar según pruebas. Si el ciclo supera intervalo, omitir tick y no acumular trabajos. Un solo trabajo activo por interfaz; cancelación cooperativa y colas acotadas.
- RB07: privilegio mínimo. Si ICMP requiere capacidades elevadas, usar adaptador del SO con argumentos validados y sin shell, o modo TCP autorizado; informar limitación. No solicitar root/admin para toda la aplicación. No abrir listeners accesibles desde la red.
- RB08: no capturar payloads, credenciales ni tráfico de terceros. Logs sin secretos; IP/MAC se consideran datos sensibles operativos, conservar localmente y permitir borrado. Exportación solo por acción del usuario. No enviar datos a terceros.
- RB09: Tauri con capabilities mínimas, sin shell arbitrario ni acceso amplio a archivos; CSP restrictiva y sin contenido remoto no confiable. Usar diálogos nativos y rutas elegidas por el usuario para exportar. Validar tamaños, IDs y rangos de cada comando.

## 7. Modelo de datos inicial

SQLite, claves foráneas activadas, transacciones y migraciones versionadas. IDs opacos (UUID o equivalente); timestamps UTC; índices por red, dispositivo y tiempo. WAL si las pruebas confirman beneficio. Un escritor coordinado para evitar contención.

| Tabla | Campos principales |
|---|---|
| networks | id, interface_id, cidr, gateway_ip nullable, label, created_at |
| devices | id, network_id FK, label nullable, known, identity_confidence, first_seen, last_seen |
| device_addresses | id, device_id FK, ip, mac nullable, first_seen, last_seen, source |
| scan_runs | id, network_id FK, kind (discovery o monitoring), method, status, started_at, ended_at nullable, error_code nullable |
| observations | id, run_id FK, device_id FK nullable, ip, mac nullable, hostname nullable, source, observed_at |
| probes | id, run_id FK, device_id FK, method, target_ip, target_port nullable, outcome, rtt_ms nullable, measured_at |
| events | id, network_id FK, device_id FK nullable, kind, severity, occurred_at, acknowledged_at nullable, details_json |
| settings | key, value_json, updated_at |

Registrar descubrimientos y sesiones de monitoreo como ejecuciones. Al iniciar la aplicación, marcar transaccionalmente como `interrupted` las ejecuciones que quedaron activas, con la hora de recuperación como cierre y conservando sus resultados parciales. Mostrar esas ejecuciones en el historial y exigir una nueva confirmación para iniciar otro trabajo. No guardar permisos de escaneo como autorización permanente reutilizable automáticamente. Definir índices `probes(device_id, measured_at)` y `events(network_id, occurred_at)`; política de retención y agregación sin borrar inventario. Validar volumen y tiempo de consultas; esquema final mediante ADR.

## 8. Contratos y casos de uso

DTO versionados, errores tipados (`InvalidScope`, `PermissionDenied`, `Busy`, `Cancelled`, `Unavailable`, `StorageError`). IDs de trabajo para correlación y timestamps ISO 8601. Contratos propuestos:

- `list_interfaces() -> InterfaceDto[]`
- `validate_scope(scope) -> ScopePreview` (sin tráfico)
- `confirm_scope(scope, modality) -> SessionAuthorization` (confirmación visible, efímera)
- `start_discovery(authorization, config) -> JobId`
- `cancel_job(job_id) -> Ack`
- `list_devices(filter, cursor, limit) -> Page<DeviceDto>`
- `start_monitoring(authorization, config) -> JobId`; `stop_monitoring(job_id)`
- `get_metrics(device_id, window, method) -> MetricsDto`
- `list_events(filter, cursor, limit)`; `acknowledge_event(id)`; `set_device_label(id,label)`; `mark_known(id,known)`
- `get_settings()`; `update_settings(patch)`; `export_csv(filter, user_selected_path)`

Eventos: `job_progress`, `job_finished`, `device_observed`, `probe_recorded`, `alert_created`. No emitir cada paquete a UI: agrupar actualizaciones y reconsultar estado al reconectar. Errores serializables sin stack traces ni datos sensibles.

**Flujo principal:** elegir interfaz → revisar rango y autorización → iniciar descubrimiento → mostrar progreso → persistir resultados parciales → seleccionar dispositivos → iniciar monitoreo → alertas/historial → detener. **Alternos:** permisos insuficientes, cambio de red, cancelación, rango inválido, dispositivo que no responde, base de datos no disponible. Cada uno debe mostrar una acción de recuperación y no producir falsos estados de disponibilidad.

## 9. Experiencia de usuario

Diseño profesional, responsive para escritorio, modo oscuro/claro opcional, navegación lateral: Resumen, Dispositivos, Topología, Historial, Alertas, Configuración. Accesibilidad: teclado, etiquetas, contraste, estados no dependientes exclusivamente de color. Español inicial con textos centralizados para traducción futura.

Dashboard: tarjetas de dispositivos observados, alcanzables, sin respuesta y alertas; gráfico de latencia por método; últimas observaciones; estado de la sesión y botón detener visible. Tabla: etiqueta, IP, MAC, nombre, última observación y estado. Detalle: serie temporal, eventos, fuente y confianza. Topología: gateway cuando se conozca, nodos por subred y leyenda de inferencias; nunca fingir topología física. Mostrar «sin datos» y no rellenar métricas con datos ficticios salvo demo claramente etiquetada.

## 10. Requisitos no funcionales y medición

| ID | Meta inicial verificable |
|---|---|
| RNF01 | UI utilizable durante descubrimiento; cancelación visible inmediata y finalización objetivo ≤ 5 s con adaptadores acotados. |
| RNF02 | Concurrencia y tasa respetadas incluso con fallos; memoria sin crecimiento ilimitado en prueba de 1 h. |
| RNF03 | Objetivo consulta inventario p95 ≤ 300 ms con 256 dispositivos y 100 000 sondeos en equipo de referencia; registrar hardware. |
| RNF04 | Objetivo motor ≤ 100 MB RSS en carga simulada de 256 dispositivos (excluye webview); medir y ajustar, no prometer resultados. |
| RNF05 | Reinicio conserva inventario; trabajos interrumpidos quedan marcados; no reanudar escaneo sin nueva autorización. |
| RNF06 | macOS arm64 y Windows x64: compilación, pruebas y empaquetado; Linux futuro, sin prometer paridad de adaptadores. |
| RNF07 | Sin panic por entradas inválidas; errores recuperables; logs rotativos con límites. |
| RNF08 | Sin conexión cloud necesaria; sin telemetría; dependencias auditadas y licencias revisadas. |

Benchmark opcional Python vs Rust: mismo algoritmo, fixtures, tasa, concurrencia y timeout; separar IO de CPU, medir p50/p95, CPU, RSS y throughput. Usar build release, varias repeticiones y registrar entorno. No interpretar espera de red como mejora automática por Rust.

## 11. QA y CI

- Unitarias: CIDR y límites, exclusiones, validación de DTO, identidad provisional, transición de estados, cálculo de métricas y deduplicación de alertas.
- Integración: SQLite temporal, migraciones, rollback, recuperación de jobs, retención, paginación, CSV y escape de fórmulas.
- Concurrencia: adaptador fake con reloj controlado, máximos de tasa y concurrencia, cancelación, ticks omitidos, timeout y cambio de alcance.
- Adaptadores SO: fixtures de salidas reales anonimizadas, localizaciones, permisos y respuestas inválidas; pruebas de loopback y laboratorio solo con autorización separada.
- Frontend: estados vacíos/error/carga, filtros, selección de alcance, confirmación, cancelación, accesibilidad y eventos IPC simulados.
- E2E: sesión simulada completa, persistencia tras reinicio y exportación; prueba manual de instalación por plataforma. No escanear red del runner CI.
- Seguridad: entradas maliciosas, CIDR público, rebinding de interfaz, rutas, inyección de argumentos, comandos IPC no permitidos, revisión de dependencias y capabilities.

CI: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, build release donde aplique; frontend lint, typecheck, test y build con scripts definidos por proyecto. No exigir CI verde ficticio; documentar fallos ambientales. Revisar `unsafe` (evitar en código propio salvo necesidad revisada), cobertura de rutas críticas y licencias. No usar porcentaje de cobertura como único criterio.

## 12. Roadmap incremental y criterios de salida

| Fase | Entregable | Salida verificable |
|---|---|---|
| 0 | Inventario de entorno, README, ADR inicial, alcance y threat model | Herramientas detectadas, comandos y restricciones documentados. |
| 1 | Workspace, tipos de dominio, validación de alcance, fake adapter | Pruebas de dominio pasan sin tráfico real. |
| 2 | Motor CLI de descubrimiento, cancelación y control de tasa | Demo con fixtures; adaptador macOS y pruebas de laboratorio autorizadas por separado. |
| 3 | SQLite, monitor periódico, métricas y alertas | Pruebas de persistencia, estados y concurrencia. |
| 4 | Tauri y frontend | Flujo completo simulado con interfaz, tablas y gráficas. |
| 5 | Adaptador Windows y hardening | Matriz multiplataforma, revisión de permisos, pruebas y benchmarks. |
| 6 | Release MVP | Instalador o instrucciones reproducibles, README, manual, changelog, demo y limitaciones explícitas. |

No incorporar IA, análisis de paquetes, SNMP ni cloud antes de concluir fase 6. Posteriormente evaluar descubrimiento IPv6 mediante vecinos, SNMP de solo lectura autorizado, monitoreo de servidores, sensores distribuidos y modelos de anomalías Python sobre métricas agregadas. No realizar captura de tráfico sin un alcance, diseño de privacidad y autorización específicos.

## 13. Definition of Done

Una tarea está terminada cuando cumple criterios de aceptación, tiene pruebas relevantes, no rompe comportamiento existente, incluye documentación de decisiones y limitaciones, no expone secretos y tiene resultados de verificación reproducibles. El MVP está terminado cuando la sesión completa funciona en macOS y Windows, el usuario puede detenerla, los datos sobreviven al reinicio, los resultados no inducen a error y existe un release reproducible. Si firma/notarización o certificados de distribución no están disponibles, declarar esa limitación y entregar instrucciones locales; no afirmar distribución firmada.

## 14. Backlog inicial para ejecución

- P0: inspeccionar entorno y repo; ADR-001 arquitectura y límites; README; workspace y CI base.
- P0: tipos `NetworkScope`, `Device`, `Observation`, `ProbeResult`, `JobState`; validación de rango; pruebas de rechazo; fake adapter.
- P0: scheduler acotado, cancelación, adaptadores de sistema y CLI.
- P0: migraciones, repositorios, monitoreo, métricas y eventos.
- P0: IPC y UI, confirmación, dashboard, dispositivos, configuración y exportación.
- P0: Windows, pruebas y release.
- P1: ajustes de UX y rendimiento basados en mediciones.
- P2: extensiones posteriores al MVP.

## 15. Mensaje inicial listo para Codex

Lee este documento completo como especificación maestra. Inspecciona el directorio actual y el entorno sin modificar configuraciones globales. Si no existe repositorio, inicializa únicamente el esqueleto local en el directorio de trabajo destinado al proyecto, sin publicar ni sobrescribir archivos existentes. Implementa fases 0 y 1 únicamente: documentación, workspace Rust modular, tipos de dominio, política de alcance autorizado, adaptador simulado y pruebas. No hagas escaneos reales ni instales herramientas globales. Verifica los comandos que puedas ejecutar; registra cualquier bloqueo y el estado en `docs/STATUS.md`. Al finalizar, muestra archivos creados/modificados, decisiones técnicas, resultados de pruebas, comandos para reproducir y siguiente paso propuesto. No avances a fase 2 hasta nueva instrucción.
