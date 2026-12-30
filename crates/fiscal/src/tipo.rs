/// Documentos que se saben hacer. El número es el del SII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Factura = 33,
    FacturaExenta = 34,
    Boleta = 39,
    BoletaExenta = 41,
    NotaDebito = 56,
    NotaCredito = 61,
}

impl Tipo {
    pub const TODOS: [Tipo; 6] = [
        Tipo::Factura,
        Tipo::FacturaExenta,
        Tipo::Boleta,
        Tipo::BoletaExenta,
        Tipo::NotaDebito,
        Tipo::NotaCredito,
    ];

    pub fn codigo(self) -> u32 {
        self as u32
    }

    pub fn desde_codigo(codigo: u32) -> Option<Tipo> {
        Tipo::TODOS.into_iter().find(|tipo| tipo.codigo() == codigo)
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Tipo::Factura => "factura",
            Tipo::FacturaExenta => "factura exenta",
            Tipo::Boleta => "boleta",
            Tipo::BoletaExenta => "boleta exenta",
            Tipo::NotaDebito => "nota de débito",
            Tipo::NotaCredito => "nota de crédito",
        }
    }

    /// Usa el esquema y el sobre de las boletas.
    pub fn es_boleta(self) -> bool {
        matches!(self, Tipo::Boleta | Tipo::BoletaExenta)
    }

    pub fn es_nota(self) -> bool {
        matches!(self, Tipo::NotaDebito | Tipo::NotaCredito)
    }
}
