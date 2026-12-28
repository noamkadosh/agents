import re

from . import store
from .models import parse_time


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


ROUTES = [
    ("POST", r"/bookings", post_booking),
    ("GET", r"/bookings", get_bookings),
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
