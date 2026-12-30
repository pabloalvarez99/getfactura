# Los montos y las cantidades son texto, y las cuentas las hace el motor: `armar.sh` corre esto antes
# de compilar. Uso: perl montos.pl archivo.swift…   Sale con 1 y dice dónde si encuentra algo.
use strict; use warnings;

my $monto = qr/\b(?:total|subtotal|neto|exento|monto|precio|precioUnitario|cantidad|importe|descuento|descuentoGlobal|tasa|conIva)\b/;
my $numero = qr/\b(?:U?Int(?:8|16|32|64)?|CGFloat|Decimal)\b/;
my @reglas = (
    [qr/\b(?:Double|Float(?:16|32|64|80)?|NSNumber|NSDecimalNumber|NumberFormatter|doubleValue|floatValue)\b/, "coma flotante"],
    [qr/\bDecimal\b/, "un número donde va texto"],
    [qr/$monto\s*:\s*\[?\s*$numero/, "un monto que no es texto"],
    [qr/$numero(?:\.init)?\s*\([^)]*$monto/, "un monto pasado a número"],
    # Lo que se escribe en un campo, y lo que entrega `Numero`. No ve otros nombres.
    [qr/$numero(?:\.init)?\s*\([^)]*\b(?:texto|valor|escrito|tecleado|nuevo)\b/, "un texto pasado a número"],
    [qr/$monto[^;]*\bmap\s*[({]\s*$numero/i, "un monto pasado a número"],
);

# La única: compara una cantidad con 1 y no hace cuentas. Va entera: si cambia, se vuelve a mirar.
my $permitida = 'static func masDeUno(_ cantidad: String) -> Bool { (Decimal(string: cantidad) ?? 0) > 1 }';

my $malas = 0;
for my $archivo (@ARGV) {
    open my $abierto, '<', $archivo or die "$archivo: $!\n";
    while (my $linea = <$abierto>) {
        $linea =~ s{(?:^|\s)//.*}{};
        next if index($linea, $permitida) >= 0;
        for my $regla (@reglas) {
            next unless $linea =~ $regla->[0];
            (my $texto = $linea) =~ s/^\s+|\s+$//g;
            print "$archivo:$.: $regla->[1]: $texto\n";
            $malas++;
            last;
        }
    }
}
exit($malas ? 1 : 0);
