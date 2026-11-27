# Modelo de amenazas

Los activos previstos son el inventario local, los datos de interfaz, el historial y la decisión del operador de autorizar un alcance. Las entradas de usuario, los metadatos del sistema, el IPC y las rutas de exportación cruzarán límites de confianza.

| Riesgo | Control |
|---|---|
| CIDR malformado, público o fuera de interfaz | La fase 1 construye el alcance mediante una validación única y filtra los fixtures por los destinos utilizables. |
| Interfaz o configuración cambiada después de confirmar | En fases posteriores, vincular la confirmación a la interfaz, alcance, modalidad y puerto. Revalidar y detener ante cambios. |
| Entradas alteradas en IPC o adaptadores del SO | Validar en backend, minimizar permisos y usar argumentos estructurados. |
| Exposición de IP, MAC o historial | Almacenamiento local, retención y exportación por acción explícita en fases posteriores. |
| Saturación o trabajos abandonados | Límites, cancelación y reconciliación de trabajos pendientes en fases posteriores. |

Las comprobaciones de la fase 1 operan sobre datos en memoria. Los fixtures no se usan como evidencia de disponibilidad real.
