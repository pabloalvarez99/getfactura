//! Funciones en C para las apps. Contrato, sección 12; el encabezado es `getfactura.h`.
//!
//! Aquí solo se pasa de punteros a tipos de Rust y de vuelta: es el único archivo con `unsafe`.
//! Lo demás está en `puente.rs`.
#![deny(unsafe_code)]

mod puente;

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

use getfactura_storage::{ErrorAlmacen, Llave, Llavero};

pub use puente::Getfactura;

/// # Safety
/// `base` es `NULL` o un texto terminado en cero. `error` es `NULL` o un lugar donde escribir.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_abrir(
    base: *const c_char,
    error: *mut *mut c_char,
) -> *mut Getfactura {
    // SAFETY: quien llama cumple lo que pide `leer`.
    let abierta = puente::abrir(unsafe { leer(base) });
    // SAFETY: quien llama cumple lo que pide `responder`.
    unsafe { responder(abierta, error) }
}

/// Las funciones con que la app guarda la llave de una base de prueba.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GetfacturaLlavero {
    contexto: *mut c_void,
    leer: Option<unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int>,
    guardar: Option<unsafe extern "C" fn(*mut c_void, *const u8) -> c_int>,
}

/// # Safety
/// `base` y `error`, como en `getfactura_abrir`. `llavero` es `NULL` o se puede leer; su contexto y
/// sus funciones valen hasta `getfactura_cerrar`, desde cualquier hilo, y usan 32 bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_abrir_prueba(
    base: *const c_char,
    llavero: *const GetfacturaLlavero,
    error: *mut *mut c_char,
) -> *mut Getfactura {
    // SAFETY: es `NULL` o quien llama promete que se puede leer. Se copia: después no se mira más.
    let llavero = unsafe { llavero.as_ref() }.and_then(|llavero| {
        Some(LlaveroDeLaApp {
            contexto: llavero.contexto,
            leer: llavero.leer?,
            guardar: llavero.guardar?,
        })
    });
    let llavero = llavero.map(|llavero| Box::new(llavero) as Box<dyn Llavero>);
    // SAFETY: quien llama cumple lo que pide `leer`.
    let abierta = puente::abrir_prueba(unsafe { leer(base) }, llavero);
    // SAFETY: quien llama cumple lo que pide `responder`.
    unsafe { responder(abierta, error) }
}

struct LlaveroDeLaApp {
    contexto: *mut c_void,
    leer: unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int,
    guardar: unsafe extern "C" fn(*mut c_void, *const u8) -> c_int,
}

// SAFETY: el contexto no se mira aquí, solo se devuelve; la app promete que sirve en cualquier hilo.
#[allow(unsafe_code)]
unsafe impl Send for LlaveroDeLaApp {}
// SAFETY: lo mismo.
#[allow(unsafe_code)]
unsafe impl Sync for LlaveroDeLaApp {}

impl Llavero for LlaveroDeLaApp {
    #[allow(unsafe_code)]
    fn leer(&self) -> Result<Option<Llave>, ErrorAlmacen> {
        // SAFETY: las promesas de `getfactura_abrir_prueba`, y `llave` tiene los 32 bytes.
        Llave::desde(
            |llave| match unsafe { (self.leer)(self.contexto, llave.as_mut_ptr()) } {
                1 => Ok(true),
                0 => Ok(false),
                _ => Err(ErrorAlmacen::LlaveNoSirve(
                    "No se pudo leer la llave de tus documentos de prueba en este equipo. Vuelve a \
                 intentarlo.",
                )),
            },
        )
    }

    #[allow(unsafe_code)]
    fn guardar(&self, llave: &Llave) -> Result<(), ErrorAlmacen> {
        // SAFETY: las promesas de `getfactura_abrir_prueba`, y son 32 bytes.
        match unsafe { (self.guardar)(self.contexto, llave.secreto().as_ptr()) } {
            0 => Ok(()),
            _ => Err(ErrorAlmacen::LlaveNoSirve(
                "No se pudo guardar la llave de tus documentos de prueba en este equipo. Vuelve a \
                 intentarlo.",
            )),
        }
    }
}

/// # Safety
/// `error` es `NULL` o un lugar donde escribir.
#[allow(unsafe_code)]
unsafe fn responder(
    abierta: Result<Getfactura, String>,
    error: *mut *mut c_char,
) -> *mut Getfactura {
    let (app, aviso) = match abierta {
        Ok(app) => (Box::into_raw(Box::new(app)), ptr::null_mut()),
        Err(aviso) => (ptr::null_mut(), entregar(aviso)),
    };
    if error.is_null() {
        // SAFETY: es `NULL` o lo acaba de crear `entregar`.
        unsafe { getfactura_soltar(aviso) };
    } else {
        // SAFETY: no es `NULL` y quien llama promete que se puede escribir ahí.
        unsafe { error.write(aviso) };
    }
    app
}

/// # Safety
/// `app` es `NULL` o lo que devolvió uno de los dos `abrir`, sin cerrar. `pedido` es `NULL` o un
/// texto terminado en cero.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_pedir(
    app: *mut Getfactura,
    pedido: *const c_char,
) -> *mut c_char {
    // SAFETY: es `NULL` o sigue abierta. Varios hilos pueden leerla: `Getfactura` es `Sync`.
    let app = unsafe { app.as_ref() };
    // SAFETY: quien llama cumple lo que pide `leer`.
    entregar(puente::pedir(app, unsafe { leer(pedido) }))
}

/// # Safety
/// `base` y `respaldo` son `NULL` o textos terminados en cero.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_revisar_respaldo(
    base: *const c_char,
    respaldo: *const c_char,
) -> *mut c_char {
    // SAFETY: quien llama cumple lo que pide `leer`.
    let (base, respaldo) = unsafe { (leer(base), leer(respaldo)) };
    entregar(puente::revisar_respaldo(base, respaldo))
}

/// # Safety
/// `base` y `respaldo` son `NULL` o textos terminados en cero.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_recuperar_respaldo(
    base: *const c_char,
    respaldo: *const c_char,
) -> *mut c_char {
    // SAFETY: quien llama cumple lo que pide `leer`.
    let (base, respaldo) = unsafe { (leer(base), leer(respaldo)) };
    entregar(puente::recuperar_respaldo(base, respaldo))
}

/// # Safety
/// `texto` es `NULL` o lo entregó el puente y no se ha soltado.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_soltar(texto: *mut c_char) {
    if !texto.is_null() {
        // SAFETY: lo creó `CString::into_raw` en `entregar` y se suelta una sola vez.
        drop(unsafe { CString::from_raw(texto) });
    }
}

/// # Safety
/// `app` es `NULL` o lo que devolvió uno de los dos `abrir`, sin cerrar y sin pedidos en curso.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn getfactura_cerrar(app: *mut Getfactura) {
    if !app.is_null() {
        // SAFETY: la creó `Box::into_raw` en `responder` y se cierra una sola vez.
        puente::cerrar(unsafe { Box::from_raw(app) });
    }
}

/// # Safety
/// `texto` es `NULL` o un texto terminado en cero que no cambia mientras se usa.
#[allow(unsafe_code)]
unsafe fn leer<'a>(texto: *const c_char) -> Option<&'a CStr> {
    // SAFETY: no es `NULL`, y lo demás lo promete quien llama.
    (!texto.is_null()).then(|| unsafe { CStr::from_ptr(texto) })
}

/// Es JSON: un cero adentro iría escrito `\u0000`, así que siempre se puede.
fn entregar(json: String) -> *mut c_char {
    CString::new(json).unwrap_or_default().into_raw()
}
