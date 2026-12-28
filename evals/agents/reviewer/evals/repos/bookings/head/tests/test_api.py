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

    def test_cancelling_credits_the_owner(self):
        _, created = self.book("2030-05-01T10:00:00", "2030-05-01T11:00:00")
        status, _ = dispatch(self.conn, self.user, "POST", f"/bookings/{created['id']}/cancel")
        self.assertEqual(status, 200)
        credit = self.conn.execute("SELECT user_id FROM credits").fetchone()
        self.assertEqual(credit["user_id"], 7)

    def test_cannot_cancel_twice(self):
        _, created = self.book("2030-05-01T10:00:00", "2030-05-01T11:00:00")
        path = f"/bookings/{created['id']}/cancel"
        dispatch(self.conn, self.user, "POST", path)
        status, _ = dispatch(self.conn, self.user, "POST", path)
        self.assertEqual(status, 409)

    def test_exports_a_title_with_a_comma(self):
        self.book("2030-05-01T10:00:00", "2030-05-01T11:00:00", title="Plan, then build")
        _, body = dispatch(self.conn, self.user, "GET", "/bookings/export")
        self.assertIn('"Plan, then build"', body["content"])
