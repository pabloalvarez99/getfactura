/* Capa entre el programa y el sistema (LD_PRELOAD): hace cada operación de verdad y la anota
 * en orden, con sus datos. Con esa bitácora, `disco.rs` arma lo que habría quedado en el disco
 * si la luz se corta en cualquier momento. Solo anota los archivos de CAPA_CARPETA. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <unistd.h>

#define MAX_FD 4096
enum { AJENO, ARCHIVO, CARPETA };

static pthread_mutex_t turno = PTHREAD_MUTEX_INITIALIZER;
static pthread_once_t una_vez = PTHREAD_ONCE_INIT;
static char tipo[MAX_FD];
static const char *carpeta;
static size_t largo_carpeta;
static int bitacora = -1;

static int (*abrir_real)(const char *, int, ...);
static int (*cerrar_real)(int);
static ssize_t (*escribir_real)(int, const void *, size_t);
static ssize_t (*escribir_en_real)(int, const void *, size_t, off64_t);
static int (*cortar_real)(int, off64_t);
static int (*asentar_real)(int);
static int (*asentar_datos_real)(int);
static int (*renombrar_real)(const char *, const char *);
static int (*borrar_real)(const char *);
static int (*enlazar_real)(int, const char *, int, const char *, int);
static ssize_t (*juntar_real)(int, const struct iovec *, int);
static ssize_t (*pasar_real)(int, int, off64_t *, size_t);
static ssize_t (*copiar_real)(int, off64_t *, int, off64_t *, size_t, unsigned);
static void *(*mapa_real)(void *, size_t, int, int, int, off64_t);

static void rendirse(const char *que) {
    dprintf(2, "capa: %s\n", que);
    abort();
}

static void preparar(void) {
    *(void **)&abrir_real = dlsym(RTLD_NEXT, "open64");
    *(void **)&cerrar_real = dlsym(RTLD_NEXT, "close");
    *(void **)&escribir_real = dlsym(RTLD_NEXT, "write");
    *(void **)&escribir_en_real = dlsym(RTLD_NEXT, "pwrite64");
    *(void **)&cortar_real = dlsym(RTLD_NEXT, "ftruncate64");
    *(void **)&asentar_real = dlsym(RTLD_NEXT, "fsync");
    *(void **)&asentar_datos_real = dlsym(RTLD_NEXT, "fdatasync");
    *(void **)&renombrar_real = dlsym(RTLD_NEXT, "rename");
    *(void **)&borrar_real = dlsym(RTLD_NEXT, "unlink");
    *(void **)&enlazar_real = dlsym(RTLD_NEXT, "linkat");
    *(void **)&juntar_real = dlsym(RTLD_NEXT, "writev");
    *(void **)&pasar_real = dlsym(RTLD_NEXT, "sendfile64");
    *(void **)&copiar_real = dlsym(RTLD_NEXT, "copy_file_range");
    *(void **)&mapa_real = dlsym(RTLD_NEXT, "mmap64");
    carpeta = getenv("CAPA_CARPETA");
    const char *nombre = getenv("CAPA_BITACORA");
    if (!carpeta || !nombre) rendirse("faltan CAPA_CARPETA y CAPA_BITACORA");
    largo_carpeta = strlen(carpeta);
    bitacora = abrir_real(nombre, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (bitacora < 0) rendirse("no se pudo abrir la bitácora");
}

static void tomar(void) {
    pthread_once(&una_vez, preparar);
    pthread_mutex_lock(&turno);
}
static void soltar(void) { pthread_mutex_unlock(&turno); }

/* El nombre dentro de la carpeta; "" es la carpeta misma; NULL, algo ajeno. */
static const char *propio(const char *ruta) {
    if (strncmp(ruta, carpeta, largo_carpeta)) return NULL;
    ruta += largo_carpeta;
    return *ruta == '/' ? ruta + 1 : *ruta ? NULL : ruta;
}

/* El -shm es memoria compartida: después de un corte no vale nada y se rehace. */
static int es_shm(const char *nombre) {
    size_t n = strlen(nombre);
    return n > 4 && !strcmp(nombre + n - 4, "-shm");
}

static int es(int fd, int cual) { return fd >= 0 && fd < MAX_FD && tipo[fd] == cual; }

static void todo(const void *datos, size_t largo) {
    const char *p = datos;
    while (largo) {
        ssize_t n = escribir_real(bitacora, p, largo);
        if (n <= 0) rendirse("no se pudo anotar");
        p += n;
        largo -= (size_t)n;
    }
}

static void anotar(uint64_t que, uint64_t archivo, uint64_t lugar, const void *datos, size_t largo) {
    uint64_t inicio[4] = {que, archivo, lugar, largo};
    todo(inicio, sizeof inicio);
    todo(datos, largo);
}

static uint64_t numero(int fd) {
    struct stat64 s;
    if (fstat64(fd, &s)) rendirse("fstat");
    return s.st_ino;
}

static int abrir(const char *ruta, int modo, mode_t permisos) {
    tomar();
    int fd = abrir_real(ruta, modo, permisos);
    const char *nombre = fd < 0 ? NULL : propio(ruta);
    if (nombre && fd >= MAX_FD) rendirse("demasiados archivos");
    if (fd >= 0 && fd < MAX_FD) tipo[fd] = AJENO;
    size_t n = nombre ? strlen(nombre) : 0;
    if (nombre && !n) tipo[fd] = CARPETA;
    else if (nombre && !es_shm(nombre)) {
        if (strchr(nombre, '/')) rendirse("una carpeta dentro de la de datos");
        tipo[fd] = ARCHIVO;
        anotar('A', numero(fd), 0, nombre, n);
        if (modo & O_TRUNC) anotar('T', numero(fd), 0, "", 0);
    }
    soltar();
    return fd;
}

