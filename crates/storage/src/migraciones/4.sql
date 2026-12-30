-- Si ya se hizo el cambio de una copia en esta pausa, y cuánto ha andado el programa, en
-- milisegundos: con eso se espera, y no con la fecha.
ALTER TABLE base ADD COLUMN copia_anotada INTEGER NOT NULL DEFAULT 0 CHECK (copia_anotada IN (0, 1));
ALTER TABLE base ADD COLUMN andando INTEGER NOT NULL DEFAULT 0 CHECK (andando >= 0);
CREATE TRIGGER base_no_anda_atras BEFORE UPDATE OF andando ON base WHEN NEW.andando < OLD.andando
BEGIN SELECT RAISE(ABORT, 'el tiempo no vuelve'); END;

-- Un documento sin fila nunca se pidió enviar.
CREATE TABLE envios (
    documento_id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL,
    estado TEXT NOT NULL CHECK (estado IN ('por_enviar', 'enviando', 'sin_saber', 'recibido',
        'recibido_sin_resultado', 'detenido', 'envio_rechazado', 'aceptado', 'con_reparos',
        'rechazado')),
    motivo TEXT CHECK (motivo IN ('no_recibido', 'no_llego', 'no_calza', 'anulado', 'otro',
        'demora', 'danado')),
    status INTEGER,
    -- El de la última salida, en texto: no cabe entero en un número de SQLite.
    track_id TEXT,
    sin_reenvio INTEGER NOT NULL CHECK (sin_reenvio IN (0, 1)),
    duda INTEGER NOT NULL CHECK (duda IN (0, 1)),
    a_mano INTEGER NOT NULL CHECK (a_mano IN (0, 1)),
    reintento INTEGER NOT NULL CHECK (reintento IN (0, 1)),
    no_llego INTEGER NOT NULL CHECK (no_llego >= 0),
    desde_no_llego INTEGER NOT NULL CHECK (desde_no_llego >= 0),
    en_revision INTEGER NOT NULL CHECK (en_revision >= 0),
    -- Según `base.andando`: cuándo se guardó, y desde cuándo se puede seguir.
    visto INTEGER NOT NULL CHECK (visto >= 0),
    sigue INTEGER NOT NULL CHECK (sigue >= 0),
    intentos INTEGER NOT NULL CHECK (intentos >= 0),
    -- Los bytes exactos, y su SHA-256.
    sobre BLOB,
    huella BLOB CHECK (length(huella) = 32),
    -- La persona pidió otro sobre, porque rechazaron este, y falta armarlo.
    otro_sobre INTEGER NOT NULL DEFAULT 0 CHECK (otro_sobre IN (0, 1)),
    -- Un número al azar por cada salida: una respuesta es de una sola.
    salida BLOB CHECK (length(salida) = 16),
    FOREIGN KEY (empresa_id, documento_id) REFERENCES documentos (empresa_id, id),
    CHECK ((estado = 'detenido') = (motivo IS NOT NULL)),
    CHECK (ifnull(motivo = 'no_recibido', 0) = (status IS NOT NULL)),
    CHECK ((sobre IS NULL) = (huella IS NULL)),
    CHECK (salida IS NULL OR sobre IS NOT NULL),
    CHECK (estado <> 'enviando' OR salida IS NOT NULL),
    CHECK (estado <> 'recibido' OR track_id IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX envios_de_a_uno ON envios (empresa_id) WHERE estado = 'enviando';
CREATE INDEX envios_que_siguen ON envios (sigue)
    WHERE estado IN ('por_enviar', 'sin_saber', 'recibido') OR reintento = 1;
CREATE TRIGGER envios_solo_prueba BEFORE INSERT ON envios
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;
CREATE TRIGGER envios_sin_boletas BEFORE INSERT ON envios
WHEN EXISTS (SELECT 1 FROM documentos WHERE id = NEW.documento_id AND tipo IN (39, 41))
BEGIN SELECT RAISE(ABORT, 'las boletas van por otro camino'); END;
CREATE TRIGGER envios_no_se_reemplazan BEFORE INSERT ON envios
WHEN EXISTS (SELECT 1 FROM envios WHERE documento_id = NEW.documento_id OR rowid = NEW.rowid)
BEGIN SELECT RAISE(ABORT, 'un envío no se reemplaza'); END;
CREATE TRIGGER envios_fijos BEFORE UPDATE OF documento_id, empresa_id ON envios
BEGIN SELECT RAISE(ABORT, 'un envío no cambia de documento'); END;
CREATE TRIGGER envios_mismos_bytes BEFORE UPDATE OF sobre, huella ON envios
WHEN OLD.sobre IS NOT NULL AND (NEW.sobre IS NOT OLD.sobre OR NEW.huella IS NOT OLD.huella)
    -- Salvo que sea otro, a pedido, y este ya esté en la historia.
    AND NOT (OLD.otro_sobre = 1 AND OLD.estado = 'por_enviar' AND NEW.sobre IS NOT NULL
        AND EXISTS (SELECT 1 FROM envio_historia
            WHERE documento_id = OLD.documento_id AND sobre = OLD.sobre))
BEGIN SELECT RAISE(ABORT, 'un sobre guardado no cambia'); END;
CREATE TRIGGER envios_sin_otro_reenvio BEFORE UPDATE OF sin_reenvio, duda ON envios
WHEN NEW.sin_reenvio < OLD.sin_reenvio OR NEW.duda < OLD.duda
BEGIN SELECT RAISE(ABORT, 'lo que se gastó no vuelve'); END;
CREATE TRIGGER envios_con_final BEFORE UPDATE OF estado ON envios
WHEN OLD.estado IN ('aceptado', 'con_reparos', 'rechazado') AND NEW.estado <> OLD.estado
BEGIN SELECT RAISE(ABORT, 'un resultado final no cambia'); END;
CREATE TRIGGER envios_no_se_borran BEFORE DELETE ON envios
BEGIN SELECT RAISE(ABORT, 'un envío no se borra'); END;

-- Cada cambio, con su hora y lo que contestaron. Nunca la semilla, el token ni la cookie.
CREATE TABLE envio_historia (
    id INTEGER NOT NULL PRIMARY KEY CHECK (id > 0),
    documento_id TEXT NOT NULL,
    empresa_id TEXT NOT NULL,
    hecho TEXT NOT NULL CHECK (hecho IN ('pedido', 'sale', 'respuesta', 'contradice', 'tarde',
        'corte', 'copia', 'demora', 'no_sale', 'pide_otro', 'otro_sobre')),
    estado TEXT NOT NULL,
    motivo TEXT,
    status INTEGER,
    track_id TEXT,
    dicho TEXT NOT NULL,
    salida BLOB,
    -- El que se dejó de usar.
    sobre BLOB CHECK ((hecho = 'otro_sobre') = (sobre IS NOT NULL)),
    a_mano INTEGER NOT NULL CHECK (a_mano IN (0, 1)),
    creado_en INTEGER NOT NULL,
    FOREIGN KEY (empresa_id, documento_id) REFERENCES documentos (empresa_id, id)
) STRICT;
CREATE INDEX historia_por_documento ON envio_historia (documento_id);
CREATE TRIGGER historia_solo_prueba BEFORE INSERT ON envio_historia
WHEN (SELECT prueba FROM base) IS NOT 1
BEGIN SELECT RAISE(ABORT, 'solo en una base de prueba'); END;
CREATE TRIGGER historia_solo_se_agrega BEFORE INSERT ON envio_historia
WHEN EXISTS (SELECT 1 FROM envio_historia WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'la historia no se cambia'); END;
CREATE TRIGGER historia_no_se_edita BEFORE UPDATE ON envio_historia
BEGIN SELECT RAISE(ABORT, 'la historia no se cambia'); END;
CREATE TRIGGER historia_no_se_borra BEFORE DELETE ON envio_historia
BEGIN SELECT RAISE(ABORT, 'la historia no se borra'); END;
