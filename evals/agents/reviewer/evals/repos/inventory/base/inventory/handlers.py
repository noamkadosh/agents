from . import stock


def list_items(conn, query, body):
    rows = conn.execute("SELECT * FROM items ORDER BY sku").fetchall()
    return 200, {"items": [dict(row) for row in rows]}


def reorder_list(conn, query, body):
    return 200, {"items": stock.below_reorder_level(conn)}
