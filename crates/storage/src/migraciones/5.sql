-- Lo que se cargó de una planilla. El archivo no se guarda.
CREATE TABLE planillas (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    usuario_id TEXT NOT NULL REFERENCES usuarios (id),
    creada_en INTEGER NOT NULL,
    UNIQUE (empresa_id, id)
) STRICT;

CREATE TABLE planilla_borradores (
    borrador_id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL,
    planilla_id TEXT NOT NULL,
    -- La que tenía al crearlo: si es otra, la persona ya lo tocó.
    version INTEGER NOT NULL,
    documento TEXT NOT NULL,
    -- SHA-256 de lo que decía la planilla, sin el nombre del documento.
    huella BLOB NOT NULL CHECK (length(huella) = 32),
    FOREIGN KEY (empresa_id, planilla_id) REFERENCES planillas (empresa_id, id),
    FOREIGN KEY (empresa_id, borrador_id) REFERENCES borradores (empresa_id, id)
) STRICT;
CREATE INDEX planilla_borradores_por_huella ON planilla_borradores (empresa_id, huella);
CREATE INDEX planilla_borradores_por_documento ON planilla_borradores (empresa_id, documento);
CREATE INDEX planilla_borradores_por_planilla ON planilla_borradores (planilla_id);
