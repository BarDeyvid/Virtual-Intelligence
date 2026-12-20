CREATE TABLE IF NOT EXISTS memories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conteudo TEXT NOT NULL,
    contexto TEXT,
    emocao TEXT DEFAULT 'neutral',
    importancia REAL DEFAULT 0.5,
    timestamp INTEGER,
    vtime TEXT,
    last_access INTEGER,
    access_count INTEGER DEFAULT 0,
    model_hash INTEGER,
    n_tokens INTEGER,
    emo_dim INTEGER,
    tokens BLOB
);
CREATE TABLE IF NOT EXISTS emotional_states (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    intensity REAL DEFAULT 0.5,
    timestamp INTEGER
);
CREATE TABLE IF NOT EXISTS intentions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    description TEXT NOT NULL,
    type TEXT NOT NULL,
    trigger TEXT,
    active BOOLEAN DEFAULT 1,
    motivation REAL DEFAULT 0.5,
    created_at TEXT
);
CREATE TABLE IF NOT EXISTS memory_decay (
    memory_id INTEGER PRIMARY KEY,
    last_access INTEGER,
    current_value REAL,
    decaying_since INTEGER,
    FOREIGN KEY(memory_id) REFERENCES memories(id)
);
CREATE TABLE IF NOT EXISTS reflections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    memory_id INTEGER,
    type TEXT,
    content TEXT,
    created_at TEXT,
    FOREIGN KEY(memory_id) REFERENCES memories(id)
);
CREATE TABLE IF NOT EXISTS memory_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER,
    target_id INTEGER,
    weight REAL DEFAULT 1.0,
    type TEXT,
    FOREIGN KEY(source_id) REFERENCES memories(id),
    FOREIGN KEY(target_id) REFERENCES memories(id)
);
CREATE TABLE IF NOT EXISTS memory_embeddings (
    memory_id INTEGER PRIMARY KEY,
    embedding BLOB,
    embedding_dimension INTEGER,
    created_at TEXT,
    FOREIGN KEY(memory_id) REFERENCES memories(id)
);
