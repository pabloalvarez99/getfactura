//! Envíos con cortes al azar en cada paso, contra un servidor en memoria que cuenta lo que recibe.
//! Contrato del envío, sección 8, E3: sin que la persona lo pida nunca recibe un documento más de
//! dos veces, y la segunda solo después de decir tres veces, durante una hora, que no lo tenía.
//!
//! `GETFACTURA_ENVIOS` dice cuántos, y `GETFACTURA_SEMILLA` repite una corrida.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use getfactura_domain::envio::DelEnvio;

use super::*;
use crate::UltimoFolio;

const HILOS: u64 = 8;
/// Los documentos de cada base.
const TANDA: u64 = 20;
const PASOS: [Paso; 4] = [
    Paso::Preparar,
    Paso::Confirmar,
    Paso::Terminar,
    Paso::Entregar,
];

struct Azar(u64);

impl Azar {
    fn hasta(&mut self, tope: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % tope
    }

    /// Una de cada `tantas`.
    fn toca(&mut self, tantas: u64) -> bool {
        self.hasta(tantas) == 0
    }
}

/// Lo que el servidor sabe de un documento. El tiempo es el que el programa ha andado.
#[derive(Default)]
struct Recibo {
    solo: u32,
    a_mano: u32,
    bytes: Vec<u8>,
    /// Desde cuándo dice que lo tiene.
    lo_dice: Duration,
    /// Lo que ha dicho desde la última vez que lo mandaron: cuántos «no lo tengo», y el primero.
    dijo_no: u32,
    primer_no: Duration,
    track_id: u64,
}

#[derive(Default)]
struct Servidor {
    recibos: BTreeMap<String, Recibo>,
    numero: u64,
}

struct Prueba {
    mesa: Option<Mesa>,
    ruta: PathBuf,
    azar: Azar,
    servidor: Servidor,
    /// Lo que ha andado el programa entre todas sus veces.
    andado: Duration,
    copia: Option<Vec<u8>>,
    respaldo: Option<Vec<u8>>,
    /// De cada diez respuestas, cuántas no se entienden.
    confuso: u64,
    /// Las respuestas que no alcanzaron a guardarse, los cortes al salir y las copias puestas.
    cuenta: [u32; 4],
}

impl Prueba {
    fn mesa(&mut self) -> &mut Mesa {
        self.mesa.as_mut().unwrap()
    }

    fn matar(&mut self) {
        let Mesa { _dir, almacen, .. } = self.mesa.take().unwrap();
        drop(almacen);
        self.guardar_dir(_dir);
    }

    fn guardar_dir(&mut self, dir: TempDir) {
        // El reloj del programa nuevo parte de cualquier punto, y la fecha también cambia.
        let dias = self.azar.hasta(2000) as i64 - 1000;
        self.mesa = Some(Mesa {
            _dir: dir,
            ruta: self.ruta.clone(),
            almacen: abrir(&self.ruta),
            momento: Momento {
                hora: AHORA + time::Duration::days(dias),
                andando: Duration::from_secs(self.azar.hasta(1_000_000)),
            },
        });
    }

    fn pasan(&mut self, segundos: u64) {
        self.andado += Duration::from_secs(segundos);
        self.mesa().pasan(segundos);
    }

    /// Con el programa cerrado, `cambio` toca los archivos.
    fn cerrada(&mut self, cambio: impl FnOnce(&mut Prueba)) {
        let Mesa { _dir, almacen, .. } = self.mesa.take().unwrap();
        drop(almacen);
        cambio(self);
        self.guardar_dir(_dir);
    }

    fn copiar(&mut self) {
        if self.azar.toca(2) {
            return self.cerrada(|p| p.copia = Some(fs::read(&p.ruta).unwrap()));
        }
        let archivo = self.ruta.with_extension("respaldo");
        let _ = fs::remove_file(&archivo);
        if self.mesa().almacen.respaldar(&archivo).is_ok() {
            self.respaldo = Some(fs::read(&archivo).unwrap());
        }
    }

    /// Pone la última copia: con `cp`, o recuperando el respaldo.
    fn volver_atras(&mut self) {
        if self.azar.toca(2) {
            let Some(copia) = self.copia.clone() else {
                return;
            };
            self.cuenta[2] += 1;
            return self.cerrada(|p| fs::write(&p.ruta, copia).unwrap());
        }
        let Some(respaldo) = self.respaldo.clone() else {
            return;
        };
        self.cuenta[3] += 1;
        self.cerrada(|p| {
            let archivo = p.ruta.with_extension("respaldo");
            fs::write(&archivo, respaldo).unwrap();
            let ahora = AHORA.unix_timestamp();
            let hecho = Almacen::restaurar_prueba(&archivo, &p.ruta, ahora).unwrap();
            fs::remove_file(hecho.anterior.unwrap()).unwrap();
        });
    }

