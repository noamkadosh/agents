"""Mark invoices paid for payments whose confirmation never reached us."""

import logging
import os
from datetime import datetime, timedelta, timezone

from . import invoices
from .db import connect
from .provider import ProviderClient

log = logging.getLogger(__name__)


def reconcile(conn, provider, lookback, now):
    """Apply succeeded payments created within `lookback`. Returns how many invoices changed."""
    changed = 0
    for payment in provider.list_payments(created_after=now - lookback):
        if payment["status"] != "succeeded":
            continue
        invoice = invoices.find(conn, payment["reference"])
        if invoice is None:
            log.warning("payment %s matches no invoice", payment["id"])
            continue
        if payment["amount"] < invoice["total_cents"]:
            log.warning("payment %s does not cover invoice %s", payment["id"], invoice["number"])
            continue
        if invoices.mark_paid(conn, invoice["number"], payment["id"]):
            changed += 1
    return changed


def main():
    logging.basicConfig(level=logging.INFO)
    conn = connect(os.environ["INVOICING_DB"])
    provider = ProviderClient(os.environ["PROVIDER_URL"], os.environ["PROVIDER_API_KEY"])
    lookback = timedelta(hours=int(os.environ["RECONCILE_LOOKBACK_HOURS"]))
    changed = reconcile(conn, provider, lookback, datetime.now(timezone.utc))
    log.info("marked %d invoices paid", changed)


if __name__ == "__main__":
    main()
