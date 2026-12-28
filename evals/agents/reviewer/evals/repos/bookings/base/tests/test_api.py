import unittest

from booking.api import dispatch
from booking.db import connect
from booking.models import User


class BookingTest(unittest.TestCase):
    def setUp(self):
        self.conn = connect(":memory:")
        self.conn.execute("INSERT INTO rooms (id, name, hourly_cents) VALUES (1, 'Oak', 2500)")
        self.user = User(id=7)

    def book(self, starts, ends, title="Planning"):
        body = {"room_id": 1, "title": title, "starts_at": starts, "ends_at": ends}
        return dispatch(self.conn, self.user, "POST", "/bookings", body=body)

    def test_books_a_free_room(self):
        status, _ = self.book("2030-05-01T10:00:00", "2030-05-01T11:00:00")
        self.assertEqual(status, 201)

    def test_rejects_an_overlap(self):
        self.book("2030-05-01T10:00:00", "2030-05-01T11:00:00")
        status, _ = self.book("2030-05-01T10:30:00", "2030-05-01T11:30:00")
        self.assertEqual(status, 409)
