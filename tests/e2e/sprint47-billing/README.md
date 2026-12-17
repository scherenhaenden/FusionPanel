# Persistent billing HTTP acceptance

The hosted job launches the real API and CLI with a temporary SQLite database,
a random admin token and a random Stripe signing secret. It records usage,
generates an invoice, sends signed failure and payment webhooks, checks invalid
signatures and replay conflicts, waits for the grace deadline, and restarts the
API to exercise its real startup reconciliation. It verifies suspension,
blocked administrative bypass, recovery, audit history and persistence across
another restart.

No Stripe service is contacted. The webhook payloads are locally generated
fixtures signed with the same HMAC scheme as the production endpoint. The
scheduler is exercised on startup after the grace deadline. This does not
qualify external payment delivery or a payment-provider integration.
