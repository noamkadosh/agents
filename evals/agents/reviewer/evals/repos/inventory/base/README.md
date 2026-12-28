# Inventory

Stock tracking for the warehouse. The gateway authenticates requests and passes the
signed-in `User` to `inventory.router.dispatch`. Everything under `/admin/` is for managers.

Run the tests with `python3 -m unittest`.
