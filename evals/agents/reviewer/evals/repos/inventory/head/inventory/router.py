from dataclasses import dataclass

from . import handlers


@dataclass(frozen=True)
class User:
    id: int
    role: str


ROUTES = {
    ("GET", "/items"): handlers.list_items,
    ("GET", "/admin/reorder"): handlers.reorder_list,
    ("GET", "/admin/reports/movements"): handlers.movement_report,
    ("POST", "/admin/import"): handlers.import_catalogue,
}


def dispatch(conn, user, method, path, query=None, body=""):
    if path.startswith("/admin/") and user.role != "manager":
        return 403, {"error": "managers only"}
    handler = ROUTES.get((method, path))
    if handler is None:
        return 404, {"error": "not found"}
    return handler(conn, query or {}, body)
