import unittest

from inventory.db import connect
from inventory.router import User, dispatch

MANAGER = User(id=1, role="manager")
PICKER = User(id=2, role="picker")


class RouterTest(unittest.TestCase):
    def setUp(self):
        self.conn = connect(":memory:")
        with self.conn:
            self.conn.execute("INSERT INTO items VALUES ('BOLT-8', 'Bolt 8mm', 50)")

    def test_admin_needs_a_manager(self):
        status, _ = dispatch(self.conn, PICKER, "GET", "/admin/reorder")
        self.assertEqual(status, 403)

    def test_lists_what_to_reorder(self):
        _, body = dispatch(self.conn, MANAGER, "GET", "/admin/reorder")
        self.assertEqual([item["sku"] for item in body["items"]], ["BOLT-8"])
