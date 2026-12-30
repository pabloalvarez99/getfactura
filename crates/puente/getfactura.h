/* getfactura para las apps. Contrato: docs/contrato.md, sección 12.
 * Todo texto es UTF-8 terminado en cero. */
#ifndef GETFACTURA_H
#define GETFACTURA_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct Getfactura Getfactura;

/* base: ruta del archivo. Si no abre devuelve NULL y deja en *error el JSON del error, que se
 * suelta con getfactura_soltar. Si abre, *error queda en NULL. error puede ser NULL. */
Getfactura *getfactura_abrir(const char *base, char **error);

/* Dónde se guarda la llave de una base de prueba, que son 32 bytes. Las dos funciones y el contexto
 * valen hasta getfactura_cerrar y pueden llegar desde cualquier hilo. Aquí nadie llama al puente. */
typedef struct {
    void *contexto;
    /* Escribe la llave. 1: la encontró. 0: no hay ninguna. Otro: falló, y no se sabe. */
    int (*leer)(void *contexto, uint8_t *llave);
    /* 0: quedó guardada. Otro: no. Nunca pisa una que ya está. */
    int (*guardar)(void *contexto, const uint8_t *llave);
} GetfacturaLlavero;

/* Como getfactura_abrir, para la base de los documentos de prueba, que es otro archivo. */
Getfactura *getfactura_abrir_prueba(const char *base, const GetfacturaLlavero *llavero, char **error);

/* JSON de ida y de vuelta. Nunca devuelve NULL. Se puede llamar desde varios hilos a la vez. */
char *getfactura_pedir(Getfactura *app, const char *pedido);

/* Suelta un texto que devolvió el puente, una sola vez. NULL no hace nada. */
void getfactura_soltar(char *texto);

/* Una sola vez y sin pedidos en curso. NULL no hace nada. */
void getfactura_cerrar(Getfactura *app);

/* Las dos reciben rutas completas, devuelven JSON como getfactura_pedir y nunca NULL. */

/* Dice qué trae un respaldo. No cambia nada, y sirve con la base abierta. */
char *getfactura_revisar_respaldo(const char *base, const char *respaldo);

/* Cambia la base por el respaldo y guarda la que había al lado, con otro nombre. Solo con la base
 * cerrada: si está en uso no hace nada. */
char *getfactura_recuperar_respaldo(const char *base, const char *respaldo);

#ifdef __cplusplus
}
#endif

#endif
