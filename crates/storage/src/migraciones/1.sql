CREATE TABLE usuarios (
    id TEXT NOT NULL PRIMARY KEY,
    nombre TEXT NOT NULL COLLATE NOCASE UNIQUE,
    clave_hash TEXT NOT NULL,
    creado_en INTEGER NOT NULL
) STRICT;

CREATE TABLE sesiones (
    token_hash BLOB NOT NULL PRIMARY KEY CHECK (length(token_hash) = 32),
    usuario_id TEXT NOT NULL REFERENCES usuarios (id) ON DELETE CASCADE,
    tipo TEXT NOT NULL CHECK (tipo IN ('pantalla', 'api')),
    creada_en INTEGER NOT NULL,
    vence_en INTEGER NOT NULL
) STRICT;

CREATE TABLE empresas (
    id TEXT NOT NULL PRIMARY KEY,
    pais TEXT NOT NULL,
    identificador TEXT NOT NULL,
    nombre TEXT NOT NULL,
    actividad TEXT NOT NULL,
    direccion TEXT NOT NULL,
    localidad TEXT NOT NULL,
    correo TEXT NOT NULL,
    telefono TEXT NOT NULL,
    version INTEGER NOT NULL,
    creado_en INTEGER NOT NULL,
    actualizado_en INTEGER NOT NULL
) STRICT;

CREATE TABLE miembros (
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    usuario_id TEXT NOT NULL REFERENCES usuarios (id),
    rol TEXT NOT NULL CHECK (rol IN ('dueno', 'editor', 'lector')),
    PRIMARY KEY (empresa_id, usuario_id)
) STRICT;
CREATE INDEX miembros_por_usuario ON miembros (usuario_id);

CREATE TABLE clientes (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    identificador TEXT NOT NULL,
    nombre TEXT NOT NULL,
    actividad TEXT NOT NULL,
    direccion TEXT NOT NULL,
    localidad TEXT NOT NULL,
    correo TEXT NOT NULL,
    telefono TEXT NOT NULL,
    nombre_busqueda TEXT NOT NULL,
    version INTEGER NOT NULL,
    creado_en INTEGER NOT NULL,
    actualizado_en INTEGER NOT NULL,
    UNIQUE (empresa_id, identificador),
    UNIQUE (empresa_id, id)
) STRICT;
CREATE INDEX clientes_por_nombre ON clientes (empresa_id, nombre_busqueda, id);

CREATE TABLE borradores (
    id TEXT NOT NULL PRIMARY KEY,
    empresa_id TEXT NOT NULL REFERENCES empresas (id),
    cliente_id TEXT,
    estado TEXT NOT NULL CHECK (estado IN ('borrador', 'completo', 'descartado')),
    fecha TEXT,
    notas TEXT NOT NULL,
    descuento_global TEXT,
    version INTEGER NOT NULL,
    creado_en INTEGER NOT NULL,
    actualizado_en INTEGER NOT NULL,
    FOREIGN KEY (empresa_id, cliente_id) REFERENCES clientes (empresa_id, id)
) STRICT;
CREATE INDEX borradores_por_edicion ON borradores (empresa_id, actualizado_en DESC, id);

CREATE TABLE borrador_items (
    borrador_id TEXT NOT NULL REFERENCES borradores (id),
    posicion INTEGER NOT NULL,
    descripcion TEXT NOT NULL,
    cantidad TEXT NOT NULL,
    precio_unitario TEXT NOT NULL,
    descuento_tipo TEXT CHECK (descuento_tipo IN ('porcentaje', 'monto')),
    descuento_valor TEXT,
    impuesto TEXT NOT NULL,
    PRIMARY KEY (borrador_id, posicion),
    CHECK ((descuento_tipo IS NULL) = (descuento_valor IS NULL))
) STRICT;

CREATE TABLE repeticiones (
    usuario_id TEXT NOT NULL REFERENCES usuarios (id),
    ruta TEXT NOT NULL,
    clave TEXT NOT NULL,
    cuerpo_hash BLOB NOT NULL CHECK (length(cuerpo_hash) = 32),
    recurso_id TEXT NOT NULL,
    creada_en INTEGER NOT NULL,
    PRIMARY KEY (usuario_id, ruta, clave)
) STRICT;
