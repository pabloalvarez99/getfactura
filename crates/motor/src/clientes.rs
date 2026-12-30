//! Clientes de una empresa.
use getfactura_domain::Accion::Editar;
use getfactura_storage::Creado;

use crate::entrada::leer_json;
use crate::formas::{ClienteNuevo, ClienteVisto, FichaEditada, ListaPaginada};
use crate::{Acceso, Clave, ErrorMotor, Motor, avisos};

impl Motor {
    pub fn clientes(
        &self,
        acceso: &Acceso,
        buscar: &str,
        pagina: u32,
    ) -> Result<ListaPaginada<ClienteVisto>, ErrorMotor> {
        if pagina == 0 {
            return Err(avisos::CONSULTA_INVALIDA.into());
        }
        let lista = self.almacen.clientes(&acceso.empresa, buscar, pagina)?;
        let datos: Result<_, _> = lista.datos.into_iter().map(ClienteVisto::nuevo).collect();
        Ok(ListaPaginada {
            datos: datos?,
            pagina,
            hay_mas: lista.hay_mas,
        })
    }

    pub fn crear_cliente(
        &self,
        acceso: &Acceso,
        cuerpo: &[u8],
        clave: Clave,
        ahora: i64,
    ) -> Result<Creado<ClienteVisto>, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: ClienteNuevo = leer_json(cuerpo)?;
        let repeticion = clave.repeticion(&acceso.usuario, cuerpo)?;
        let ficha = datos.ficha().validar(self.perfil_de(acceso)?)?;
        let cliente = self
            .almacen
            .crear_cliente(&acceso.empresa, &ficha, &repeticion, ahora)?;
        Ok(Creado {
            valor: ClienteVisto::nuevo(cliente.valor)?,
            repetido: cliente.repetido,
        })
    }

    pub fn cliente(&self, acceso: &Acceso, id: &str) -> Result<ClienteVisto, ErrorMotor> {
        ClienteVisto::nuevo(self.almacen.cliente(&acceso.empresa, id)?)
    }

    pub fn editar_cliente(
        &self,
        acceso: &Acceso,
        id: &str,
        cuerpo: &[u8],
        ahora: i64,
    ) -> Result<ClienteVisto, ErrorMotor> {
        acceso.exigir(Editar)?;
        let datos: FichaEditada = leer_json(cuerpo)?;
        let version = datos.version;
        let ficha = datos.ficha().validar(self.perfil_de(acceso)?)?;
        let cliente = self
            .almacen
            .editar_cliente(&acceso.empresa, id, &ficha, version, ahora)?;
        ClienteVisto::nuevo(cliente)
    }
}
