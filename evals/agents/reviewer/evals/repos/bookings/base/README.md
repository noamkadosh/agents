# Room booking

Backend for booking meeting rooms. The API gateway authenticates every request and hands
`booking.api.dispatch` the signed-in `User`.

Times are stored in UTC. A time sent without an offset is read as UTC.

Run the tests with `python3 -m unittest`.
