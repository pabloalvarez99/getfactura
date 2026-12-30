//! Los caminos que encontró un modelo aparte, contra los estados de verdad. Cómo se
//! generaron: `caminos/juntar.py`.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::time::Duration;

use getfactura_domain::envio::{
    AlEnviar, DelDocumento, DelEnvio, Estado, Hecho, Motivo, Seguimiento, Toca,
};

const HORA: Duration = Duration::from_secs(3600);

/// El documento, su respaldo y lo que recibió el servidor.
struct Mundo {
    ahora: Seguimiento,
    respaldo: Option<Seguimiento>,
    salidas: u32,
    a_mano: u32,
}

impl Mundo {
    fn pasa(&mut self, hecho: Hecho) {
        self.ahora = self.ahora.siguiente(hecho).unwrap();
    }

    fn sale(&mut self, respuesta: AlEnviar) {
        assert_eq!(self.ahora.toca(), Toca::Enviar);
        self.pasa(Hecho::Sale);
        assert_eq!(self.ahora.estado, Estado::Enviando);
        if respuesta != AlEnviar::NoSalio {
            self.salidas += 1;
            self.a_mano += u32::from(self.ahora.a_mano);
        }
        self.pasa(Hecho::AlEnviar(respuesta));
    }

    fn contesta(&mut self, respuesta: DelDocumento) {
        assert_eq!(self.ahora.toca(), Toca::PreguntarPorDocumento);
        self.pasa(Hecho::DelDocumento(respuesta));
    }

    /// Dos en menos de una hora no bastan, y tres tampoco.
    fn tres_veces_no(&mut self) {
        let antes = self.ahora.estado;
        for espera in [HORA / 4, HORA / 4, HORA / 2] {
            self.contesta(DelDocumento::NoLlego);
            assert_eq!(self.ahora.estado, antes);
            self.pasa(Hecho::Paso(espera));
        }
        self.contesta(DelDocumento::NoLlego);
    }

    fn del_envio(&mut self, respuesta: DelEnvio) {
        assert!(matches!(self.ahora.pregunta(), Toca::PreguntarPorEnvio(_)));
        self.pasa(Hecho::DelEnvio(respuesta));
    }

    fn dar(&mut self, paso: &str) {
        let track_id = u64::from(self.salidas) + 1;
        match paso {
            "pedir" => self.pasa(Hecho::Pidio),
            "respaldar" => self.respaldo = Some(self.ahora),
            "recuperar" => {
                self.ahora = self.respaldo.unwrap();
                self.pasa(Hecho::EsCopia);
            }
            // Lo que se supo en la pausa se conserva.
            "reanudar" => {}
            "sale:0" => self.sale(AlEnviar::Recibido { track_id }),
            "sale:1" => self.sale(AlEnviar::NoRecibido { status: 1 }),
            "sale:mudo_llega" | "sale:mudo_no" | "sale:3" | "sale:9" => {
                self.sale(AlEnviar::SinSaber);
            }
            "sale:antes" => self.sale(AlEnviar::NoSalio),
            "dte:3FAU" => self.tres_veces_no(),
            "dte:DOK" => self.contesta(DelDocumento::Llego),
            "dte:DNK" => self.contesta(DelDocumento::NoCalza),
            "dte:EMP" => self.contesta(DelDocumento::Otro),
            "env:EPR" => self.del_envio(DelEnvio::Aceptado),
            "env:RFR" => self.del_envio(DelEnvio::SobreRechazado),
            "env:24h" => {
                self.pasa(Hecho::Paso(23 * HORA));
                self.del_envio(DelEnvio::SinResultado);
                assert_eq!(self.ahora.estado, Estado::Recibido);
                self.pasa(Hecho::Paso(HORA));
            }
            "mano:FAU" => {
                self.pasa(Hecho::Pidio);
                self.contesta(DelDocumento::NoLlego);
            }
            "mano:3FAU" => {
                self.pasa(Hecho::Pidio);
                self.tres_veces_no();
            }
            "mano:DOK" => {
                self.pasa(Hecho::Pidio);
                self.contesta(DelDocumento::Llego);
            }
            otro => panic!("paso sin traducir: {otro}"),
        }
    }
}

