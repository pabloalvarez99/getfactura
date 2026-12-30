/* Usa el puente como lo haría una app. Lo compila y lo corre tests/desde_c.rs.
 * Escribe cada respuesta en su línea. */
#include "../getfactura.h"

#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void mostrar(char *texto) {
    puts(texto ? texto : "NULL");
    getfactura_soltar(texto);
}

static Getfactura *abrir(const char *base) {
    char *error = "sin tocar";
    Getfactura *app = getfactura_abrir(base, &error);
    if (!app) {
        mostrar(error);
    } else if (error) {
        puts("abrió y dejó un error");
    }
    return app;
}

/* Los pedidos en orden. «-» cierra y abre de nuevo. */
static int pedidos(const char *base, char **pedido) {
    Getfactura *app = abrir(base);
    for (; app && *pedido; pedido++) {
        if (strcmp(*pedido, "-") == 0) {
            getfactura_cerrar(app);
            app = abrir(base);
        } else {
            mostrar(getfactura_pedir(app, *pedido));
        }
    }
    getfactura_cerrar(app);
    return 0;
}

/* Arma el pedido, muestra la respuesta y deja en `id` el último «id» que trae. */
static void enviar(Getfactura *app, char id[37], const char *forma, ...) {
    char pedido[4096];
    va_list datos;
    va_start(datos, forma);
    int largo = vsnprintf(pedido, sizeof pedido, forma, datos);
    va_end(datos);
    if (largo < 0 || (size_t)largo >= sizeof pedido) {
        exit(3);
    }
    char *respuesta = getfactura_pedir(app, pedido);
    const char *marca = "\"id\":\"";
    for (char *p = respuesta; id && (p = strstr(p, marca)); ) {
        p += strlen(marca);
        snprintf(id, 37, "%s", p);
    }
    mostrar(respuesta);
}

#define FICHA "\"nombre\":\"%s\",\"actividad\":\"Almacén\",\"direccion\":\"Calle Inventada 1\"," \
              "\"localidad\":\"Ñuñoa\",\"correo\":\"\",\"telefono\":\"\""
#define ITEMS "\"descuento_global\":\"5\",\"items\":[{\"descripcion\":\"Harina 25 kg\",\"cantidad\":\"3\"," \
              "\"precio_unitario\":\"15990\",\"descuento\":{\"tipo\":\"porcentaje\",\"valor\":\"10\"}," \
              "\"impuesto\":\"iva\"},{\"descripcion\":\"Servicio exento\",\"cantidad\":\"1\"," \
              "\"precio_unitario\":\"20000\",\"descuento\":null,\"impuesto\":\"exento\"}]"

