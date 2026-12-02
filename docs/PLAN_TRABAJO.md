# Plan de trabajo de NetScope

Actualizado: 1 de diciembre de 2026. Este documento resume prioridades; la evidencia detallada se conserva en [STATUS.md](STATUS.md). La [especificación maestra](../02_monitor_redes_especificacion_codex.md) contiene los objetivos y criterios originales.

## Estado actual

- El núcleo dispone de alcance autorizado, descubrimiento ARP pasivo en macOS, monitoreo ICMP/TCP en macOS, monitoreo TCP en Windows, persistencia SQLite, recuperación de trabajos y alertas locales.
- Hay una interfaz de escritorio mínima para bases, redes, autorización, trabajos, destinos y alertas. No es todavía la experiencia completa del MVP.
- Las pruebas ordinarias de Rust, Clippy y la simulación de escritorio ya pasaron de forma nativa en Windows GNU; las siete pruebas Node también pasaron. Se comprobó en la ventana el descubrimiento y monitoreo ficticios, parada, exportación y recuperación. La evidencia histórica de macOS y las cargas simuladas se conserva en `STATUS.md`.
- En Windows se verificó TCP únicamente con loopback; faltan pruebas en interfaces físicas autorizadas. ICMP y descubrimiento ARP reales en Windows no están implementados. El modo simulado ofrece descubrimiento e ICMP/TCP ficticios en ambas plataformas.
- El bloqueo de tasa solo coordina instancias compatibles con el mismo directorio temporal. La prueba original de una hora no está verificada; el usuario fijó un máximo de 10 minutos por prueba.
- Puede haber cambios locales sin confirmar o archivos nuevos; revisa Git antes de modificarlos o compartirlos.

## Siguiente entregable: fase 4

Construir un flujo de escritorio útil con datos simulados y persistidos, por incrementos completos:

1. **Implementado:** inventario y detalle con IP, MAC si existe, última observación, procedencia y último evento registrado; la ventana se comprobó en macOS con datos simulados. Incluye búsqueda, etiqueta y clasificación como conocido. El último resultado reciente aparece solo durante la sesión activa y no confirma desconexión.
2. **Implementado:** métricas por ICMP y puerto TCP e historial paginado de sondeos, eventos y observaciones. Consultas limitadas a la red elegida y gráfica de respuestas por método; el historial permite filtrar por períodos relativos.
3. **Implementado parcialmente:** resumen de inventario, alertas pendientes y sesión con control de parada; topología lógica limitada a la red seleccionada, sin conexiones físicas inferidas. Los ajustes de intervalo, plazo, tasa y umbral se guardan por base y se muestran en la autorización. Se añadieron concurrencia y retención configurables; la interfaz muestra el último resultado reciente por dispositivo durante la sesión activa.
4. **Implementado parcialmente:** prueba automatizada de interfaz con comandos simulados para autorización, parada y recuperación; una prueba Rust adicional enlaza preparación, confirmación, monitoreo simulado, alertas, parada y recuperación con SQLite real. Se ejecutó además una sesión integral en Tauri con adaptadores simulados conectados al motor y SQLite real. Se amplió la revisión del diálogo y del teclado; sigue pendiente una auditoría completa con tecnologías de asistencia.

Cada incremento debe incluir pruebas apropiadas y actualizar el estado. La secuencia puede ajustarse si al revisar el código se identifica una dependencia más urgente.

Se implementó exportación CSV y borrado confirmado de sondeos por red y rango; la limpieza conserva observaciones, inventario, eventos y alertas. Se añadieron contadores por último resultado reciente de la sesión, con pruebas automatizadas y comprobación en Tauri/Windows. Quedan pendientes el cierre de accesibilidad descrito abajo, la comprobación visual de esta versión en macOS y evaluar si la limpieza y exportación deben incluir otros tipos de historial.

## Pausa solicitada por el usuario · 1 de diciembre de 2026

Se detuvo el desarrollo para conservar cuota de uso y dejar el contexto documentado. No continuar hasta una nueva instrucción. Los cambios locales de esta sesión y la anterior siguen sin commit; preservarlos, incluido el script no rastreado `tools/windows-env.ps1`.

