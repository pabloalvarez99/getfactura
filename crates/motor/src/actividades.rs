//! Los códigos de actividad del SII, que piden las facturas y las notas. Contrato fiscal, sección 9.
use getfactura_domain::Accion::Administrar;
use getfactura_domain::ErrorValidacion;
use serde::{Deserialize, Serialize};

use crate::entrada::leer_json;
use crate::{Acceso, ErrorMotor, Motor};

/// De 6 cifras y como texto: varios empiezan con 0. Lo que llega y lo que sale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actividades {
    actividades: Vec<String>,
}

impl Motor {
    pub fn actividades(&self, acceso: &Acceso) -> Result<Actividades, ErrorMotor> {
        let codigos = self.almacen.actividades(&acceso.empresa)?;
        Ok(Actividades {
            actividades: codigos
                .iter()
                .map(|codigo| format!("{codigo:06}"))
                .collect(),
        })
    }

    /// Reemplaza a los que había. Que un código exista en la lista del SII no se revisa.
    pub fn guardar_actividades(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
    ) -> Result<Actividades, ErrorMotor> {
        acceso.exigir(Administrar)?;
        let datos: Actividades = leer_json(cuerpo)?;
        let codigos: Option<Vec<u32>> = datos.actividades.iter().map(|t| leer_codigo(t)).collect();
        let codigos = codigos.ok_or_else(|| ErrorValidacion {
            codigo: "empresa.actividades",
            mensaje: "Cada código de actividad del SII tiene 6 cifras.".into(),
        })?;
        self.almacen
            .guardar_actividades(&acceso.empresa, &codigos)?;
        self.actividades(acceso)
    }
}

fn leer_codigo(texto: &str) -> Option<u32> {
    let son_cifras = texto.len() == 6 && texto.bytes().all(|b| b.is_ascii_digit());
    son_cifras.then(|| texto.parse().ok()).flatten()
}
