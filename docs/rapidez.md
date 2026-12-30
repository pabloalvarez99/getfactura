# Rapidez

Mediciones con datos inventados. Cada cosa se mide diez veces y vale la peor. Son de un solo aparato: sirven para notar un retroceso, no como promesa.

## Programa y pantalla web, con 10.000 borradores

- Aparato: Intel Core i3-10105F, SSD con btrfs, Linux 7.3, compilado en release.
- Base: 20,7 MB, 1.000 clientes, 10.000 borradores y 96.426 ítems.

| Qué | Programa | Pantalla |
|---|---:|---:|
| Buscar un cliente que está | 193 ms | 210 ms |
| Buscar algo vendido, que está en pocos | 76 ms | 214 ms |
| Buscar algo que no está | 75 ms | 214 ms |
| Abrir un borrador de 60 ítems | 1 ms | 93 ms |
| Guardar cambios en 60 ítems | 13 ms | 45 ms |
| Respaldar, con el programa abierto | 263 ms | |

- Buscar por lo vendido lee los ítems cuando el cliente no calza. No pide migración: es una función del programa que SQLite usa al buscar. Guardar el texto ya preparado sería más rápido, pero cambia la base.
- La pantalla espera 120 ms sin teclas antes de pedir.
- Entrar es lento a propósito, por Argon2id.
- Respaldar copia la base entera y la revisa entera.

La pantalla se midió en Chromium 159 sin ventana, a 1280 px. No se midió en teléfono, Safari, Firefox, Mac ni en un disco lento.

Para repetirlo, sin otra compilación corriendo:

```sh
python3 herramientas/medir-rapidez.py
GETFACTURA_BIN=<ruta> node crates/api/ui/ejemplos/medir-pantalla.mjs 4   # 4: procesador cuatro veces más lento
```

`medir-rapidez.py` muestra al final una huella de lo que respondieron las listas y los borradores: un cambio de rapidez no la puede cambiar.

## App de Mac, con 1.000 clientes y 5.000 borradores

`apps/mac/armar.sh medir`, en un MacBook Air M1 con macOS 27.2. En milisegundos, hasta que la ventana está dibujada.

| Acción | La peor | Tope |
|---|---|---|
| Abrir, hasta ver la lista y poder escribir | 497 | 2.000 |
| Buscar un cliente | 227 | 500 |
| Buscar algo vendido | 262 | 500 |
| Buscar algo que no está | 205 | 500 |
| Guardar un borrador nuevo | 54 | 500 |
| Guardar uno de la lista, de 60 ítems | 349 | 500 |

No se midió en un Mac con Intel.