- **Implementado y comprobado:** cuatro contadores de último resultado reciente por red; mejoras de foco, contraste, avisos, navegación y diálogos. Pasaron 15 pruebas Node y la compilación Tauri simulada. La ventana mostró la transición de sin resultado a respuesta ficticia y su invalidación al detener. Evidencia y límites en la primera sección de `STATUS.md`.
- **Primero al retomar:** incluir el enlace «Ir al contenido» en el fondo inerte de ambos diálogos. Está fuera de `.app` y sigue visible en el árbol accesible al confirmar. La corrección está pendiente de implementación, no solo de pruebas.
- Después, ejecutar las regresiones, recompilar y revisar la ventana final y su tamaño mínimo; completar lectura con Narrador/VoiceOver. La sesión actual cubrió teclado y árbol accesible, pero no acredita una auditoría completa con lector. La fase 4 sigue abierta.

## Continuación en Windows · revisión del 1 de diciembre de 2026

1. **Estado recibido:** el árbol de trabajo estaba limpio en `c496ca7`; `cleanup.rs` e `inventory.test.cjs` están rastreados. La advertencia anterior sobre cambios sin confirmar en Mac queda como antecedente histórico; no se ha verificado el estado del remoto. Se leyó toda la documentación del proyecto y se contrastaron los principales módulos, configuración y pruebas con ella.
2. **Completado: entorno local.** Se recuperó la toolchain temporal existente y se prepararon Rust/Cargo 1.100.0 y w64devkit bajo `.tools/rust`, sin instalaciones globales. Activar con `. ./tools/windows-env.ps1`; instrucciones y limitaciones en `HERRAMIENTAS.md`. Node 26.13.1 y npm 11.20.0 están disponibles.
3. **Corregido y verificado:** las capacidades simuladas de descubrimiento e ICMP ya no heredan las restricciones del adaptador real de Windows. Se corrigió además la importación de `SystemTime` necesaria para compilar `simulated-ui` en Windows fuera de los tests. Hay regresiones para la preparación, recorrido real del adaptador ficticio con SQLite y rechazo de métodos reales no soportados. CI incorpora Clippy con todas las características, pruebas y compilación de la variante simulada; no se ejecutó la matriz remota.
4. **Verificación nativa completada para este incremento:** formato, Clippy normal y con todas las características, 76 pruebas ordinarias del workspace, 15 de escritorio con `simulated-ui`, siete Node y compilación simulada aprobados. La ventana completó descubrimiento, autorización ICMP/TCP, parada, detalle/métricas, edición, configuración, CSV, reapertura, reconocimiento de alerta e interrupción forzada seguida de recuperación sin reanudación. Búsqueda y borrado confirmado se verificaron automatizadamente; no se ejecutó el borrado desde la ventana. No se consultaron vecinos ni redes reales; el adaptador TCP se probó solo con loopback.
5. **Siguiente entregable:** revisión de accesibilidad con teclado y Narrador de Windows o lector disponible: nombres, foco, avisos, diálogos, tablas y gráfica. Registrar resultados, corregir defectos y ejecutar pruebas automatizadas. La inspección del árbol accesible en esta sesión no sustituye la lectura completa con Narrador. Narrador y VoiceOver son verificaciones distintas; la revisión con VoiceOver y la comprobación visual de esta versión en macOS siguen pendientes.
6. Actualizar decisiones de arquitectura y modelo de amenazas: siguen redactados para fases iniciales. El frontend actual usa HTML/CSS/JavaScript, el motor usa hilos y contratos síncronos y SQLite usa rusqlite; React/TypeScript/Tokio/SQLx pertenecen a la propuesta original. Documentar las decisiones actuales sin imponer una migración de stack. Mantener el máximo de diez minutos por prueba y distinguir pruebas Node simuladas, ejecución Rust nativa y pruebas de ventana.

## Después

- **Fase 5:** ampliar el hardening y la matriz multiplataforma desde la verificación nativa Windows conseguida; completar o documentar las capacidades específicas que falten, y revisar permisos y seguridad.
- **Fase 6:** empaquetado, distribución reproducible, documentación de uso, changelog y limitaciones del MVP.
- No declarar verificados objetivos de una hora, redes físicas, instalación o firma sin ejecutar las comprobaciones correspondientes. Pruebas en redes reales requieren autorización específica.

## Mapa rápido

`crates/domain`: alcance y métricas. `crates/application`: autorización, monitoreo, planificación y alertas. `crates/network`: adaptadores de sistema. `crates/storage`: SQLite y migraciones. `crates/desktop`: Tauri e interfaz. `crates/windows-bridge`: integración Windows. `crates/cli`: herramientas de prueba y fixtures.
