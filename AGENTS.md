# Guía de trabajo para NetScope

## Antes de cambiar código

- Lee `docs/PLAN_TRABAJO.md` para el estado y el siguiente entregable; consulta `docs/STATUS.md` para evidencia y `02_monitor_redes_especificacion_codex.md` para requisitos.
- Inspecciona `git status --short` y conserva todos los cambios existentes, incluidos los archivos no rastreados. No asumas que el remoto contiene el trabajo local.
- Trabaja en entregables completos y visibles; revisa, implementa, verifica y documenta antes de informar. Continúa autónomamente dentro de lo autorizado y pregunta solo cuando falte información o permiso indispensable.

## Alcance y seguridad

- NetScope es un monitor local de redes autorizadas; no captura paquetes ni contenido y no realiza barrido de puertos.
- No hagas pruebas sobre redes reales, ni consultes la caché ARP como prueba de laboratorio, sin autorización explícita de la interfaz y el rango concreto. Usa fixtures y loopback para desarrollo.
- Mantén la confirmación efímera de alcance, métodos y destinos; no reanudes sondeos automáticamente tras un reinicio. La ausencia de respuesta no demuestra desconexión y una observación ARP puede ser antigua.
- Evita instalaciones globales o cambios de configuración del sistema; prefiere herramientas temporales o aisladas en el proyecto. No publiques, envíes mensajes ni modifiques servicios externos sin autorización.
- No ejecutes ninguna prueba de más de 10 minutos sin una nueva instrucción explícita del usuario. Una prueba más corta no acredita un requisito de duración mayor.

## Verificación y documentación

- Ejecuta las pruebas y comprobaciones pertinentes al cambio; para cambios Rust, usa cuando sea viable `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` y `cargo test --workspace --offline --locked`.
- Algunas pruebas requieren acceso a loopback o procesos locales fuera del sandbox. Explica cualquier fallo ambiental y no lo presentes como aprobado.
- Distingue compilación cruzada de ejecución nativa y resultados simulados de resultados en red real. Registra comandos, resultados y limitaciones en `docs/STATUS.md` cuando cambie la evidencia; actualiza `docs/PLAN_TRABAJO.md` cuando cambien las prioridades.
- En español al comunicar con el usuario; identificadores de código en inglés. Da porcentajes solo como estimaciones y explica su base.
- El código real y las instrucciones actuales del usuario prevalecen sobre decisiones y encargos históricos de la especificación. No marques tareas como terminadas sin evidencia.

## Herramientas

- Usa skills disponibles cuando aporten valor; revisa su procedencia e instrucciones antes de aplicarlas. No instales ni ejecutes herramientas externas de forma global por defecto.
- Si se usa un grafo del código, trátalo como índice auxiliar que puede quedar desactualizado; verifica las conclusiones en el código y no incluyas bases locales ni secretos.
- Las herramientas locales se describen en `docs/HERRAMIENTAS.md`. Para esta sesión se pueden usar `.tools/graphify/bin/graphify` y `tools/skills-cli/node_modules/.bin/skills`; evita los comandos globales sugeridos por sus instrucciones y no actives hooks automáticamente. El análisis `--code-only` es local; las búsquedas de skills consultan Internet.
- Para Impeccable usa el motor local indicado en `docs/HERRAMIENTAS.md` mediante `IMPECCABLE_BIN` o `IMPECCABLE_HOME`; no descargues motores en el perfil global. Las tres skills de interfaz son complementarias: aplica las pertinentes a cada tarea sin imponer flujos o servicios externos innecesarios.
