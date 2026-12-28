from . import invoices


def get_invoice(conn, customer_id, number):
    invoice = invoices.find(conn, number)
    if invoice is None or invoice["customer_id"] != customer_id:
        return 404, {"error": "not found"}
    return 200, invoices.to_payload(invoice)


def confirm_payment(conn, provider, payment_id):
    payment = provider.get_payment(payment_id)
    if payment["status"] != "succeeded":
        return 409, {"error": "payment has not succeeded"}
    invoices.mark_paid(conn, payment["reference"], payment["id"])
    return 204, None
