# Invoicing

Issues invoices and records when they are paid. Money is collected by our payment provider;
we bill in USD only, and the provider only accepts a payment for an invoice's full amount.

`GET /invoices/<number>` is read by the customer portal, which lives in its own repository.

After checkout the browser returns with a payment id, and `POST /payments/<id>/confirm`
marks the matching invoice paid.

Scheduled jobs and environment variables are managed in the deployment repository.

Run the tests with `python3 -m unittest`.
