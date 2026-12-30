use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

/// Con quién se habla: este mismo equipo, siempre. Lo único que se elige es el puerto.
///
/// No hay cómo darle otra dirección:
/// ```compile_fail,E0423
/// getfactura_envio::Destino(([10, 0, 0, 1], 80).into());
/// ```
/// ni un nombre, ni una dirección escrita:
/// ```compile_fail,E0277
/// "localhost:80".parse::<getfactura_envio::Destino>();
/// ```
/// ```compile_fail,E0277
/// getfactura_envio::Destino::from(std::net::SocketAddr::from(([127, 0, 0, 1], 80)));
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Destino(SocketAddr);

impl Destino {
    /// `127.0.0.1`.
    pub fn v4(puerto: u16) -> Destino {
        Destino((Ipv4Addr::LOCALHOST, puerto).into())
    }

    /// `[::1]`.
    pub fn v6(puerto: u16) -> Destino {
        Destino((Ipv6Addr::LOCALHOST, puerto).into())
    }

    pub(crate) fn direccion(&self) -> SocketAddr {
        self.0
    }
}

impl fmt::Display for Destino {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Debug for Destino {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
