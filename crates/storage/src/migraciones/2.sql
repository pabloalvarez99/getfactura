CREATE TABLE borrador_inicial (
    usuario_id TEXT NOT NULL PRIMARY KEY REFERENCES usuarios (id),
    pais TEXT NOT NULL,
    contenido TEXT,
    version INTEGER NOT NULL,
    creado_en INTEGER NOT NULL,
    actualizado_en INTEGER NOT NULL
) STRICT;
