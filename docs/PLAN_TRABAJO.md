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

1. **Implementado:** inventario y detalle con IP, MAC si existe, última observación, procedencia y último evento registrado; la ventana se comprobó en macOS con datos simulados. Incluye búsqueda, etiqueta y clasificación como conocido. El último resultado reciente aparece solo durante la sesión activa y no confirma desconexión.
2. **Implementado:** métricas por ICMP y puerto TCP e historial paginado de sondeos, eventos y observaciones. Consultas limitadas a la red elegida y gráfica de respuestas por método; el historial permite filtrar por períodos relativos.
3. **Implementado parcialmente:** resumen de inventario, alertas pendientes y sesión con control de parada; topología lógica limitada a la red seleccionada, sin conexiones físicas inferidas. Los ajustes de intervalo, plazo, tasa y umbral se guardan por base y se muestran en la autorización. Se añadieron concurrencia y retención configurables; la interfaz muestra el último resultado reciente por dispositivo durante la sesión activa.
4. **Implementado parcialmente:** prueba automatizada de interfaz con comandos simulados para autorización, parada y recuperación; una prueba Rust adicional enlaza preparación, confirmación, monitoreo simulado, alertas, parada y recuperación con SQLite real. Se ejecutó además una sesión integral en Tauri con adaptadores simulados conectados al motor y SQLite real. Se amplió la revisión del diálogo y del teclado; sigue pendiente una auditoría completa con tecnologías de asistencia.

Cada incremento debe incluir pruebas apropiadas y actualizar el estado. La secuencia puede ajustarse si al revisar el código se identifica una dependencia más urgente.

Se implementó exportación CSV y borrado confirmado de sondeos por red y rango; la limpieza conserva observaciones, inventario, eventos y alertas. Quedan pendientes la revisión integral con VoiceOver, la verificación en Tauri de los últimos cambios y evaluar si la limpieza y exportación deben incluir otros tipos de historial. Los contadores del resumen aún no muestran resultados recientes por estado.

## Próxima sesión: lunes 30 de noviembre de 2026 · Windows

1. **Antes de transferir:** los cambios de esta Mac siguen sin confirmar en Git, incluidos `crates/desktop/src/cleanup.rs` y `crates/desktop/ui-tests/inventory.test.cjs`. El remoto no los recibirá automáticamente. Preparar una copia completa del proyecto que incluya archivos modificados y no rastreados, o acordar otro mecanismo de transferencia; no sobrescribir trabajo existente ni incluir bases personales, secretos, `target`, `node_modules` o herramientas temporales. Confirmar en Windows que la copia contiene esos archivos y los cambios de documentación. No se ha hecho ninguna transferencia ni publicación.
2. Revisar `AGENTS.md`, este plan, `docs/STATUS.md` y `git status`; identificar Rust, Node y requisitos de Tauri disponibles. Preferir instalaciones aisladas y comprobar antes de cambiar la configuración del sistema.
3. Compilar y probar la versión actual en Windows con `simulated-ui` y una base de prueba. Recorrer inventario, búsqueda y edición, historial, autorización, monitoreo simulado, parada, alertas, configuración, exportación y borrado confirmado; verificar persistencia y recuperación. No consultar redes reales ni cachés de vecinos sin autorización explícita de interfaz y rango.
4. Revisar accesibilidad con teclado y Narrador de Windows o lector disponible: nombres, foco, avisos, diálogos, tablas y gráfica. Registrar resultados, corregir defectos y ejecutar pruebas automatizadas. No confundir Narrador con VoiceOver: la revisión con VoiceOver y la comprobación visual de esta versión en macOS siguen pendientes para otra ocasión.
5. Documentar resultados y limitaciones. Windows aún carece de descubrimiento ARP e ICMP; solo se ha compilado de forma cruzada y el adaptador TCP requiere validación nativa. No afirmar que una funcionalidad fue probada en Windows sin evidencia. Mantener el máximo de diez minutos por prueba.

## Después

- **Fase 5:** ejecutar pruebas nativas y hardening en Windows; completar o documentar las capacidades específicas que falten, y revisar permisos y seguridad.
- **Fase 6:** empaquetado, distribución reproducible, documentación de uso, changelog y limitaciones del MVP.
- No declarar verificados objetivos de una hora, redes físicas, instalación o firma sin ejecutar las comprobaciones correspondientes. Pruebas en redes reales requieren autorización específica.

## Mapa rápido

`crates/domain`: alcance y métricas. `crates/application`: autorización, monitoreo, planificación y alertas. `crates/network`: adaptadores de sistema. `crates/storage`: SQLite y migraciones. `crates/desktop`: Tauri e interfaz. `crates/windows-bridge`: integración Windows. `crates/cli`: herramientas de prueba y fixtures.
