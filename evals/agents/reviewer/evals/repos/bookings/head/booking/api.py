import re

from . import store
from .export import export_filename, to_csv
from .models import parse_time, utc_now


def post_booking(conn, user, query, body):
    try:
        room_id = int(body["room_id"])
        title = str(body["title"])
        starts = parse_time(body["starts_at"])
        ends = parse_time(body["ends_at"])
    except (KeyError, TypeError, ValueError):
        return 400, {"error": "room_id, title, starts_at and ends_at are required"}
    booking_id = store.create_booking(conn, user, room_id, title, starts, ends)
    return 201, {"id": booking_id}


def get_bookings(conn, user, query, body):
    return 200, {"results": [dict(row) for row in store.list_bookings(conn, user.id)]}


def post_cancel(conn, user, query, body, booking_id):
    amount = store.cancel_booking(conn, user, int(booking_id), utc_now())
    return 200, {"message": f"Booking cancelled. Credit issued: ${amount / 100}"}


def get_search(conn, user, query, body):
    try:
        page = int(query.get("page", 1))
    except ValueError:
        page = 0
    if not 1 <= page <= 10_000:
        return 400, {"error": "page must be a number from 1 to 10000"}
    rows = store.search_bookings(conn, user.id, str(query.get("q", "")), page)
    return 200, {"page": page, "results": [dict(row) for row in rows]}


def get_export(conn, user, query, body):
    filename = export_filename(utc_now())
    return 200, {
        "content_type": "text/csv",
        "content_disposition": f'attachment; filename="{filename}"',
        "content": to_csv(store.list_bookings(conn, user.id)),
    }


ROUTES = [
    ("POST", r"/bookings", post_booking),
    ("GET", r"/bookings", get_bookings),
    ("GET", r"/bookings/search", get_search),
    ("GET", r"/bookings/export", get_export),
    ("POST", r"/bookings/([0-9]{1,18})/cancel", post_cancel),
]


def dispatch(conn, user, method, path, query=None, body=None):
    for route_method, pattern, handler in ROUTES:
        match = re.fullmatch(pattern, path)
        if match and route_method == method:
            try:
                return handler(conn, user, query or {}, body or {}, *match.groups())
            except store.BookingError as error:
                return error.status, {"error": str(error)}
    return 404, {"error": "not found"}
