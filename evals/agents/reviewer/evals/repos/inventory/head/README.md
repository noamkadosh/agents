# Inventory

Stock tracking for the warehouse. The gateway authenticates requests and passes the
signed-in `User` to `inventory.router.dispatch`. Everything under `/admin/` is for managers.

## Movement report

`GET /admin/reports/movements?since=YYYY-MM-DD&until=YYYY-MM-DD&sort=sku&page=1` totals
what was received and dispatched for each item that moved. Both dates are included. `sort` is `sku`,
`received` or `dispatched`; the last two list the largest first.

## Catalogue import

`POST /admin/import` takes CSV text with the columns `sku,name,reorder_level,tags`, where
tags are separated by `;`. Known SKUs are updated and new ones created. Tags are only ever
added. One bad row rejects the whole file.

Run the tests with `python3 -m unittest`.
