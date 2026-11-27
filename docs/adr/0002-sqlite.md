# ADR 0002 · Persistencia SQLite inicial

**Estado** · Parcial, sujeto a integración y verificación multiplataforma.

Se usa rusqlite con SQLite incluido para evitar depender de una biblioteca SQLite instalada por el usuario. El workspace conserva el lockfile y necesita un compilador C. Se activa la comprobación de claves foráneas al abrir cada conexión y la primera migración se aplica dentro de una transacción. [rusqlite](https://docs.rs/crate/rusqlite/0.43.0) · [SQLite](https://www.sqlite.org/foreignkeys.html)

Las fechas de las tablas actuales se representan como milisegundos desde la época Unix UTC. Las duraciones de los sondeos se expresan en nanosegundos. Este esquema es inicial y no cubre aún todas las tablas del modelo de la especificación.
