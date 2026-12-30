CREATE TABLE base (
    una INTEGER NOT NULL PRIMARY KEY CHECK (una = 1),
    prueba INTEGER NOT NULL CHECK (prueba IN (0, 1)),
    numero BLOB NOT NULL CHECK (length(numero) = 16),
    marca BLOB NOT NULL CHECK (length(marca) = 16),
    pausa INTEGER NOT NULL CHECK (pausa IN (0, 1)),
    creada_en INTEGER NOT NULL
) STRICT;
CREATE TRIGGER base_una BEFORE INSERT ON base WHEN EXISTS (SELECT 1 FROM base)
BEGIN SELECT RAISE(ABORT, 'la base ya tiene su clase'); END;
CREATE TRIGGER base_fija BEFORE UPDATE OF una, prueba, numero, creada_en ON base
BEGIN SELECT RAISE(ABORT, 'la clase de la base no cambia'); END;
CREATE TRIGGER base_no_se_borra BEFORE DELETE ON base
BEGIN SELECT RAISE(ABORT, 'la clase de la base no se borra'); END;

CREATE TABLE empresa_actividades (
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    posicion INTEGER NOT NULL CHECK (posicion BETWEEN 1 AND 4),
    codigo INTEGER NOT NULL CHECK (codigo BETWEEN 10000 AND 999999),
    PRIMARY KEY (empresa_id, posicion)
) STRICT;

