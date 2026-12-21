# AI costs the dashboard can't read on its own

The health dashboard reads OpenAI's bill directly. Anthropic has no billing
API, so the Claude plan price and any extra credits bought from Anthropic
are listed here. Gemini runs on the free tier and costs nothing.

To change something on the iPad: open this file on GitHub, tap the pencil,
edit the line, and commit to `main`. The next refresh picks it up.

## Claude plan

- Monthly: $21.52 (Pro plan, including tax)

The dashboard records the day it first sees a new price and asks for a
check after six months.

## Anthropic credit top-ups

One line per purchase: `- YYYY-MM-DD $amount`, optionally followed by a note.
If you only know the month, write `- YYYY-MM $amount`; it counts from the
1st and is marked approximate. Top-ups from the last 30 days are added to
the Anthropic figure. Free promotional credits don't belong here.

- 2026-11 $40 (exact day unknown)
- 2026-12-20 $100
