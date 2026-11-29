# Plan de trabajo de NetScope

Actualizado: 29 de noviembre de 2026. Este documento resume prioridades; la evidencia detallada se conserva en [STATUS.md](STATUS.md). La [especificación maestra](../02_monitor_redes_especificacion_codex.md) contiene los objetivos y criterios originales.

## Estado actual

- El núcleo dispone de alcance autorizado, descubrimiento ARP pasivo en macOS, monitoreo ICMP/TCP en macOS, monitoreo TCP en Windows, persistencia SQLite, recuperación de trabajos y alertas locales.
- Hay una interfaz de escritorio mínima para bases, redes, autorización, trabajos, destinos y alertas. No es todavía la experiencia completa del MVP.
- Las pruebas ordinarias de Rust, Clippy y dos pruebas simuladas de interfaz pasaron en macOS; dos cargas simuladas de dos minutos terminaron correctamente. Los resultados detallados y sus fechas están en `STATUS.md`.
- El código Windows se compiló de forma cruzada; faltan pruebas nativas. ICMP y descubrimiento ARP en Windows no están implementados.
- El bloqueo de tasa solo coordina instancias compatibles con el mismo directorio temporal. La prueba original de una hora no está verificada; el usuario fijó un máximo de 10 minutos por prueba.
- Puede haber cambios locales sin confirmar o archivos nuevos; revisa Git antes de modificarlos o compartirlos.

## Siguiente entregable: fase 4

Construir un flujo de escritorio útil con datos simulados y persistidos, por incrementos completos:

1. **Implementado:** inventario y detalle con IP, MAC si existe, última observación, procedencia y último evento registrado; la ventana se comprobó en macOS con datos simulados. Las métricas están integradas; sigue pendiente representar un estado actual confiable.
2. **Implementado:** métricas por ICMP y puerto TCP e historial paginado de sondeos, eventos y observaciones. Consultas limitadas a la red elegida y gráfica de respuestas por método; falta ampliar la validación de interfaz.
3. **Implementado parcialmente:** resumen de inventario, alertas pendientes y sesión con control de parada; topología lógica limitada a la red seleccionada, sin conexiones físicas inferidas. Los ajustes de intervalo, plazo, tasa y umbral se guardan por base y se muestran en la autorización. Se añadieron concurrencia y retención configurables; falta un estado actual confiable.
4. **Implementado parcialmente:** prueba automatizada de interfaz con comandos simulados para autorización, parada y recuperación; una prueba Rust adicional enlaza preparación, confirmación, monitoreo simulado, alertas, parada y recuperación con SQLite real. Se ejecutó además una sesión integral en Tauri con adaptadores simulados conectados al motor y SQLite real. Se amplió la revisión del diálogo y del teclado; sigue pendiente una auditoría completa con tecnologías de asistencia.

Cada incremento debe incluir pruebas apropiadas y actualizar el estado. La secuencia puede ajustarse si al revisar el código se identifica una dependencia más urgente.

Se implementó exportación CSV de sondeos por red y rango, con escape para hojas de cálculo. Queda pendiente una revisión integral con VoiceOver u otra tecnología de asistencia; la inspección del árbol accesible y el teclado no la sustituye.

## Después

- **Fase 5:** ejecutar pruebas nativas y hardening en Windows; completar o documentar las capacidades específicas que falten, y revisar permisos y seguridad.
- **Fase 6:** empaquetado, distribución reproducible, documentación de uso, changelog y limitaciones del MVP.
- No declarar verificados objetivos de una hora, redes físicas, instalación o firma sin ejecutar las comprobaciones correspondientes. Pruebas en redes reales requieren autorización específica.

## Mapa rápido

`crates/domain`: alcance y métricas. `crates/application`: autorización, monitoreo, planificación y alertas. `crates/network`: adaptadores de sistema. `crates/storage`: SQLite y migraciones. `crates/desktop`: Tauri e interfaz. `crates/windows-bridge`: integración Windows. `crates/cli`: herramientas de prueba y fixtures.
