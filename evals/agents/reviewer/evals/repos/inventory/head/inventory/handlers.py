from datetime import date

from . import catalogue, reports, stock


def list_items(conn, query, body):
    rows = conn.execute("SELECT * FROM items ORDER BY sku").fetchall()
    return 200, {"items": [dict(row) for row in rows]}


def reorder_list(conn, query, body):
    return 200, {"items": stock.below_reorder_level(conn)}


def movement_report(conn, query, body):
    try:
        since = date.fromisoformat(query["since"])
        until = date.fromisoformat(query["until"])
        page = int(query.get("page", 1))
        if until < since or page < 1:
            raise ValueError("empty range or page")
        report = reports.movement_report(conn, since, until, query.get("sort", "sku"), page)
    except (KeyError, ValueError, OverflowError):
        return 400, {"error": "check since, until, sort and page"}
    return 200, report


def import_catalogue(conn, query, body):
    try:
        created, updated = catalogue.import_csv(conn, body)
    except catalogue.ImportRejected as error:
        return 400, {"error": str(error)}
    return 200, {"created": created, "updated": updated}
