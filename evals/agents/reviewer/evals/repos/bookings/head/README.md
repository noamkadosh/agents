# Room booking

Backend for booking meeting rooms. The API gateway authenticates every request and hands
`booking.api.dispatch` the signed-in `User`.

Times are stored in UTC. A time sent without an offset is read as UTC.

## Cancelling

Members can cancel their own bookings; staff can cancel anyone's. A booking that has started
cannot be cancelled. The person who booked gets credit: the full price with at least two
hours' notice, half of it otherwise. Billing applies credits to the next invoice.

A cancelled booking frees its slot.

## Search and export

`GET /bookings/search?q=...&page=N` searches your own bookings by title, 20 per page,
starting at page 1. `GET /bookings/export` downloads all of them as a CSV file named after
today's date.

Run the tests with `python3 -m unittest`.
