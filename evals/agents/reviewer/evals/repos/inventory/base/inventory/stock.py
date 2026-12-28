ON_HAND = """
SELECT items.sku, items.name, items.reorder_level,
       COALESCE(SUM(CASE movements.kind WHEN 'receipt' THEN movements.quantity
                                        ELSE -movements.quantity END), 0) AS on_hand
FROM items LEFT JOIN movements ON movements.sku = items.sku
GROUP BY items.sku
"""


def below_reorder_level(conn):
    rows = conn.execute(
        f"SELECT * FROM ({ON_HAND}) WHERE on_hand < reorder_level ORDER BY sku"
    ).fetchall()
    return [dict(row) for row in rows]