    fn reanudar(&mut self) {
        let corta = self.azar.toca(5);
        let almacen = &self.mesa().almacen;
        let Some(pausa) = almacen.pausa().unwrap() else {
            return;
        };
        let usados: Vec<UltimoFolio> = pausa.conocidos.into_iter().map(|c| c.ultimo).collect();
        if corta {
            fallando(Paso::Terminar, corte, || {
                almacen.reanudar(&usados, AHORA).unwrap_err();
            });
            self.matar();
        } else {
            almacen.reanudar(&usados, AHORA).unwrap();
        }
    }

    fn enviar(&mut self, tarea: &Tarea) {
        if self.azar.toca(4) {
            // El disco falla en un paso. Nadie abrió la conexión.
            let paso = PASOS[self.azar.hasta(4) as usize];
            let mesa = self.mesa();
            fallando(paso, corte, || {
                mesa.almacen.salir(tarea, mesa.momento).unwrap_err();
            });
            self.cuenta[1] += 1;
            if self.azar.toca(2) {
                self.matar();
            }
            return;
        }
        let mesa = self.mesa();
        let (salida, enviable) = mesa.almacen.salir(tarea, mesa.momento).unwrap();
        let id = &tarea.documento_id;
        let a_mano = mesa.almacen.envio(&tarea.empresa_id, id).unwrap().0.a_mano;
        if self.azar.toca(12) {
            // Muere antes del primer byte, o no hay internet.
            if self.azar.toca(2) {
                return self.matar();
            }
            return self.contestan(&salida, Hecho::AlEnviar(AlEnviar::NoSalio));
        }
        let llega = !self.azar.toca(4);
        if llega {
            self.servidor.numero += 1;
            let numero = self.servidor.numero;
            // Casi siempre se sabe al tiro; a veces, horas después.
            let demora = if self.azar.toca(2) {
                self.azar.hasta(8 * 3600)
            } else {
                self.azar.hasta(120)
            };
            let recibo = self.servidor.recibos.entry(id.clone()).or_default();
            if a_mano {
                recibo.a_mano += 1;
            } else {
                recibo.solo += 1;
                assert!(recibo.solo <= 2, "{id} llegó tres veces");
                if recibo.solo == 2 {
                    let paso = self.andado - recibo.primer_no;
                    assert!(recibo.dijo_no >= 3, "{id}: {} no", recibo.dijo_no);
                    assert!(paso >= Duration::from_hours(1), "{id}: {paso:?}");
                }
            }
            assert!(recibo.bytes.is_empty() || recibo.bytes == enviable.xml() || a_mano);
            recibo.bytes = enviable.xml().to_vec();
            recibo.track_id = numero;
            recibo.dijo_no = 0;
            recibo.lo_dice = self.andado + Duration::from_secs(demora);
        }
        let hecho = match (llega, self.azar.hasta(2)) {
            (true, 0) | (false, _) => AlEnviar::SinSaber,
            (true, _) => AlEnviar::Recibido {
                track_id: self.servidor.numero,
            },
        };
        self.contestan(&salida, Hecho::AlEnviar(hecho));
    }

    fn preguntar(&mut self, tarea: &Tarea) {
        // Armarlo es lento, y casi siempre ya está.
        if self.azar.toca(8) {
            let mesa = self.mesa();
            mesa.almacen.sobre(tarea, mesa.momento).unwrap();
        }
        let andado = self.andado;
        let confusa = self.azar.hasta(10) < self.confuso;
        let dado = self.azar.hasta(9) + 1;
        let recibo = self.servidor.recibos.get_mut(&tarea.documento_id);
        let hecho = match (tarea.toca, recibo) {
            _ if confusa => Hecho::NoSeEntendio,
            (Toca::PreguntarPorEnvio(_), Some(_)) => Hecho::DelEnvio(match dado {
                1..=5 => DelEnvio::SinResultado,
                6 => DelEnvio::Rechazado,
                7 => DelEnvio::ConReparos,
                _ => DelEnvio::Aceptado,
            }),
            (Toca::PreguntarPorDocumento, Some(recibo)) if recibo.lo_dice <= andado => {
                Hecho::DelDocumento(DelDocumento::Llego)
            }
            (Toca::PreguntarPorDocumento, recibo) => {
                if let Some(recibo) = recibo {
                    if recibo.dijo_no == 0 {
                        recibo.primer_no = andado;
                    }
                    recibo.dijo_no += 1;
                }
                FAU
            }
            otra => panic!("{:?} sin haberlo recibido", otra.0),
        };
        self.contestan(tarea, hecho);
    }

    /// Entre la respuesta y guardarla puede morir.
    fn contestan(&mut self, tarea: &Tarea, hecho: Hecho) {
        if self.azar.toca(5) {
            self.cuenta[0] += 1;
            return self.matar();
        }
        self.mesa().contestan(tarea, hecho);
    }
}