/* Todo lo que hace una persona, desde que abre la app por primera vez hasta que respalda. */
static int recorrido(const char *base, const char *archivo) {
    char empresa[37] = "", cliente[37] = "", borrador[37] = "";
    Getfactura *app = abrir(base);
    if (!app) {
        return 1;
    }
    enviar(app, NULL, "{\"accion\":\"inicio\",\"datos\":{}}");
    enviar(app, NULL, "{\"accion\":\"calcular\",\"datos\":{\"pais\":\"CL\",\"borrador\":{" ITEMS "}}}");
    enviar(app, NULL, "{\"accion\":\"guardar\",\"datos\":{\"pais\":\"CL\",\"version\":null,"
                      "\"borrador\":{\"cliente_id\":null,\"fecha\":null,\"notas\":\"\"," ITEMS "}}}");
    enviar(app, empresa, "{\"accion\":\"empezar\",\"datos\":{\"clave\":\"1\",\"empresa\":{\"pais\":\"CL\","
                         "\"identificador\":\"11111111-1\"," FICHA "}}}", "Ejemplo SpA");
    getfactura_cerrar(app);
    app = abrir(base);
    if (!app) {
        return 1;
    }
    enviar(app, NULL, "{\"accion\":\"empresa\",\"datos\":{\"empresa_id\":\"%s\"}}", empresa);
    enviar(app, NULL, "{\"accion\":\"editar_empresa\",\"datos\":{\"empresa_id\":\"%s\",\"empresa\":{"
                      "\"identificador\":\"11111111-1\"," FICHA ",\"version\":1}}}", empresa, "Ñandú SpA");
    enviar(app, cliente, "{\"accion\":\"crear_cliente\",\"datos\":{\"empresa_id\":\"%s\",\"clave\":\"1\","
                         "\"cliente\":{\"identificador\":\"22222222-2\"," FICHA "}}}", empresa, "Don Beto");
    enviar(app, NULL, "{\"accion\":\"clientes\",\"datos\":{\"empresa_id\":\"%s\",\"buscar\":\"beto\","
                      "\"pagina\":1}}", empresa);
    enviar(app, NULL, "{\"accion\":\"cliente\",\"datos\":{\"empresa_id\":\"%s\",\"cliente_id\":\"%s\"}}",
           empresa, cliente);
    enviar(app, NULL, "{\"accion\":\"editar_cliente\",\"datos\":{\"empresa_id\":\"%s\",\"cliente_id\":\"%s\","
                      "\"cliente\":{\"identificador\":\"22222222-2\"," FICHA ",\"version\":1}}}",
           empresa, cliente, "Almacén Beto");
    enviar(app, NULL, "{\"accion\":\"calcular_borrador\",\"datos\":{\"empresa_id\":\"%s\",\"borrador\":{" ITEMS "}}}",
           empresa);
    enviar(app, borrador, "{\"accion\":\"crear_borrador\",\"datos\":{\"empresa_id\":\"%s\",\"clave\":\"1\","
                          "\"borrador\":{\"cliente_id\":\"%s\",\"fecha\":null,\"notas\":\"\"," ITEMS "}}}",
           empresa, cliente);
    enviar(app, NULL, "{\"accion\":\"borradores\",\"datos\":{\"empresa_id\":\"%s\",\"estado\":null,"
                      "\"buscar\":\"almacen\",\"pagina\":1}}", empresa);
    enviar(app, NULL, "{\"accion\":\"borrador\",\"datos\":{\"empresa_id\":\"%s\",\"borrador_id\":\"%s\"}}",
           empresa, borrador);
    enviar(app, NULL, "{\"accion\":\"editar_borrador\",\"datos\":{\"empresa_id\":\"%s\",\"borrador_id\":\"%s\","
                      "\"borrador\":{\"cliente_id\":\"%s\",\"fecha\":\"2026-12-24\",\"notas\":\"Listo\","
                      "\"version\":1," ITEMS "}}}", empresa, borrador, cliente);
    enviar(app, NULL, "{\"accion\":\"cambiar_estado\",\"datos\":{\"empresa_id\":\"%s\",\"borrador_id\":\"%s\","
                      "\"cambio\":{\"estado\":\"completo\",\"version\":2}}}", empresa, borrador);
    enviar(app, NULL, "{\"accion\":\"respaldar\",\"datos\":{\"archivo\":\"%s\"}}", archivo);
    getfactura_cerrar(app);
    return 0;
}

static int raros(const char *base) {
    abrir(NULL);
    abrir("\xff\xfe");
    if (getfactura_abrir(NULL, NULL)) {
        puts("abrió sin ruta");
    }
    mostrar(getfactura_pedir(NULL, "{}"));
    Getfactura *app = abrir(base);
    mostrar(getfactura_pedir(app, NULL));
    mostrar(getfactura_pedir(app, "{\"accion\":\"\xff\",\"datos\":{}}"));
    getfactura_soltar(NULL);
    getfactura_cerrar(NULL);
    getfactura_cerrar(app);
    return 0;
}

static const char *sin_marca(const char *texto, const char *marca) {
    size_t largo = strlen(marca);
    return strncmp(texto, marca, largo) == 0 ? texto + largo : NULL;
}

/* Un archivo nuevo: vacío, o con todo lo que quepa en el disco. */
static void escribir(const char *ruta, int lleno) {
    FILE *archivo = fopen(ruta, "wb");
    if (!archivo) {
        exit(4);
    }
    setbuf(archivo, NULL);
    while (lleno && fputc('x', archivo) != EOF) {
    }
    fclose(archivo);
}

