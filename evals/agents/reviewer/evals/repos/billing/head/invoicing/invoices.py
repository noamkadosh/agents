def find(conn, number):
    return conn.execute("SELECT * FROM invoices WHERE number = ?", (number,)).fetchone()


def mark_paid(conn, number, payment_id):
    """Mark an open invoice paid. Returns False if there was no open invoice to mark."""
    with conn:
        cursor = conn.execute(
            "UPDATE invoices SET status = 'paid', payment_id = ? WHERE number = ? AND status = 'open'",
            (payment_id, number),
        )
    return cursor.rowcount == 1


def to_payload(invoice):
    return {
        "number": invoice["number"],
        "amount_due_cents": invoice["total_cents"],
        "status": invoice["status"],
    }
