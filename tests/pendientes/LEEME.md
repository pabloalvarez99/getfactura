# Pruebas escritas que todavía no se pueden correr

Están fuera de la compilación a propósito: `cargo` solo mira `tests/tests/`. Así no salen ni saltadas ni verdes sin haber probado nada.

| Archivo | Qué prueba | Le falta |
|---|---|---|

Hoy no hay ninguna pendiente.

Para activar uno: `git mv tests/pendientes/<archivo> tests/tests/`, `cargo build --locked -p getfactura` y `cargo test --locked -p getfactura-pruebas`.

`servidor.rs`, `recorrido.rs`, `ataques.rs`, `accesos.rs`, `respaldo.rs`, `abrir.rs`, `corte.rs` y `recuperar.rs` ya están activos en `tests/tests/`: prueban el binario con la base real. `inicial.rs` también, y prueba la base sin el binario.
