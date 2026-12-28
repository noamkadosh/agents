from datetime import timedelta

FULL_REFUND_NOTICE = timedelta(hours=2)


def refund_cents(price_cents, starts, now):
    """Credit owed for cancelling, at `now`, a booking that starts at `starts`."""
    notice = starts - now
    if notice.seconds >= FULL_REFUND_NOTICE.total_seconds():
        return price_cents
    return price_cents // 2