fn una_tanda(semilla: u64, con_copias: bool) -> ([u32; 4], [u32; 3]) {
    let cuantos = TANDA as usize;
    let mesa = Mesa::nueva();
    mesa.almacen
        .pedir_folios("e", Tipo::Factura, cuantos as u32, AHORA)
        .unwrap();
    let ids: Vec<String> = (0..cuantos)
        .map(|n| mesa.factura("e", &n.to_string()))
        .collect();
    let mut p = Prueba {
        ruta: mesa.ruta.clone(),
        mesa: Some(mesa),
        azar: Azar(semilla | 1),
        servidor: Servidor::default(),
        andado: Duration::ZERO,
        copia: None,
        respaldo: None,
        confuso: 0,
        cuenta: [0; 4],
    };
    p.confuso = [1, 1, 7][p.azar.hasta(3) as usize];
    let mut vueltas = 0;
    // Al final no se vuelve atrás, para que todos terminen.
    let revuelto = cuantos * 40;
    loop {
        vueltas += 1;
        assert!(vueltas < revuelto * 20, "no termina: {semilla}");
        if con_copias && vueltas < revuelto && p.azar.toca(40) {
            p.volver_atras();
        }
        if vueltas >= revuelto || p.azar.toca(4) {
            p.reanudar();
        }
        if p.azar.toca(6) || vueltas >= revuelto {
            // La persona pide enviar y, menos veces, reintentar.
            let id = &ids[p.azar.hasta(cuantos as u64) as usize];
            let nuevo = p.mesa().va(id).estado == Estado::Firmado;
            if nuevo || p.azar.toca(10) {
                let momento = p.mesa().momento;
                match p.mesa().almacen.pedir_envio("e", id, momento) {
                    Ok(_) | Err(ErrorAlmacen::NoSeEnvia(_) | ErrorAlmacen::EnPausa) => {}
                    Err(error) => panic!("{error:?}"),
                }
            }
        }
        match p.mesa().toca() {
            Some(tarea) if tarea.toca == Toca::Enviar => {
                // Una copia de justo antes de salir es la que más daño haría.
                if con_copias && p.azar.toca(3) {
                    p.copiar();
                }
                p.enviar(&tarea);
            }
            Some(tarea) => p.preguntar(&tarea),
            None => {
                let segundos = 1 + p.azar.hasta(900);
                p.pasan(segundos);
            }
        }
        if p.azar.toca(30) {
            p.matar();
        }
        if vueltas >= revuelto && vueltas % 50 == 0 {
            let quedan = ids.iter().filter(|id| {
                let estado = p.mesa.as_ref().unwrap().va(id).estado;
                !estado.es_final()
                    && !matches!(estado, Estado::RecibidoSinResultado | Estado::Detenido(_))
            });
            if quedan.count() == 0 {
                break;
            }
        }
    }
    let recibos = p.servidor.recibos.values();
    let suma = |cual: fn(&Recibo) -> bool| recibos.clone().filter(|r| cual(r)).count() as u32;
    (
        p.cuenta,
        [
            suma(|r| r.solo > 0),
            suma(|r| r.solo == 2),
            suma(|r| r.a_mano > 0),
        ],
    )
}

fn variable(nombre: &str, si_no: u64) -> u64 {
    std::env::var(nombre).map_or(si_no, |texto| texto.parse().unwrap())
}

#[test]
fn envios_con_cortes_al_azar_no_se_duplican() {
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let semilla = variable("GETFACTURA_SEMILLA", ahora.unwrap().as_nanos() as u64);
    let total = variable("GETFACTURA_ENVIOS", 160);
    println!("GETFACTURA_SEMILLA={semilla}");
    let (mut cuenta, mut llegaron) = ([0; 4], [0; 3]);
    // La mitad de las bases nunca vuelve atrás: en ellas se usa el reenvío automático.
    let tandas = total.div_ceil(TANDA);
    let turno = AtomicU64::new(0);
    std::thread::scope(|hilos| {
        let hilos: Vec<_> = (0..HILOS)
            .map(|_| {
                hilos.spawn(|| {
                    let mut hechas = vec![];
                    loop {
                        let n = turno.fetch_add(1, Ordering::Relaxed);
                        if n >= tandas {
                            return hechas;
                        }
                        let suya = semilla.wrapping_add(n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
                        hechas.push(una_tanda(suya, n.is_multiple_of(2)));
                    }
                })
            })
            .collect();
        for (suya, suyos) in hilos.into_iter().flat_map(|hilo| hilo.join().unwrap()) {
            for (suma, uno) in cuenta.iter_mut().zip(suya) {
                *suma += uno;
            }
            for (suma, uno) in llegaron.iter_mut().zip(suyos) {
                *suma += uno;
            }
        }
    });
    let [sin_guardar, al_salir, copias, respaldos] = cuenta;
    let [una, dos, a_mano] = llegaron;
    println!(
        "{total} envíos: {sin_guardar} respuestas sin guardar, {al_salir} cortes al salir, \
         {copias} copias con cp, {respaldos} respaldos recuperados. Llegaron {una}; {dos} dos veces \
         sin pedirlo, y {a_mano} también a pedido"
    );
    assert!(
        cuenta.iter().all(|n| *n > 0) && dos > 0,
        "{cuenta:?} {llegaron:?}"
    );
}
