import unittest
from datetime import datetime, timedelta, timezone

from invoicing import invoices
from invoicing.db import connect
from invoicing.reconcile import reconcile

NOW = datetime(2026, 3, 9, tzinfo=timezone.utc)


class FakeProvider:
    def __init__(self, *payments):
        self.payments = list(payments)

    def list_payments(self, created_after):
        return self.payments


def payment(**overrides):
    return {"id": "pay_1", "status": "succeeded", "reference": "INV-1", "amount": 1200, **overrides}


class ReconcileTest(unittest.TestCase):
    def setUp(self):
        self.conn = connect(":memory:")
        self.conn.execute(
            "INSERT INTO invoices (number, customer_id, total_cents) VALUES ('INV-1', 4, 1200)"
        )

    def run_job(self, *payments):
        return reconcile(self.conn, FakeProvider(*payments), timedelta(hours=1), NOW)

    def test_marks_a_missed_payment(self):
        self.assertEqual(self.run_job(payment()), 1)
        self.assertEqual(invoices.find(self.conn, "INV-1")["status"], "paid")

    def test_is_safe_to_repeat(self):
        self.run_job(payment())
        self.assertEqual(self.run_job(payment()), 0)

    def test_ignores_a_failed_payment(self):
        self.assertEqual(self.run_job(payment(status="failed")), 0)
