from dataclasses import dataclass
from datetime import datetime, timezone


@dataclass(frozen=True)
class User:
    id: int
    is_staff: bool = False


def parse_time(value):
    """Parse an ISO 8601 string into a naive UTC datetime."""
    moment = datetime.fromisoformat(value)
    if moment.tzinfo is not None:
        moment = moment.astimezone(timezone.utc).replace(tzinfo=None)
    return moment.replace(microsecond=0)


def utc_now():
    return datetime.now(timezone.utc).replace(tzinfo=None, microsecond=0)
