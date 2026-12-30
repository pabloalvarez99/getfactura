# Esquemas del SII

Son archivos del SII: **no van en este repositorio** y la licencia MIT no los cubre. `herramientas/bajar-sii.py` los baja de `https://www.sii.cl/factura_electronica/factura_mercado/`, comprueba sus sumas sha256 y los deja aquí. Las pruebas lo corren solas; sin red fallan y lo dicen.

| Carpeta | Archivo del SII | Fecha de los archivos |
|---|---|---|
| `dte/` | `schema_dte.zip` | 2026-11-26 |
| `boleta/` | `schema_envio_bol.zip` | 2024-12-05 (`xmldsignature`: 2023-05-31) |
| `../tests/oficial/` | `ejemplo_xml.zip` | 2003-10-13 |

Del ejemplo solo se guarda el timbre: el resto trae el certificado de una persona. Las sumas están en el guion.
