#!/usr/bin/env python3
"""Achica los caminos de un modelo aparte, que no está en este repositorio. Sin dependencias.

  python3 modelo.py --casos --regla cierre | python3 juntar.py > caminos.txt

Cada paso con el estado en que queda es una letra, según la lista del comienzo. Cada camino es una línea: cuántos
pasos repite del camino anterior (en base 36), las letras que siguen, las salidas y, de ellas, las pedidas a mano.
"""
import hashlib, json, sys

LETRAS = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'
BASE36 = '0123456789abcdefghijklmnopqrstuvwxyz'
entrada = sys.stdin.buffer.read()
casos = [json.loads(linea) for linea in entrada.splitlines()]
pares = sorted({par for c in casos for par in zip(c['pasos'], c['estados'])})
assert len(pares) <= len(LETRAS) and all(c['salidas'] < 10 for c in casos)
letra = dict(zip(pares, LETRAS))
print('#', len(casos), 'caminos. sha256 de lo que escribió modelo.py:', hashlib.sha256(entrada).hexdigest())
for (paso, estado), cual in letra.items():
    print(cual, paso, estado)
print()
antes = ''
for camino, c in sorted((''.join(letra[p] for p in zip(c['pasos'], c['estados'])), (c['salidas'], c['a_mano'])) for c in casos):
    igual = 0
    while igual < min(len(antes), len(camino)) and antes[igual] == camino[igual]:
        igual += 1
    print(BASE36[igual] + camino[igual:] + str(c[0]) + str(c[1]))
    antes = camino
