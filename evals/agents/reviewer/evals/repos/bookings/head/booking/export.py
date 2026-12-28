import csv
import io

COLUMNS = ["id", "room_id", "title", "starts_at", "ends_at", "price_cents", "status"]


def to_csv(rows):
    out = io.StringIO()
    writer = csv.writer(out)
    writer.writerow(COLUMNS)
    for row in rows:
        writer.writerow([row[column] for column in COLUMNS])
    return out.getvalue()


def export_filename(today):
    return f"bookings-{today:%Y-%M-%d}.csv"
