import unittest

from invoicing import api
from invoicing.db import connect


class ApiTest(unittest.TestCase):
    def setUp(self):
        self.conn = connect(":memory:")
        self.conn.execute(
            "INSERT INTO invoices (number, customer_id, total_cents) VALUES ('INV-1', 4, 1200)"
        )

    def test_hides_other_customers_invoices(self):
        status, _ = api.get_invoice(self.conn, 5, "INV-1")
        self.assertEqual(status, 404)

    def test_shows_an_invoice(self):
        status, body = api.get_invoice(self.conn, 4, "INV-1")
        self.assertEqual((status, body["amount_due_cents"]), (200, 1200))
