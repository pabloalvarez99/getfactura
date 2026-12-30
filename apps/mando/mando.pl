# Lo que el mando hace fuera de las apps: mandar órdenes, ver cuándo se guardó y sacar la cuenta.
#   enviar <iphone|mac> <orden…>    la manda y espera su respuesta
#   vigilar <base> <sesión>         anota la hora en que la base tiene el primer borrador
#   contar <sesión>                 deja resumen.txt
use strict; use warnings;
use Encode qw(decode); use Fcntl qw(:flock); use File::Basename qw(dirname); use File::Spec;
use POSIX qw(strftime); use Time::HiRes qw(time sleep stat);
binmode STDOUT, ':utf8'; binmode STDERR, ':utf8';
use utf8;

sub cortar { print STDERR "$_[0]\n"; exit 1 }
sub leer { open my $a, '<:utf8', $_[0] or return undef; local $/; my $t = <$a> // ''; $t =~ s/\n\z//; $t }
# Aparte y con su nombre recién al final: quien lo espera nunca lo ve a medias.
sub dejar {
    open my $a, '>:utf8', "$_[0].nuevo" or cortar("No se pudo escribir $_[0]: $!");
    print $a $_[1]; close $a or cortar("No se pudo escribir $_[0]: $!");
    rename "$_[0].nuevo", $_[0] or cortar("No se pudo escribir $_[0]: $!");
}
sub hora { strftime('%H:%M:%S', localtime $_[0]) . sprintf(',%03d', int(($_[0] - int $_[0]) * 1000)) }
sub segundos { (my $t = sprintf '%.1f s', $_[0]) =~ tr/./,/; $t }
sub cuantos { my ($n, $uno, $varios) = @_; "$n " . ($n == 1 ? $uno : $varios) }

my %teclas = map { $_ => 1 } qw(enter tab mayus-tab esc espacio borrar arriba abajo izquierda derecha);
my $n = qr/\d+(?:\.\d+)?/;
sub se_entiende {
    my ($aparato, $orden) = @_;
    return 1 if $orden =~ /^(?:foto|fin|tocar $n $n|escribir [^\x00-\x1f]+)$/;
    return $orden =~ /^(?:inicio|deslizar $n $n $n $n)$/ if $aparato eq 'iphone';
    # Imprimir llegaría a una impresora de verdad.
    return $orden =~ /^tecla (\S+)$/ && ($teclas{$1} || $1 =~ /^cmd-[^pP]$/);
}

# Lo mandado, en orden. Cada `orden-N` es también su anotación: no puede hacerse y quedar fuera de la cuenta.
sub mandadas {
    my $sesion = shift;
    opendir my $d, $sesion or cortar("No está $sesion: $!");
    map { { numero => $_, pide => (stat "$sesion/orden-$_")[9], orden => leer("$sesion/orden-$_"),
            dice => leer("$sesion/respuesta-$_") } }
        sort { $a <=> $b } map { /^orden-(\d+)$/ ? $1 : () } readdir $d;
}

sub enviar {
    my $aparato = shift // '';
    my $orden = decode('UTF-8', join ' ', @_);
    my $uso = "Órdenes: foto | tocar x y | escribir texto | fin\n"
        . "  iphone: deslizar x1 y1 x2 y2 | inicio\n  mac: tecla " . join('|', sort keys %teclas) . '|cmd-letra';
    $aparato =~ /^(?:iphone|mac)$/ or cortar("Uso: apps/mando/enviar.sh <iphone|mac> <orden>\n$uso");
    se_entiende($aparato, $orden) or cortar("No se entiende «$orden».\n$uso");

    my $raiz = File::Spec->rel2abs(dirname(__FILE__) . '/../..');
    my $sesion = leer(($ENV{CARGO_TARGET_DIR} // "$raiz/target") . "/mando/$aparato")
        // cortar("Primero hay que partir el mando: apps/$aparato/mando.sh");
    open my $turno, '>', "$sesion/turno" or cortar("No está $sesion: $!");
    flock $turno, LOCK_EX;
    if (defined(my $resumen = leer("$sesion/resumen.txt"))) { cortar("El mando ya terminó.\n$resumen") }
    my $numero = leer("$sesion/pid") // 0;
    my $vivo = sub { $numero && kill 0, $numero };
    -e "$sesion/listo" or cortar('El mando todavía no está listo.');

    my @antes = mandadas($sesion);
    my $cual = @antes ? $antes[-1]{numero} + 1 : 1;
    !-e "$sesion/respuesta-$cual" or cortar("Ya hay una respuesta $cual, y esa orden no se ha mandado.");
    my $partio = time;
    dejar("$sesion/orden-$cual", $orden);
    my $respuesta;
    while (!defined($respuesta = leer("$sesion/respuesta-$cual"))) {
        $respuesta = 'mal El mando se cerró.', last if !$vivo->();
        $respuesta = 'mal No respondió en 90 segundos. Puede hacerse todavía: espera y mira una foto.', last
            if time - $partio > ($ENV{MANDO_ESPERA} // 90);
        sleep 0.05;
    }
    if ($orden eq 'fin') {
        for (1 .. 1800) { last if -e "$sesion/resumen.txt" || !$vivo->(); sleep 0.1 }
        print leer("$sesion/resumen.txt") // "Sin resumen todavía: $sesion", "\n";
        return;
    }
    $respuesta =~ s{^(bien )(fotos/)}{$1$sesion/$2};
    print "$respuesta\n";
    exit($respuesta =~ /^bien/ ? 0 : 1);
}

# Se le pregunta a la base, y no a la app: así «guardado» es lo que de verdad quedó. Solo lee.
sub vigilar {
    my ($base, $sesion) = @_;
    my $cuenta = 'SELECT (SELECT count(*) FROM borrador_inicial WHERE contenido IS NOT NULL)'
        . ' + (SELECT count(*) FROM borradores)';
    while (1) {
        if (-e $base && open my $sale, '-|', 'sh', '-c', 'exec "$@" 2>/dev/null', 'sh',
            'sqlite3', '-readonly', $base, $cuenta) {
            my $hay = <$sale> // ''; close $sale;
            # La hora es la de después de preguntar: el toque que guardó siempre queda antes.
            if ($hay =~ /^[1-9]/) { dejar("$sesion/guardado", sprintf '%.3f', time); return }
        }
        sleep 0.2;
    }
}

sub contar {
    my $sesion = shift;
    my @hechas = mandadas($sesion);
    # Lo que no se pudo hacer no es un toque ni una tecla. Lo que quedó sin respuesta se cuenta, y se dice.
    my @bien = grep { ($_->{dice} // 'bien') =~ /^bien/ } @hechas;
    my $malas = @hechas - @bien;
    my $sin = grep { !defined $_->{dice} } @hechas;
    my $cuenta = sub {
        my $hasta = shift;
        my %van = map { $_ => 0 } qw(toques deslizadas inicios teclas fotos);
        for (grep { $_->{pide} <= $hasta } @bien) {
            my ($que, $texto) = split / /, $_->{orden}, 2;
            my $donde = { tocar => 'toques', deslizar => 'deslizadas', inicio => 'inicios', foto => 'fotos' }->{$que};
            $van{$donde}++ if $donde;
            $van{teclas} += $que eq 'tecla' ? 1 : $que eq 'escribir' ? length $texto : 0;
        }
        join ', ', cuantos($van{toques}, 'toque', 'toques'), cuantos($van{teclas}, 'tecla', 'teclas'),
            cuantos($van{fotos}, 'foto mirada', 'fotos miradas'),
            ($van{deslizadas} ? cuantos($van{deslizadas}, 'deslizada', 'deslizadas') : ()),
            ($van{inicios} ? cuantos($van{inicios}, 'vez al inicio', 'veces al inicio') : ());
    };
    my $dice = 'Con: ' . (leer("$sesion/version") // 'no se sabe') . "\n";
    my $guardado = leer("$sesion/guardado");
    if (!@hechas) { $dice .= "No se mandó ninguna orden.\n" }
    else {
        my $parte = $hechas[0]{pide};
        $dice .= $guardado
            ? 'Hasta el primer guardado: ' . segundos($guardado - $parte) . ' desde la primera orden, con '
                . $cuenta->($guardado) . ".\n"
            : "No se guardó ningún borrador.\n";
        $dice .= 'En total: ' . segundos($hechas[-1]{pide} - $parte) . ', ' . $cuenta->(9e99) . '. '
            . cuantos($malas, 'orden no se pudo hacer', 'órdenes no se pudieron hacer') . ".\n";
        $dice .= 'OJO: ' . cuantos($sin, 'orden quedó', 'órdenes quedaron')
            . " sin respuesta. No se sabe si se hizo, y va en la cuenta.\n" if $sin;
        $dice .= "\n";
        my $dicho = !$guardado;
        for (@hechas) {
            if (!$dicho && $_->{pide} > $guardado) { $dice .= hora($guardado) . "  — guardado —\n"; $dicho = 1 }
            $dice .= hora($_->{pide}) . "  $_->{orden}  → " . ($_->{dice} // 'SIN RESPUESTA') . "\n";
        }
        $dice .= hora($guardado) . "  — guardado —\n" if !$dicho;
    }
    dejar("$sesion/resumen.txt", $dice);
}

my %hace = (enviar => \&enviar, vigilar => \&vigilar, contar => \&contar);
my $que = $hace{ shift // '' } or cortar('Uso: mando.pl enviar | vigilar | contar');
$que->(@ARGV);
