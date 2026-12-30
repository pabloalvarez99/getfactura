#!/bin/sh
# Manda una orden al mando y espera su respuesta. Sale con 0 si se hizo.
#   apps/mando/enviar.sh iphone tocar 187 402
#   apps/mando/enviar.sh mac escribir Asesoría de marzo
exec perl "$(dirname "$0")/mando.pl" enviar "$@"
