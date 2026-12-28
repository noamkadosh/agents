import sqlite3

SCHEMA = """
CREATE TABLE IF NOT EXISTS items (
    sku TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    reorder_level INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS item_tags (
    sku TEXT NOT NULL REFERENCES items(sku),
    tag TEXT NOT NULL,
    UNIQUE (sku, tag)
);
CREATE TABLE IF NOT EXISTS movements (
    id INTEGER PRIMARY KEY,
    sku TEXT NOT NULL REFERENCES items(sku),
    kind TEXT NOT NULL CHECK (kind IN ('receipt', 'dispatch')),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    moved_at TEXT NOT NULL  -- UTC, 'YYYY-MM-DDTHH:MM:SS'
);
"""


def connect(path):
    conn = sqlite3.connect(path)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA foreign_keys = ON")
    conn.executescript(SCHEMA)
    return conn
