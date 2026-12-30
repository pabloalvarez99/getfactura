//! El primer borrador, antes de conocer la empresa. Solo para las apps: no tiene ruta en la API.
use getfactura_domain::{Contenido, Perfil, perfil};
use getfactura_storage::{Creado, ErrorAlmacen, Inicial, Usuario};
use serde::Serialize;

use crate::borradores::{
    BorradorNuevo, BorradorVisto, Calculo, ContenidoVisto, NetoVisto, TotalesVistos, totales, vista,
};
use crate::entrada::leer_json;
use crate::formas::EmpresaVista;
use crate::{Clave, ErrorMotor, Motor, avisos};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BorradorInicial {
    pub version: i64,
    pub contenido: ContenidoVisto,
    pub totales: TotalesVistos,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Empezado {
    pub empresa: EmpresaVista,
    pub borrador: Option<BorradorVisto>,
}

impl Motor {
    /// La cuenta de una app, que no usa clave. La crea o devuelve la que hay.
    pub fn cuenta_local(&self, ahora: i64) -> Result<Usuario, ErrorMotor> {
        Ok(self.almacen.cuenta_local(ahora)?)
    }

    pub fn calcular_sin_empresa(
        &self,
        pais: &str,
        cuerpo: &[u8],
    ) -> Result<TotalesVistos, ErrorMotor> {
        let calculo: Calculo = leer_json(cuerpo)?;
        calculo.totales(perfil(pais)?)
    }

    /// El precio neto de uno que se acordó con IVA incluido. No guarda nada.
    pub fn quitar_iva(&self, pais: &str, con_iva: &str) -> Result<NetoVisto, ErrorMotor> {
        NetoVisto::buscar(perfil(pais)?, con_iva)
    }

    pub fn borrador_inicial(
        &self,
        usuario_id: &str,
    ) -> Result<Option<BorradorInicial>, ErrorMotor> {
        let Some(inicial) = self.almacen.inicial(usuario_id)? else {
            return Ok(None);
        };
        let (perfil, contenido) = releer(&inicial)?;
        ver(perfil, contenido, inicial.version).map(Some)
    }

    /// `version` es la que se leyó, o `None` si es nuevo.
    pub fn guardar_inicial(
        &self,
        usuario_id: &str,
        pais: &str,
        cuerpo: &[u8],
        version: Option<i64>,
        ahora: i64,
    ) -> Result<BorradorInicial, ErrorMotor> {
        let (perfil, contenido) = leer(pais, cuerpo)?;
        // `leer` ya comprobó que es UTF-8.
        let texto = std::str::from_utf8(cuerpo).map_err(|_| avisos::JSON_INVALIDO)?;
        let guardado =
            self.almacen
                .guardar_inicial(usuario_id, perfil.pais, texto, version, ahora)?;
        ver(perfil, contenido, guardado.version)
    }

    /// Crea la empresa con el cuerpo de `POST /empresas` y pasa a ella el borrador inicial.
    pub fn empezar(
        &self,
        usuario_id: &str,
        cuerpo: &[u8],
        clave: Option<&str>,
        ahora: i64,
    ) -> Result<Creado<Empezado>, ErrorMotor> {
        // La ruta va aquí para que no se confunda con la de crear empresa.
        let clave = Clave {
            ruta: "/empezar",
            clave,
        };
        let (perfil, ficha, repeticion) = self.leer_empresa(usuario_id, cuerpo, clave)?;
        let base = &self.almacen;
        let creado = base.empezar(perfil.pais, &ficha, &repeticion, ahora, |inicial| {
            let leido = releer(inicial).map(|(_, contenido)| contenido);
            leido.map_err(|error| ErrorAlmacen::Interno(error.detalle.unwrap_or_default()))
        })?;
        let (empresa, borrador) = creado.valor;
        let borrador = borrador
            .map(|borrador| vista(base, perfil, &empresa.id, borrador))
            .transpose()?;
        Ok(Creado {
            valor: Empezado {
                empresa: self.ver_empresa_de(usuario_id, empresa)?,
                borrador,
            },
            repetido: creado.repetido,
        })
    }
}

/// Si el de un respaldo se podría mostrar después.
pub fn se_entiende(inicial: &Inicial) -> Result<(), ErrorAlmacen> {
    releer(inicial)
        .and_then(|(perfil, contenido)| ver(perfil, contenido, inicial.version))
        .map(|_| ())
        .map_err(|_| ErrorAlmacen::RespaldoDanado)
}

/// Las reglas de cualquier borrador, pero sin cliente: todavía no hay de quién.
fn leer(pais: &str, cuerpo: &[u8]) -> Result<(&'static Perfil, Contenido), ErrorMotor> {
    let datos: BorradorNuevo = leer_json(cuerpo)?;
    let perfil = perfil(pais)?;
    let contenido = datos.contenido()?.validar(perfil)?;
    if contenido.cliente_id.is_some() {
        return Err(ErrorAlmacen::ClienteInvalido.into());
    }
    Ok((perfil, contenido))
}

/// Lo guardado ya pasó por `leer`: si ahora no se entiende, la falla no es de la persona.
fn releer(inicial: &Inicial) -> Result<(&'static Perfil, Contenido), ErrorMotor> {
    leer(&inicial.pais, inicial.contenido.as_bytes()).map_err(|error| {
        let codigo = error.codigo;
        ErrorMotor::interno(format!("el borrador inicial guardado no vale: {codigo}"))
    })
}

fn ver(perfil: &Perfil, contenido: Contenido, version: i64) -> Result<BorradorInicial, ErrorMotor> {
    let totales = totales(perfil, &contenido)?;
    Ok(BorradorInicial {
        version,
        contenido: ContenidoVisto::nuevo(contenido)?,
        totales: TotalesVistos::nuevos(totales, &perfil.moneda),
    })
}
