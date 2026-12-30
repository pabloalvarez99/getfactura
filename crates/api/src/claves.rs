//! Claves de las cuentas: Argon2id y freno a quien intenta adivinar. Sección 5 del contrato.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use getfactura_storage::{Almacen, Usuario};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::errores::ErrorApi;

/// Cada cálculo de Argon2 ocupa 19 MiB.
const CALCULOS_A_LA_VEZ: usize = 2;
const FALLAS_SEGUIDAS: u32 = 5;
const ESPERA: Duration = Duration::from_secs(30);
/// Llenarlo cuesta más de 30 segundos de cálculos: no sirve para borrar una espera.
const CUENTAS_VIGILADAS: usize = 10_000;

pub struct Claves {
    turnos: Arc<Semaphore>,
    intentos: Mutex<Intentos>,
    /// Se compara contra este cuando el usuario no existe, para gastar el mismo trabajo.
    hash_de_nadie: String,
}

impl Claves {
    pub fn nuevas() -> Result<Claves, String> {
        let mut nadie = [0; 32];
        getrandom::fill(&mut nadie).map_err(|error| format!("no hay azar seguro: {error}"))?;
        Ok(Claves {
            turnos: Arc::new(Semaphore::new(CALCULOS_A_LA_VEZ)),
            intentos: Mutex::default(),
            hash_de_nadie: calcular(&nadie)?,
        })
    }

    pub async fn cifrar(&self, clave: String) -> Result<String, ErrorApi> {
        self.con_turno(move || {
            calcular(clave.as_bytes()).map_err(|error| {
                eprintln!("getfactura: {error}");
                ErrorApi::ERROR_INTERNO
            })
        })
        .await
    }

    /// La cuenta, si la clave es la suya. El intento se cuenta antes de calcular: así
    /// muchos a la vez no pasan el límite.
    pub async fn comprobar(
        self: Arc<Self>,
        base: Arc<Almacen>,
        usuario: String,
        clave: String,
    ) -> Result<Usuario, ErrorApi> {
        let claves = self.clone();
        self.con_turno(move || {
            claves.con_intentos(|intentos| intentos.contar(&usuario, Instant::now()))?;
            let (cuenta, hash) = match base.usuario_y_clave(&usuario)? {
                Some((cuenta, hash)) => (Some(cuenta), hash),
                None => (None, claves.hash_de_nadie.clone()),
            };
            let coincide = Argon2::default()
                .verify_password(clave.as_bytes(), hash.as_str())
                .is_ok();
            let cuenta = cuenta
                .filter(|_| coincide)
                .ok_or(ErrorApi::CREDENCIALES_INVALIDAS)?;
            claves.con_intentos(|intentos| intentos.olvidar(&usuario));
            Ok(cuenta)
        })
        .await
    }

    fn con_intentos<T>(&self, tarea: impl FnOnce(&mut Intentos) -> T) -> T {
        tarea(&mut self.intentos.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// El turno viaja con el cálculo: si quien pidió se va, sigue ocupado hasta terminar.
    async fn con_turno<T: Send + 'static>(
        &self,
        tarea: impl FnOnce() -> Result<T, ErrorApi> + Send + 'static,
    ) -> Result<T, ErrorApi> {
        let turno: OwnedSemaphorePermit = self
            .turnos
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| ErrorApi::ERROR_INTERNO)?;
        tokio::task::spawn_blocking(move || {
            let _turno = turno;
            tarea()
        })
        .await
        .map_err(|_| ErrorApi::ERROR_INTERNO)?
    }
}

pub fn calcular(clave: &[u8]) -> Result<String, String> {
    Argon2::default()
        .hash_password(clave)
        .map(|hash| hash.to_string())
        .map_err(|error| format!("no se pudo proteger la clave: {error}"))
}

#[derive(Default)]
struct Intentos(HashMap<String, Cuenta>);

struct Cuenta {
    fallas: u32,
    ultima: Instant,
}

impl Intentos {
    /// Anota una falla por adelantado; `olvidar` la borra si la clave era buena.
    fn contar(&mut self, usuario: &str, ahora: Instant) -> Result<(), ErrorApi> {
        let usuario = usuario.to_ascii_lowercase();
        if !self.0.contains_key(&usuario) && self.0.len() >= CUENTAS_VIGILADAS {
            let vieja = self.0.iter().min_by_key(|(_, cuenta)| cuenta.ultima);
            if let Some(vieja) = vieja.map(|(usuario, _)| usuario.clone()) {
                self.0.remove(&vieja);
            }
        }
        let cuenta = self.0.entry(usuario).or_insert(Cuenta {
            fallas: 0,
            ultima: ahora,
        });
        if cuenta.fallas >= FALLAS_SEGUIDAS {
            let falta = ESPERA.saturating_sub(ahora.duration_since(cuenta.ultima));
            if !falta.is_zero() {
                return Err(ErrorApi::demasiados_intentos(falta));
            }
            cuenta.fallas = 0;
        }
        cuenta.fallas += 1;
        cuenta.ultima = ahora;
        Ok(())
    }