fn nombre(estado: Estado) -> &'static str {
    match estado {
        Estado::Firmado => "firmado",
        Estado::PorEnviar => "por_enviar",
        Estado::Enviando => "enviando",
        Estado::SinSaber => "sin_saber",
        Estado::Recibido => "recibido",
        Estado::RecibidoSinResultado => "recibido_sin_resultado",
        Estado::Detenido(_) => "detenido",
        Estado::EnvioRechazado => "envio_rechazado",
        Estado::Aceptado => "aceptado",
        Estado::ConReparos => "con_reparos",
        Estado::Rechazado => "rechazado",
    }
}

/// Sigue solo, lo puede seguir la persona, o al menos se puede volver a preguntar.
fn tiene_salida(s: Seguimiento) -> bool {
    s.toca() != Toca::Nada || s.siguiente(Hecho::Pidio).is_ok() || s.pregunta() != Toca::Nada
}

#[test]
fn los_caminos_del_modelo_dan_lo_mismo_aqui() {
    let texto = include_str!("caminos/caminos.txt");
    let (lista, caminos) = texto.split_once("\n\n").unwrap();
    let pasos: HashMap<char, (&str, &str)> = lista
        .lines()
        .skip(1)
        .map(|linea| {
            let mut partes = linea.split(' ');
            let letra = partes.next().unwrap().chars().next().unwrap();
            (letra, (partes.next().unwrap(), partes.next().unwrap()))
        })
        .collect();
    let mut camino = String::new();
    let (mut cuantos, mut dados) = (0, 0);
    for linea in caminos.lines() {
        let (resto, cuentas) = linea.split_at(linea.len() - 2);
        let iguales = resto.chars().next().unwrap().to_digit(36).unwrap();
        camino.truncate(iguales as usize);
        camino.push_str(&resto[1..]);
        let mut mundo = Mundo {
            ahora: Seguimiento::default(),
            respaldo: None,
            salidas: 0,
            a_mano: 0,
        };
        for (n, letra) in camino.chars().enumerate() {
            let (paso, estado) = pasos[&letra];
            mundo.dar(paso);
            let caso = || {
                let hechos: Vec<_> = camino.chars().take(n + 1).map(|l| pasos[&l].0).collect();
                hechos.join(" ")
            };
            assert_eq!(nombre(mundo.ahora.estado), estado, "{}", caso());
            assert!(tiene_salida(mundo.ahora), "sin salida: {}", caso());
            dados += 1;
        }
        assert_eq!(
            format!("{}{}", mundo.salidas, mundo.a_mano),
            cuentas,
            "{camino}"
        );
        assert!(mundo.salidas - mundo.a_mano <= 2, "{camino}");
        cuantos += 1;
    }
    println!("{cuantos} caminos, {dados} pasos");
    assert_eq!(cuantos, 12_645);
}

/// Una falla del camino, no de la traducción: si cambia un motivo, se nota aquí.
#[test]
fn los_motivos_no_se_confunden() {
    let sin_saber = Seguimiento {
        estado: Estado::SinSaber,
        ..Seguimiento::default()
    };
    for (respuesta, motivo, se_reintenta) in [
        (DelDocumento::NoCalza, Motivo::NoCalza, false),
        (DelDocumento::Anulado, Motivo::Anulado, false),
        (DelDocumento::Otro, Motivo::Otro, true),
    ] {
        let ahora = sin_saber.siguiente(Hecho::DelDocumento(respuesta)).unwrap();
        assert_eq!(ahora.estado, Estado::Detenido(motivo));
        assert_eq!(ahora.siguiente(Hecho::Pidio).is_ok(), se_reintenta);
        let copia = ahora.siguiente(Hecho::EsCopia).unwrap();
        assert_eq!(copia.estado == ahora.estado, !se_reintenta);
    }
}