CREATE TABLE autoridades_prueba (
    id TEXT NOT NULL PRIMARY KEY,
    publica BLOB NOT NULL,
    llave_cifrada BLOB,
    vigente INTEGER NOT NULL CHECK (vigente IN (0, 1)),
    creada_en INTEGER NOT NULL,
    CHECK (vigente = (llave_cifrada IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX autoridad_vigente ON autoridades_prueba (vigente) WHERE vigente = 1;
CREATE TRIGGER autoridades_solo_prueba BEFORE INSERT ON autoridades_prueba
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;

CREATE TABLE certificados (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    der BLOB NOT NULL,
    llave_cifrada BLOB,
    vigente INTEGER NOT NULL CHECK (vigente IN (0, 1)),
    creado_en INTEGER NOT NULL,
    CHECK (vigente = (llave_cifrada IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX certificado_vigente ON certificados (empresa_id) WHERE vigente = 1;
CREATE TRIGGER certificados_solo_prueba BEFORE INSERT ON certificados
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;

CREATE TABLE cafs (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    rut TEXT NOT NULL,
    tipo INTEGER NOT NULL CHECK (tipo IN (33, 34, 39, 41, 56, 61)),
    desde INTEGER NOT NULL CHECK (desde >= 1),
    hasta INTEGER NOT NULL CHECK (hasta BETWEEN desde AND desde + 999),
    siguiente INTEGER NOT NULL CHECK (siguiente BETWEEN desde AND hasta + 1),
    publico TEXT NOT NULL,
    -- Sin llave, sus folios ya no se pueden usar.
    llave_cifrada BLOB,
    autoridad_id TEXT NOT NULL REFERENCES autoridades_prueba (id),
    creado_en INTEGER NOT NULL,
    UNIQUE (empresa_id, id),
    UNIQUE (rut, tipo, desde)
) STRICT;
CREATE TRIGGER cafs_solo_prueba BEFORE INSERT ON cafs
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;
CREATE TRIGGER cafs_de_una_empresa BEFORE INSERT ON cafs
WHEN NOT EXISTS (SELECT 1 FROM empresas WHERE id = NEW.empresa_id AND identificador = NEW.rut)
    OR EXISTS (SELECT 1 FROM cafs WHERE rut = NEW.rut AND empresa_id <> NEW.empresa_id)
BEGIN SELECT RAISE(ABORT, 'esos folios son de otra empresa'); END;
CREATE TRIGGER cafs_sin_cruzarse BEFORE INSERT ON cafs
WHEN EXISTS (SELECT 1 FROM cafs WHERE rut = NEW.rut AND tipo = NEW.tipo
    AND desde <= NEW.hasta AND hasta >= NEW.desde)
    OR EXISTS (SELECT 1 FROM folios_perdidos WHERE rut = NEW.rut AND tipo = NEW.tipo
    AND desde <= NEW.hasta AND hasta >= NEW.desde)
BEGIN SELECT RAISE(ABORT, 'esos folios ya existen'); END;
CREATE TRIGGER cafs_no_se_reemplazan BEFORE INSERT ON cafs
WHEN EXISTS (SELECT 1 FROM cafs WHERE id = NEW.id OR rowid = NEW.rowid)
BEGIN SELECT RAISE(ABORT, 'un rango de folios no se reemplaza'); END;
CREATE TRIGGER cafs_fijos
BEFORE UPDATE OF id, empresa_id, rut, tipo, desde, hasta, publico, autoridad_id, creado_en ON cafs
BEGIN SELECT RAISE(ABORT, 'un rango de folios no cambia'); END;
CREATE TRIGGER cafs_sin_volver BEFORE UPDATE OF siguiente ON cafs
WHEN NEW.siguiente < OLD.siguiente
BEGIN SELECT RAISE(ABORT, 'un folio usado no vuelve'); END;
CREATE TRIGGER cafs_no_se_borran BEFORE DELETE ON cafs
BEGIN SELECT RAISE(ABORT, 'un rango de folios no se borra'); END;
CREATE TRIGGER empresas_rut_fijo BEFORE UPDATE OF identificador ON empresas
WHEN NEW.identificador <> OLD.identificador
    AND EXISTS (SELECT 1 FROM cafs WHERE empresa_id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'el RUT ya tiene folios'); END;

CREATE UNIQUE INDEX borradores_de_empresa ON borradores (empresa_id, id);

CREATE TABLE documentos (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    rut_emisor TEXT NOT NULL,
    tipo INTEGER NOT NULL CHECK (tipo IN (33, 34, 39, 41, 56, 61)),
    folio INTEGER NOT NULL CHECK (folio >= 1),
    caf_id TEXT NOT NULL,
    fecha TEXT NOT NULL,
    estado TEXT NOT NULL CHECK (estado = 'firmado'),
    borrador_id TEXT,
    receptor_rut TEXT,
    receptor_nombre TEXT,
    receptor_busqueda TEXT NOT NULL,
    neto INTEGER NOT NULL CHECK (neto >= 0),
    exento INTEGER NOT NULL CHECK (exento >= 0),
    iva INTEGER NOT NULL CHECK (iva >= 0),
    total INTEGER NOT NULL CHECK (total = neto + exento + iva),
    clave TEXT NOT NULL,
    pedido_hash BLOB NOT NULL CHECK (length(pedido_hash) = 32),
    xml BLOB NOT NULL,
    creado_en INTEGER NOT NULL,
    UNIQUE (rut_emisor, tipo, folio),
    UNIQUE (empresa_id, clave),
    UNIQUE (empresa_id, id),
    CHECK ((receptor_rut IS NULL) = (receptor_nombre IS NULL)),
    FOREIGN KEY (empresa_id, caf_id) REFERENCES cafs (empresa_id, id),
    FOREIGN KEY (empresa_id, borrador_id) REFERENCES borradores (empresa_id, id)
) STRICT;
-- En el orden en que se guardaron, que no depende del reloj.
CREATE INDEX documentos_por_empresa ON documentos (empresa_id);
CREATE TRIGGER documentos_solo_prueba BEFORE INSERT ON documentos
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;
-- `INSERT OR REPLACE` borra el que estaba, y sin `recursive_triggers` no pasa por los de borrar.
CREATE TRIGGER documentos_no_se_reemplazan BEFORE INSERT ON documentos
WHEN EXISTS (SELECT 1 FROM documentos WHERE id = NEW.id OR rowid = NEW.rowid)
    OR EXISTS (SELECT 1 FROM documentos
        WHERE rut_emisor = NEW.rut_emisor AND tipo = NEW.tipo AND folio = NEW.folio)
    OR EXISTS (SELECT 1 FROM documentos WHERE empresa_id = NEW.empresa_id AND clave = NEW.clave)
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se reemplaza'); END;
-- El folio se toma antes de guardar, en la misma transacción.
CREATE TRIGGER documentos_con_su_folio BEFORE INSERT ON documentos
WHEN NOT EXISTS (SELECT 1 FROM cafs WHERE id = NEW.caf_id AND rut = NEW.rut_emisor
    AND tipo = NEW.tipo AND siguiente = NEW.folio + 1)
BEGIN SELECT RAISE(ABORT, 'ese folio no se ha tomado'); END;
CREATE TRIGGER documentos_no_se_editan BEFORE UPDATE ON documentos
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se edita'); END;
CREATE TRIGGER documentos_no_se_borran BEFORE DELETE ON documentos
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se borra'); END;

CREATE TABLE documento_referencias (
    documento_id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL,
    corregido_id TEXT NOT NULL CHECK (corregido_id <> documento_id),
    correccion INTEGER NOT NULL CHECK (correccion IN (1, 2, 3)),
    FOREIGN KEY (empresa_id, documento_id) REFERENCES documentos (empresa_id, id),
    FOREIGN KEY (empresa_id, corregido_id) REFERENCES documentos (empresa_id, id)
) STRICT;
CREATE INDEX referencias_por_corregido ON documento_referencias (empresa_id, corregido_id);
CREATE UNIQUE INDEX anulado_una_vez ON documento_referencias (corregido_id) WHERE correccion = 1;
CREATE TRIGGER referencias_no_se_reemplazan BEFORE INSERT ON documento_referencias
WHEN EXISTS (SELECT 1 FROM documento_referencias
    WHERE documento_id = NEW.documento_id OR rowid = NEW.rowid)
    OR (NEW.correccion = 1 AND EXISTS (SELECT 1 FROM documento_referencias
        WHERE corregido_id = NEW.corregido_id AND correccion = 1))
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se reemplaza'); END;
CREATE TRIGGER referencias_no_se_editan BEFORE UPDATE ON documento_referencias
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se edita'); END;
CREATE TRIGGER referencias_no_se_borran BEFORE DELETE ON documento_referencias
BEGIN SELECT RAISE(ABORT, 'un documento guardado no se borra'); END;

-- Folios que se saltaron: nunca se usan. Pueden ir más allá del último rango, y ser de un RUT que
-- todavía no tiene empresa en esta base.
CREATE TABLE folios_perdidos (
    rut TEXT NOT NULL,
    tipo INTEGER NOT NULL CHECK (tipo IN (33, 34, 39, 41, 56, 61)),
    desde INTEGER NOT NULL CHECK (desde >= 1),
    hasta INTEGER NOT NULL CHECK (hasta >= desde),
    motivo TEXT NOT NULL,
    creado_en INTEGER NOT NULL,
    PRIMARY KEY (rut, tipo, desde)
) STRICT;
CREATE TRIGGER perdidos_solo_prueba BEFORE INSERT ON folios_perdidos
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;
CREATE TRIGGER perdidos_no_se_reemplazan BEFORE INSERT ON folios_perdidos
WHEN EXISTS (SELECT 1 FROM folios_perdidos WHERE rowid = NEW.rowid
    OR (rut = NEW.rut AND tipo = NEW.tipo AND desde = NEW.desde))
BEGIN SELECT RAISE(ABORT, 'un folio perdido no vuelve'); END;
CREATE TRIGGER perdidos_no_se_editan BEFORE UPDATE ON folios_perdidos
BEGIN SELECT RAISE(ABORT, 'un folio perdido no vuelve'); END;
CREATE TRIGGER perdidos_no_se_borran BEFORE DELETE ON folios_perdidos
BEGIN SELECT RAISE(ABORT, 'un folio perdido no vuelve'); END;
