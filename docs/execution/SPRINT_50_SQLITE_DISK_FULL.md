# Bounded SQLite disk-full recovery

The hosted test uses the real control store with a private temporary SQLite
file. A child process limits its connection with `PRAGMA max_page_count` and
attempts a large resource write. The test requires SQLite's actual
`SQLITE_FULL` error, checks that the failed resource is absent and the prior
resource remains, then exits without closing the connection.

A fresh process connection checks `PRAGMA integrity_check`, confirms the
committed resource survived, and writes the previously failed resource after
the quota is removed. Another reopen checks persistence. Scratch data is removed
after the test, and the host filesystem is never filled.

This qualifies a SQLite page-limit failure and store recovery. It does not
qualify filesystem ENOSPC, other database engines, distributed failover or
production storage recovery. The quota applies to the child's SQLite connection.
