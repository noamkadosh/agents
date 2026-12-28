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

    def test_import_is_repeatable(self):
        text = "sku,name,reorder_level,tags\nNUT-8,Nut 8mm,10,metal;Metal\n"
        for expected in [(1, 0), (0, 1)]:
            _, body = dispatch(self.conn, MANAGER, "POST", "/admin/import", body=text)
            self.assertEqual((body["created"], body["updated"]), expected)

    def test_a_bad_row_rejects_the_whole_import(self):
        text = "sku,name,reorder_level,tags\nNUT-8,Nut 8mm,10,metal\nNUT-9,Nut 9mm,1_0,\n"
        status, body = dispatch(self.conn, MANAGER, "POST", "/admin/import", body=text)
        self.assertEqual((status, body["error"][:7]), (400, "line 3:"))
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM items").fetchone()[0], 1)

    def test_report_includes_the_last_day(self):
        with self.conn:
            self.conn.execute(
                "INSERT INTO movements (sku, kind, quantity, moved_at)"
                " VALUES ('BOLT-8', 'receipt', 5, '2026-03-31T23:59:59')"
            )
        query = {"since": "2026-03-01", "until": "2026-03-31"}
        _, body = dispatch(self.conn, MANAGER, "GET", "/admin/reports/movements", query=query)
        self.assertEqual((body["pages"], body["rows"][0]["received"]), (1, 5))
