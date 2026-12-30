/* Capa (LD_PRELOAD): mientras exista el archivo FALLA_MARCA, leer o escribir los archivos cuya
 * ruta empieza con FALLA_BASE da error, como un disco que se desconectó o se está muriendo.
 * Si la marca trae algo escrito, falla solo asentar: el último paso de guardar.
 * `pread64` es como lee SQLite. Ahí no se usa EIO: SQLite lo cuenta como base dañada, y desde
 * afuera no se distingue de un daño de verdad.
 *
 * Con FALLA_CUENTA, en cambio, anota ahí cada operación sobre FALLA_BASE, también las que cambian
 * nombres, y fallan las que van de FALLA_DESDE a FALLA_HASTA, contando desde 1, y FALLA_OTRA.
 * Con FALLA_SIEMPRE, una operación anotada igual a ese texto, o a una de sus líneas, falla siempre.
 * Con FALLA_HECHA, el cambio de nombre a esa ruta se hace, y dice que falló.
 * Ahí leer sí da EIO, como un disco de verdad: SQLite lo dirá como daño, y no lo es. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>

/* Le toca fallar a esta operación, según su número. Se anota sin pasar por esta capa. */
static int le_toca(const char *que, const char *ruta, int error) {
    static int cuenta = -1, numero;
    const char *base = getenv("FALLA_BASE"), *nombre = getenv("FALLA_CUENTA");
    if (!base || !nombre || strncmp(ruta, base, strlen(base))) return 0;
    int antes = errno;
    if (cuenta < 0)
        cuenta = (int)syscall(SYS_openat, AT_FDCWD, nombre, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    char linea[4200];
    int largo = snprintf(linea, sizeof linea, "%s %s\n", que, ruta + strlen(base));
    if (cuenta < 0 || syscall(SYS_write, cuenta, linea, largo) != largo) abort();
    int este = __atomic_add_fetch(&numero, 1, __ATOMIC_SEQ_CST);
    const char *desde = getenv("FALLA_DESDE"), *hasta = getenv("FALLA_HASTA");
    const char *otra = getenv("FALLA_OTRA");
    int toca = desde && este >= atoi(desde) && (!hasta || este <= atoi(hasta));
    toca |= otra && este == atoi(otra);
    const char *siempre = getenv("FALLA_SIEMPRE");
    toca |= siempre && strstr(siempre, linea) != NULL;
    errno = toca ? error : antes;
    return toca;
}

static int le_toca_a(const char *que, int fd, int error) {
    char enlace[64], ruta[4096];
    int antes = errno;
    snprintf(enlace, sizeof enlace, "/proc/self/fd/%d", fd);
    ssize_t largo = readlink(enlace, ruta, sizeof ruta - 1);
    errno = antes;
    if (largo < 0) return 0;
    ruta[largo] = 0;
    return le_toca(que, ruta, error);
}

static int falla(int fd, int error, int asienta) {
    const char *marca = getenv("FALLA_MARCA"), *base = getenv("FALLA_BASE");
    int antes = errno;
    char enlace[64], ruta[4096];
    if (!marca || !base || access(marca, F_OK)) {
        errno = antes;
        return 0;
    }
    struct stat datos;
    if (!asienta && !stat(marca, &datos) && datos.st_size > 0) {
        errno = antes;
        return 0;
    }
    snprintf(enlace, sizeof enlace, "/proc/self/fd/%d", fd);
    ssize_t largo = readlink(enlace, ruta, sizeof ruta - 1);
    errno = antes;
    if (largo < 0) return 0;
    ruta[largo] = 0;
    if (strncmp(ruta, base, strlen(base))) return 0;
    errno = error;
    return 1;
}

#define CAMBIAR(error, tipo, nombre, recibe, manda)                    \
    tipo nombre recibe {                                          \
        static tipo(*real) recibe;                                \
        if (!real) *(void **)&real = dlsym(RTLD_NEXT, #nombre);   \
        return le_toca_a(#nombre, fd, EIO) || falla(fd, error, #nombre[0] == 'f') ? -1 : real manda; \
    }

CAMBIAR(EIO, ssize_t, read, (int fd, void *a, size_t n), (fd, a, n))
CAMBIAR(EIO, ssize_t, write, (int fd, const void *de, size_t n), (fd, de, n))
CAMBIAR(ENODEV, ssize_t, pread64, (int fd, void *a, size_t n, off64_t donde), (fd, a, n, donde))
CAMBIAR(EIO, ssize_t, pwrite64, (int fd, const void *de, size_t n, off64_t donde), (fd, de, n, donde))
CAMBIAR(EIO, int, fsync, (int fd), (fd))
CAMBIAR(EIO, int, fdatasync, (int fd), (fd))

/* Lo que sigue solo falla según su número: con la marca, sigue igual que antes. */
#define CAMBIAR_SOLO(tipo, nombre, recibe, manda, toca)           \
    tipo nombre recibe {                                          \
        static tipo(*real) recibe;                                \
        if (!real) *(void **)&real = dlsym(RTLD_NEXT, #nombre);   \
        return toca ? -1 : real manda;                            \
    }

CAMBIAR_SOLO(int, ftruncate64, (int fd, off64_t n), (fd, n), le_toca_a("ftruncate", fd, EIO))
int rename(const char *de, const char *a) {
    static int (*real)(const char *, const char *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "rename");
    if (le_toca("rename", a, EIO)) return -1;
    const char *hecha = getenv("FALLA_HECHA");
    int r = real(de, a);
    return !r && hecha && !strcmp(hecha, a) ? (errno = EIO, -1) : r;
}
CAMBIAR_SOLO(int, unlink, (const char *cual), (cual), le_toca("unlink", cual, EIO))
CAMBIAR_SOLO(int, linkat, (int en, const char *de, int en_otra, const char *a, int modo),
             (en, de, en_otra, a, modo), le_toca("linkat", a, EIO))
CAMBIAR_SOLO(ssize_t, copy_file_range,
             (int de, off64_t *x, int a, off64_t *y, size_t n, unsigned modo),
             (de, x, a, y, n, modo), le_toca_a("copy_file_range", a, EIO))
int link(const char *de, const char *a) { return linkat(AT_FDCWD, de, AT_FDCWD, a, 0); }

static int abrir(const char *ruta, int modo, mode_t permisos) {
    static int (*real)(const char *, int, ...);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "open64");
    return le_toca("open", ruta, EIO) ? -1 : real(ruta, modo, permisos);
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

/* Mirar si un nombre está. Rust pregunta con `statx`, y con la ruta vacía si ya abrió el archivo. */
int statx(int en, const char *ruta, int modo, unsigned que, struct statx *datos) {
    static int (*real)(int, const char *, int, unsigned, struct statx *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "statx");
    /* glibc declara `ruta` como nunca nula, pero el núcleo la admite y hay quien pregunta así. Sin
     * `volatile`, gcc avisa de la comparación y puede borrarla. */
    const char *volatile sin_promesa = ruta;
    const char *dada = sin_promesa;
    int toca = dada && (*dada ? le_toca("statx", dada, EIO) : le_toca_a("statx", en, EIO));
    return toca ? -1 : real(en, ruta, modo, que, datos);
}
char *realpath(const char *ruta, char *real_) {
    static char *(*real)(const char *, char *);
    if (!real) *(void **)&real = dlsym(RTLD_NEXT, "realpath");
    return le_toca("realpath", ruta, EIO) ? NULL : real(ruta, real_);
}