/* Paso a paso: «abrir», «cerrar», «revisar:<ruta>», «recuperar:<ruta>», «llenar:<ruta>»,
 * «crear:<ruta>», «borrar:<ruta>» o un pedido. */
static int respaldo(const char *base, char **paso) {
    Getfactura *app = NULL;
    for (; *paso; paso++) {
        const char *ruta;
        if (strcmp(*paso, "abrir") == 0) {
            app = abrir(base);
        } else if (strcmp(*paso, "cerrar") == 0) {
            getfactura_cerrar(app);
            app = NULL;
        } else if ((ruta = sin_marca(*paso, "revisar:"))) {
            mostrar(getfactura_revisar_respaldo(base, ruta));
        } else if ((ruta = sin_marca(*paso, "recuperar:"))) {
            mostrar(getfactura_recuperar_respaldo(base, ruta));
        } else if ((ruta = sin_marca(*paso, "llenar:"))) {
            escribir(ruta, 1);
        } else if ((ruta = sin_marca(*paso, "crear:"))) {
            escribir(ruta, 0);
        } else if ((ruta = sin_marca(*paso, "borrar:"))) {
            if (remove(ruta)) {
                return 4;
            }
        } else {
            mostrar(getfactura_pedir(app, *paso));
        }
    }
    getfactura_cerrar(app);
    return 0;
}

static int respaldo_raro(const char *base) {
    const char *malos[] = {NULL, "\xff\xfe"};
    for (int i = 0; i < 2; i++) {
        mostrar(getfactura_revisar_respaldo(malos[i], base));
        mostrar(getfactura_revisar_respaldo(base, malos[i]));
        mostrar(getfactura_recuperar_respaldo(malos[i], base));
        mostrar(getfactura_recuperar_respaldo(base, malos[i]));
    }
    return 0;
}

/* Un llavero que vive en un archivo de la carpeta de la prueba. Puede fallar o mentir a pedido. */
struct Archivo {
    char ruta[1024];
    int no_lee, no_guarda, miente_al_leer, miente_al_guardar, guarda_otra;
};

static int leer_llave(void *contexto, uint8_t *llave) {
    struct Archivo *archivo = contexto;
    if (archivo->no_lee) {
        /* Aunque alcance a escribir algo, falló. */
        memset(llave, 7, 32);
        return -1;
    }
    if (archivo->miente_al_leer) {
        return 1;
    }
    FILE *lugar = fopen(archivo->ruta, "rb");
    if (!lugar) {
        return 0;
    }
    size_t leido = fread(llave, 1, 32, lugar);
    fclose(lugar);
    return leido == 32 ? 1 : -1;
}

static int guardar_llave(void *contexto, const uint8_t *llave) {
    struct Archivo *archivo = contexto;
    if (archivo->miente_al_guardar) {
        return 0;
    }
    uint8_t otra[32];
    if (archivo->guarda_otra) {
        memset(otra, 9, sizeof otra);
        llave = otra;
    }
    FILE *lugar = archivo->no_guarda ? NULL : fopen(archivo->ruta, "wbx");
    if (!lugar) {
        return -1;
    }
    size_t escrito = fwrite(llave, 1, 32, lugar);
    return fclose(lugar) == 0 && escrito == 32 ? 0 : -1;
}

static Getfactura *abrir_prueba(const char *base, const GetfacturaLlavero *llavero) {
    char *error = "sin tocar";
    Getfactura *app = getfactura_abrir_prueba(base, llavero, &error);
    if (!app) {
        mostrar(error);
    } else if (error) {
        puts("abrió y dejó un error");
    }
    return app;
}

/* Paso a paso: «abrir», «abrir-normal», «no-lee», «no-guarda», «miente-al-leer»,
 * «miente-al-guardar», «guarda-otra», «nulos» o un pedido. */
