from datetime import timedelta

from .db import transaction
from .models import parse_time
from .refunds import refund_cents

MAX_LENGTH = timedelta(hours=8)
PAGE_SIZE = 20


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


def cancel_booking(conn, user, booking_id, now):
    """Cancel a booking and credit its owner. Returns the credit in cents."""
    with transaction(conn):
        booking = conn.execute("SELECT * FROM bookings WHERE id = ?", (booking_id,)).fetchone()
        if booking is None:
            raise NotFound(f"no booking {user.id}")
        if booking["status"] == "cancelled":
            raise Conflict("the booking is already cancelled")
        starts = parse_time(booking["starts_at"])
        if starts <= now:
            raise Conflict("a booking that has started cannot be cancelled")
        amount = refund_cents(booking["price_cents"], starts, now)
        conn.execute("UPDATE bookings SET status = 'cancelled' WHERE id = ?", (booking_id,))
        conn.execute(
            "INSERT INTO credits (user_id, booking_id, amount_cents) VALUES (?, ?, ?)",
            (booking["user_id"], booking_id, amount),
        )
    return amount


def search_bookings(conn, user_id, text, page):
    """One page of the user's bookings whose title contains `text`. Pages start at 1."""
    term = text.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
    offset = page * PAGE_SIZE
    sql = (
        f"SELECT * FROM bookings WHERE user_id = ? AND title LIKE '%{term}%' ESCAPE '\\'"
        " ORDER BY starts_at, id LIMIT ? OFFSET ?"
    )
    return conn.execute(sql, (user_id, PAGE_SIZE, offset)).fetchall()
