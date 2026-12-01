# The dev corpus

| File | What it is |
|---|---|
| `seed.jsonl` | The failure zoo and the ordering cases from week 1: one or two per stage |
| `dev.jsonl` | The seed, plus cases that break one thing at a time, at least 30 per stage from S1 to S5b |

Each line is one case: its starting state (`setup`), one signed transaction (`tx`, base64), the
stage the instructors say it stops at, what LiteSVM 0.18.2 did with it (`expected`), and a
`note` saying how it was built.

Every `expected` block was produced by running the reference twice with identical results. None
was typed by hand. If you think one is wrong, it goes in your divergence log as a corpus
problem, with the reason; don't edit the file.

Some cases break two things at once, to show which check runs first. Their notes start with
"Two things".