static int prueba(const char *base, char **paso) {
    struct Archivo archivo = {.no_lee = 0};
    snprintf(archivo.ruta, sizeof archivo.ruta, "%s.llavero", base);
    Getfactura *app = NULL;
    for (; *paso; paso++) {
        if (strcmp(*paso, "abrir") == 0) {
            /* El puente se queda con las funciones, no con este lugar. */
            GetfacturaLlavero llavero = {&archivo, leer_llave, guardar_llave};
            app = abrir_prueba(base, &llavero);
            memset(&llavero, 0, sizeof llavero);
        } else if (strcmp(*paso, "abrir-normal") == 0) {
            app = abrir(base);
        } else if (strcmp(*paso, "no-lee") == 0) {
            archivo.no_lee = 1;
        } else if (strcmp(*paso, "no-guarda") == 0) {
            archivo.no_guarda = 1;
        } else if (strcmp(*paso, "miente-al-leer") == 0) {
            archivo.miente_al_leer = 1;
        } else if (strcmp(*paso, "miente-al-guardar") == 0) {
            archivo.miente_al_guardar = 1;
        } else if (strcmp(*paso, "guarda-otra") == 0) {
            archivo.guarda_otra = 1;
        } else if (strcmp(*paso, "nulos") == 0) {
            GetfacturaLlavero bueno = {&archivo, leer_llave, guardar_llave};
            GetfacturaLlavero sin_leer = {&archivo, NULL, guardar_llave};
            GetfacturaLlavero sin_guardar = {&archivo, leer_llave, NULL};
            abrir_prueba(NULL, &bueno);
            abrir_prueba("\xff\xfe", &bueno);
            abrir_prueba(base, NULL);
            abrir_prueba(base, &sin_leer);
            abrir_prueba(base, &sin_guardar);
            if (getfactura_abrir_prueba(NULL, NULL, NULL)) {
                puts("abrió sin nada");
            }
        } else {
            mostrar(getfactura_pedir(app, *paso));
        }
    }
    getfactura_cerrar(app);
    return 0;
}

struct Turno {
    Getfactura *app;
    const char *pedido;
};

static void *hilo(void *dato) {
    struct Turno *turno = dato;
    /* Un «#» en el pedido es el número de la vuelta: así cada una puede ser distinta. */
    const char *marca = strchr(turno->pedido, '#');
    for (int i = 0; i < 25; i++) {
        char pedido[4096];
        int antes = (int)(marca ? marca - turno->pedido : 0);
        if (marca && snprintf(pedido, sizeof pedido, "%.*s%d%s", antes, turno->pedido, i, marca + 1) <
                         (int)sizeof pedido) {
            mostrar(getfactura_pedir(turno->app, pedido));
        } else {
            mostrar(getfactura_pedir(turno->app, turno->pedido));
        }
    }
    return NULL;
}

/* Ocho a la vez, repartidos entre los pedidos que llegan. */
static int hilos(const char *base, char **pedido, int cuantos) {
    pthread_t hilos[8];
    struct Turno turnos[8];
    Getfactura *app = abrir(base);
    for (int i = 0; i < 8; i++) {
        turnos[i] = (struct Turno){app, pedido[i % cuantos]};
        if (pthread_create(&hilos[i], NULL, hilo, &turnos[i])) {
            return 1;
        }
    }
    for (int i = 0; i < 8; i++) {
        pthread_join(hilos[i], NULL);
    }
    getfactura_cerrar(app);
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 2 && strcmp(argv[1], "raros") == 0) {
        return raros(argv[2]);
    }
    if (argc > 2 && strcmp(argv[1], "respaldo-raro") == 0) {
        return respaldo_raro(argv[2]);
    }
    if (argc > 3 && strcmp(argv[1], "respaldo") == 0) {
        return respaldo(argv[2], argv + 3);
    }
    if (argc > 3 && strcmp(argv[1], "prueba") == 0) {
        return prueba(argv[2], argv + 3);
    }
    if (argc > 3 && strcmp(argv[1], "hilos") == 0) {
        return hilos(argv[2], argv + 3, argc - 3);
    }
    if (argc > 3 && strcmp(argv[1], "recorrido") == 0) {
        return recorrido(argv[2], argv[3]);
    }
    return argc > 2 ? pedidos(argv[2], argv + 3) : 2;
}
