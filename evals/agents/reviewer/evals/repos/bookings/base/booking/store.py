from datetime import timedelta

from .db import transaction

MAX_LENGTH = timedelta(hours=8)


class BookingError(Exception):
    status = 400


class NotFound(BookingError):
    status = 404


class Conflict(BookingError):
    status = 409


def create_booking(conn, user, room_id, title, starts, ends):
    if not title.strip():
        raise BookingError("title is required")
    if not starts < ends <= starts + MAX_LENGTH:
        raise BookingError("a booking must end after it starts and last at most 8 hours")

    with transaction(conn):
        room = conn.execute("SELECT * FROM rooms WHERE id = ?", (room_id,)).fetchone()
        if room is None:
            raise NotFound(f"no room {room_id}")
        clash = conn.execute(
            "SELECT 1 FROM bookings WHERE room_id = ? AND starts_at < ? AND ends_at > ?",
            (room_id, ends.isoformat(), starts.isoformat()),
        ).fetchone()
        if clash:
            raise Conflict("the room is already booked for that time")
        price = room["hourly_cents"] * int((ends - starts).total_seconds()) // 3600
        cursor = conn.execute(
            "INSERT INTO bookings (room_id, user_id, title, starts_at, ends_at, price_cents)"
            " VALUES (?, ?, ?, ?, ?, ?)",
            (room_id, user.id, title.strip(), starts.isoformat(), ends.isoformat(), price),
        )
    return cursor.lastrowid


def list_bookings(conn, user_id):
    return conn.execute(
        "SELECT * FROM bookings WHERE user_id = ? ORDER BY starts_at, id", (user_id,)
    ).fetchall()