#define ABRIR(nombre)                          \
    int nombre(const char *ruta, int modo, ...) { \
        va_list resto;                         \
        va_start(resto, modo);                 \
        mode_t permisos = modo & (O_CREAT | O_TMPFILE) ? va_arg(resto, mode_t) : 0; \
        va_end(resto);                         \
        return abrir(ruta, modo, permisos);    \
    }
ABRIR(open)
ABRIR(open64)

int close(int fd) {
    tomar();
    if (fd >= 0 && fd < MAX_FD) tipo[fd] = AJENO;
    int r = cerrar_real(fd);
    soltar();
    return r;
}

ssize_t write(int fd, const void *datos, size_t largo) {
    pthread_once(&una_vez, preparar);
    if (!es(fd, ARCHIVO)) return escribir_real(fd, datos, largo);
    tomar();
    off64_t lugar = lseek64(fd, 0, SEEK_CUR);
    ssize_t n = escribir_real(fd, datos, largo);
    if (n > 0) anotar('E', numero(fd), (uint64_t)lugar, datos, (size_t)n);
    soltar();
    return n;
}

ssize_t pwrite64(int fd, const void *datos, size_t largo, off64_t lugar) {
    tomar();
    ssize_t n = escribir_en_real(fd, datos, largo, lugar);
    if (n > 0 && es(fd, ARCHIVO)) anotar('E', numero(fd), (uint64_t)lugar, datos, (size_t)n);
    soltar();
    return n;
}
ssize_t pwrite(int fd, const void *datos, size_t largo, off_t lugar) {
    return pwrite64(fd, datos, largo, lugar);
}

int ftruncate64(int fd, off64_t largo) {
    tomar();
    int r = cortar_real(fd, largo);
    if (!r && es(fd, ARCHIVO)) anotar('T', numero(fd), (uint64_t)largo, "", 0);
    soltar();
    return r;
}
int ftruncate(int fd, off_t largo) { return ftruncate64(fd, largo); }

static int asentar(int fd, int (*real)(int)) {
    int r = real(fd);
    if (!r && es(fd, ARCHIVO)) anotar('S', numero(fd), 0, "", 0);
    if (!r && es(fd, CARPETA)) anotar('D', 0, 0, "", 0);
    soltar();
    return r;
}
int fsync(int fd) { tomar(); return asentar(fd, asentar_real); }
int fdatasync(int fd) { tomar(); return asentar(fd, asentar_datos_real); }

int rename(const char *de, const char *a) {
    tomar();
    int r = renombrar_real(de, a);
    const char *x = propio(de), *y = propio(a);
    if (!r && (x || y)) {
        if (!x || !y) rendirse("un cambio de nombre que sale de la carpeta");
        char nombres[8192];
        size_t n = (size_t)snprintf(nombres, sizeof nombres, "%s/%s", x, y);
        anotar('R', 0, 0, nombres, n);
    }
    soltar();
    return r;
}

/* Con CAPA_SIN_ENLACES se niega, como en un pendrive FAT. */
int linkat(int en, const char *de, int en_otra, const char *a, int modo) {
    tomar();
    const char *x = propio(de), *y = propio(a);
    if ((x || y) && getenv("CAPA_SIN_ENLACES")) {
        soltar();
        return errno = EPERM, -1;
    }
    int r = enlazar_real(en, de, en_otra, a, modo);
    if (!r && (x || y)) {
        if (!x || !y) rendirse("un enlace que sale de la carpeta");
        char nombres[8192];
        size_t n = (size_t)snprintf(nombres, sizeof nombres, "%s/%s", x, y);
        anotar('L', 0, 0, nombres, n);
    }
    soltar();
    return r;
}
int link(const char *de, const char *a) { return linkat(AT_FDCWD, de, AT_FDCWD, a, 0); }

int unlink(const char *ruta) {
    tomar();
    int r = borrar_real(ruta);
    const char *nombre = propio(ruta);
    if (!r && nombre && !es_shm(nombre)) anotar('B', 0, 0, nombre, strlen(nombre));
    soltar();
    return r;
}

/* Las copias directas entre archivos se niegan: el programa sigue con read y write, que sí se
 * anotan. Lo demás que esta capa no sabe anotar no puede pasar callado. */
ssize_t writev(int fd, const struct iovec *partes, int n) {
    pthread_once(&una_vez, preparar);
    if (es(fd, ARCHIVO)) rendirse("writev en un archivo de datos");
    return juntar_real(fd, partes, n);
}
ssize_t sendfile64(int a, int de, off64_t *lugar, size_t largo) {
    pthread_once(&una_vez, preparar);
    if (es(a, ARCHIVO)) return errno = EINVAL, -1;
    return pasar_real(a, de, lugar, largo);
}
ssize_t copy_file_range(int de, off64_t *x, int a, off64_t *y, size_t largo, unsigned modo) {
    pthread_once(&una_vez, preparar);
    if (es(a, ARCHIVO)) return errno = EXDEV, -1;
    return copiar_real(de, x, a, y, largo, modo);
}
void *mmap64(void *donde, size_t largo, int permiso, int modo, int fd, off64_t lugar) {
    pthread_once(&una_vez, preparar);
    if (es(fd, ARCHIVO) && (modo & MAP_SHARED) && (permiso & PROT_WRITE))
        rendirse("mmap de escritura en un archivo de datos");
    return mapa_real(donde, largo, permiso, modo, fd, lugar);
}
