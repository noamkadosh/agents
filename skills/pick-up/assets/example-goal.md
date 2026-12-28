---
goal: Find a new job
why: A senior role on a small product team.
by: 2027-03-31
weekly:
  target: 8
  unit: applications
  count: >-
    Rows of ~/applications/status-log.tsv (tab-separated: number, date,
    from, to, source) whose date falls in this Mon–Sun and whose "to" column is Applied.
  stats:
    - applied: the same count
    - replies: rows whose "to" column is Responded
    - interviews: rows whose "to" column is Interview
habits:
  - id: apply
    label: Apply to roles
    count: 2 today
  - id: reach-out
    label: Reach out to people
    count: 3 today
  - id: leetcode
    label: LeetCode, 30 min
---

Today's goal tasks come from the job search, read-only:

- `curl -sf http://127.0.0.1:8080/api/prepared`: entries with `ready` true, best score first.
- `curl -sf http://127.0.0.1:8080/api/applied`: a role with `status` `Applied`, `appliedOn`
  over 7 days ago and empty `replies` is a follow-up. If the server is down, put that in `couldntSee`.
- Recruiter and interview threads in the mail, and interviews on the calendar (step 4).
