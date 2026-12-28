import csv
import io
import sqlite3
from contextlib import suppress

COLUMNS = ["sku", "name", "reorder_level", "tags"]
MAX_REORDER_LEVEL = 1_000_000


class ImportRejected(Exception):
    pass


def parse_row(number, row):
    if None in row or None in row.values():
        raise ImportRejected(f"line {number}: expected {len(COLUMNS)} values")
    sku, name = row["sku"].strip(), row["name"].strip()
    if not sku or not name:
        raise ImportRejected(f"line {number}: sku and name are required")
    value = row["reorder_level"].strip()
    try:
        reorder_level = int(value) if value.isascii() and value.isdigit() else -1
    except ValueError:  # more digits than int() converts
        reorder_level = -1
    if not 0 <= reorder_level <= MAX_REORDER_LEVEL:
        raise ImportRejected(f"line {number}: reorder_level must be 0 to {MAX_REORDER_LEVEL}")
    tags = [tag.strip().lower() for tag in row["tags"].split(";") if tag.strip()]
    return sku, name, reorder_level, tags


def read_rows(text):
    """Yield (line number, row), rejecting a bad header or malformed CSV."""
    reader = csv.DictReader(io.StringIO(text.removeprefix("\ufeff"), newline=""), strict=True)
    try:
        if reader.fieldnames != COLUMNS:
            raise ImportRejected(f"the header must be {','.join(COLUMNS)}")
        for row in reader:
            yield reader.line_num, row
    except csv.Error as error:
        # DictReader.line_num is only updated after a good row.
        raise ImportRejected(f"line {reader.reader.line_num}: {error}") from None


def import_csv(conn, text):
    """Create or update items from CSV text. Returns (created, updated)."""
    created = updated = 0
    # Commits when the block ends and rolls back if any row is rejected.
    with conn:
        for number, row in read_rows(text):
            sku, name, reorder_level, tags = parse_row(number, row)
            if conn.execute("SELECT 1 FROM items WHERE sku = ?", (sku,)).fetchone():
                updated += 1
            else:
                created += 1
            conn.execute(
                "INSERT INTO items (sku, name, reorder_level) VALUES (?, ?, ?)"
                " ON CONFLICT (sku) DO UPDATE SET name = excluded.name,"
                " reorder_level = excluded.reorder_level",
                (sku, name, reorder_level),
            )
            for tag in tags:
                # UNIQUE (sku, tag): the item already has this tag.
                with suppress(sqlite3.IntegrityError):
                    conn.execute("INSERT INTO item_tags (sku, tag) VALUES (?, ?)", (sku, tag))
    return created, updated
