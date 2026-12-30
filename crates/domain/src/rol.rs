#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rol {
    Dueno,
    Editor,
    Lector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accion {
    /// Ver empresa, clientes y borradores, y calcular.
    Ver,
    /// Crear y editar clientes y borradores, y cambiar su estado.
    Editar,
    /// Editar la empresa y manejar sus miembros.
    Administrar,
}

impl Rol {
    pub fn como_texto(self) -> &'static str {
        match self {
            Rol::Dueno => "dueno",
            Rol::Editor => "editor",
            Rol::Lector => "lector",
        }
    }

    pub fn desde_texto(texto: &str) -> Option<Rol> {
        match texto {
            "dueno" => Some(Rol::Dueno),
            "editor" => Some(Rol::Editor),
            "lector" => Some(Rol::Lector),
            _ => None,
        }
    }

    pub fn puede(self, accion: Accion) -> bool {
        match accion {
            Accion::Ver => true,
            Accion::Editar => matches!(self, Rol::Dueno | Rol::Editor),
            Accion::Administrar => self == Rol::Dueno,
        }
    }
}