    fn olvidar(&mut self, usuario: &str) {
        self.0.remove(&usuario.to_ascii_lowercase());
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cinco_fallas_esperan_treinta_segundos() {
        let mut intentos = Intentos::default();
        let inicio = Instant::now();
        for _ in 0..5 {
            assert!(intentos.contar("ana", inicio).is_ok());
        }
        // Mayúsculas y minúsculas son la misma cuenta, y las otras no esperan.
        assert!(intentos.contar("ANA", inicio).is_err());
        assert!(intentos.contar("beto", inicio).is_ok());
        // Insistir durante la espera no la alarga.
        let casi = inicio + Duration::from_millis(29_999);
        assert!(intentos.contar("ana", casi).is_err());
        let despues = inicio + ESPERA;
        for _ in 0..5 {
            assert!(intentos.contar("ana", despues).is_ok());
        }
        assert!(intentos.contar("ana", despues).is_err());
    }

    #[test]
    fn una_clave_buena_borra_la_cuenta() {
        let mut intentos = Intentos::default();
        let ahora = Instant::now();
        for _ in 0..4 {
            assert!(intentos.contar("ana", ahora).is_ok());
        }
        intentos.olvidar("Ana");
        for _ in 0..5 {
            assert!(intentos.contar("ana", ahora).is_ok());
        }
    }

    #[test]
    fn el_contador_no_crece_sin_fin() {
        let mut intentos = Intentos::default();
        let inicio = Instant::now();
        for n in 0..CUENTAS_VIGILADAS as u64 + 50 {
            let momento = inicio + Duration::from_millis(n);
            assert!(intentos.contar(&format!("u{n}"), momento).is_ok());
        }
        assert_eq!(intentos.0.len(), CUENTAS_VIGILADAS);
        assert!(!intentos.0.contains_key("u0"));
    }

    /// La cuenta de las apps no tiene clave: es como un usuario que no existe, también en lo
    /// que demora.
    #[tokio::test]
    async fn con_la_cuenta_local_nadie_entra() {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let base = Almacen::abrir(&carpeta.path().join("getfactura.db")).expect("base");
        base.cuenta_local(1).expect("cuenta");
        let base = Arc::new(base);
        let claves = Arc::new(Claves::nuevas().expect("claves"));
        let mut menor = [Duration::MAX; 2];
        for clave in ["", "sin clave", "local", "una clave larga"] {
            for (lugar, usuario) in ["local", "fantasma"].into_iter().enumerate() {
                let inicio = Instant::now();
                let intento = claves
                    .clone()
                    .comprobar(base.clone(), usuario.into(), clave.into())
                    .await;
                assert!(intento.is_err(), "{usuario} {clave}");
                menor[lugar] = menor[lugar].min(inicio.elapsed());
            }
        }
        // Margen ancho a propósito: el PC puede estar ocupado.
        assert!(menor[0] > menor[1] / 4, "{menor:?}");
        assert!(menor[1] > menor[0] / 4, "{menor:?}");
    }

    /// Sin el cálculo de mentira, un usuario que no existe respondería miles de veces antes.
    #[tokio::test]
    async fn un_usuario_que_no_existe_tarda_lo_mismo() {
        let carpeta = tempfile::tempdir().expect("carpeta");
        let base = Almacen::abrir(&carpeta.path().join("getfactura.db")).expect("base");
        let claves = Arc::new(Claves::nuevas().expect("claves"));
        let hash = claves.cifrar("una clave larga".into()).await;
        let hash = hash.ok().expect("hash");
        base.crear_primer_usuario("ana", &hash, 1).expect("cuenta");
        let base = Arc::new(base);
        let mut menor = [Duration::MAX; 2];
        for _ in 0..3 {
            for (lugar, usuario) in ["ana", "fantasma"].into_iter().enumerate() {
                let inicio = Instant::now();
                let intento = claves
                    .clone()
                    .comprobar(base.clone(), usuario.into(), "equivocada".into())
                    .await;
                assert!(intento.is_err());
                menor[lugar] = menor[lugar].min(inicio.elapsed());
            }
        }
        // Margen ancho a propósito: el PC puede estar ocupado.
        assert!(menor[1] > menor[0] / 4, "{menor:?}");
    }
}
