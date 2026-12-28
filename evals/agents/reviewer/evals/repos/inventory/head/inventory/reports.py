from datetime import timedelta

PAGE_SIZE = 50

SORT_COLUMNS = {
    "sku": "sku ASC",
    "received": "received DESC, sku ASC",
    "dispatched": "dispatched DESC, sku ASC",
}

TOTALS = """
SELECT sku,
       SUM(CASE kind WHEN 'receipt' THEN quantity ELSE 0 END) AS received,
       SUM(CASE kind WHEN 'dispatch' THEN quantity ELSE 0 END) AS dispatched
FROM movements
WHERE moved_at >= ? AND moved_at < ?
GROUP BY sku
"""


def movement_report(conn, since, until, sort, page):
    order_by = SORT_COLUMNS.get(sort)
    if order_by is None:
        raise ValueError(f"unknown sort {sort!r}")

    # A bare date sorts before every timestamp on that day.
    window = (since.isoformat(), (until + timedelta(days=1)).isoformat())
    total = conn.execute(f"SELECT COUNT(*) FROM ({TOTALS})", window).fetchone()[0]
    rows = conn.execute(
        f"{TOTALS} ORDER BY {order_by} LIMIT ? OFFSET ?",
        (*window, PAGE_SIZE, (page - 1) * PAGE_SIZE),
    ).fetchall()
    return {
        "page": page,
        "pages": -(-total // PAGE_SIZE),
        "rows": [dict(row) for row in rows],
    }
