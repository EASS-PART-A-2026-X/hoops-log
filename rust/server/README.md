# `hoops_server`: the Hoops Log API in Rust

The same endpoints as the Python backend (`backend/`), written to be **compared** with it. The Python backend stays
the reference; nothing in the app uses this server.

```sh
cargo build -p hoops_server            # needs ~/.cargo/bin and ~/.local/bin on PATH (see PLAN.md)
equiv/run_rust_server.sh 8031          # a throwaway database, raised rate limits; prints the PID
target/debug/hoops_server --port 8031  # by hand: DATABASE_URL=sqlite:///some/file.db (default ./data/rust-app.db)
```

Settings (the same names as the Python backend where there is one): `DATABASE_URL` (SQLite: `sqlite:///relative.db`
or `sqlite:////absolute.db`; `sqlite://` is in memory; any file named `app.db` is refused. PostgreSQL: `postgresql://`,
`postgres://` or `postgresql+psycopg://`; a database that is not on this machine is refused unless
`ALLOW_REMOTE_DATABASE=1`, and one whose name has no `test` word, like `hoops_test`, unless `ALLOW_ANY_DATABASE=1`), `FRONTEND_ORIGINS`, `CLIENT_IP_HEADER`, `LOGIN_ATTEMPTS`, `LOGIN_FAILURES`,
`REGISTER_ATTEMPTS`, `AI_SERVICE_URL` (default `http://localhost:8001`), `AI_SERVICE_TOKEN`, `AI_RATE_LIMIT`
(chat requests a minute, default 10). Flags: `--host` (default 127.0.0.1), `--port` (default 8030).

**By default it cannot touch the real app.** It refuses port 8000 and the Python backend's database file (any
`.../data/app.db`; its own default file is `./data/rust-app.db`). It refuses a Postgres database that is not on this
machine or whose name has no `test` word; the two `ALLOW_...` settings above switch that off on purpose. (A tunnel to a
remote database named like a test one would get through.) The equivalence scripts only ever start it on a
temporary database.

## What it does

`GET /health`, `POST /auth/register`, `POST /auth/login`, `GET /auth/me`, `POST /auth/logout`, `GET`/`POST /shots`,
`GET`/`PATCH`/`DELETE /shots/{id}`, `GET /demo/shots`, `GET /chart.svg`, `POST /chat`, `GET /chat/status`,
`GET`/`DELETE /chat/history`. The answers, the validation rules, the order
in which things are checked (a broken JSON body is reported before the login, the login before path and query
values, those before the body's fields), the 404/405/307 behaviour, the security headers and the password hash
format are copied from the Python backend and checked against it (see `../VERIFICATION.md`).

## Known differences (deliberate or not yet done)

| Area | Difference |
|---|---|
| AI service calls | No redirects are followed, as in Python. The status check has 3 s in all (Python: 3 s for each step of the call). "Never connected" (503 rather than 502) is told from the kind of error, and a failed name lookup from the standard library's message. A failed TLS handshake (bad certificate, not a TLS server) is 503 too, but a connection reset in the middle of the handshake is 502 here and 503 in Python. |
| Database | SQLite or PostgreSQL. On PostgreSQL the tables are the ones SQLModel creates, so both servers can use one database. One connection behind a lock (Python keeps a pool), checked before use (5 s) and reopened (15 s at most); while the database is down, waiting requests try one after another. Not limited: a query already running when the connection goes silent (until TCP gives up, or for good behind a proxy that still answers TCP), and a connection attempt that timed out, or an old connection replaced while silent, keeps its thread until the other side closes it. On this machine TLS follows the address's `sslmode` (`disable`, `prefer`, `require`); any other database is always reached with TLS. The certificate is checked against the public roots whenever TLS is used; `verify-ca`/`verify-full` are not accepted. A hosted database (Neon) has not been tried. |
| 422 answers | `type`, `loc` and `msg` of each error are copied and compared; `ctx` is left out and the echoed `input` is not compared. |
| API docs | `/docs`, `/redoc` and `/openapi.json` are not served (404). |
| Email addresses | A subset of `pydantic.EmailStr`: ASCII and letter-script addresses, the length and label rules, the special-use names, the refusal reasons. Not copied: IDNA (`xn--` names stay as typed instead of becoming letters, and a broken one is accepted), the Unicode names of unusual characters in a reason (`U+XXXX` instead), the separate texts for a bad bracketed IP address. |
| Integers in a path or query | Pydantic reads some text starting with 0 and holding a minus (`0-0`, `0-1`) as 0; the Rust server refuses it (400-level 422 `int_parsing`). |
| Dates as numbers | Fractional timestamps are rounded to the microsecond for positive numbers; tiny negative fractions behave differently. |
| JSON | UTF-16/32 bodies are not detected (answered 400, Python would decode them). Nesting deeper than 5,000 levels is refused with the same 400 Python gives for a RecursionError, but Python only does that at about 65,000 levels (it depends on the interpreter's stack): the parser needs about 2 KB of stack per level (5,000 levels: 8 to 12 MB), so the limit is lower on purpose; requests run on at most 64 threads with 64 MB stacks each. An integer of more than 4,300 digits is that same 400, as in Python. |
| Redirect `Location` | Built from the request's `Host` header and always `http://`, with the path re-encoded; not compared with Starlette's exact form. |
| Database guard | Refuses any file named `app.db` (any capitals), `file:` addresses, and a link that leads to such a file; it cannot tell a hard link or a copy under another name. |
| Logging | No access log; the "wrong CLIENT_IP_HEADER" warning of the Python backend is not printed. |
| Large bodies | A body over 4 MiB is refused with 413 `{"detail":"Request body too large"}`; the Python backend sets no limit of its own. |
| Rate limiter | Ported with the same 10,000-key memory limit: a caller who makes thousands of different keys can push another caller's counter out (the same trade-off as the Python backend). After a login clears a counter and the same key is used again, that key sits twice in the eviction order, so a full table may forget it a little earlier than "oldest first" (a small difference from Python). |
| Hash cost | The same scrypt parameters; the server runs hashing on a blocking thread. |

## Tests

`cargo test -p hoops_server` (routing, accounts, shots, ownership, the way bodies are read, chart, demo, chat against
a stand-in AI service; in-memory database) and the equivalence checks in `../equiv/` (`run_server_gate.sh` on SQLite,
`run_postgres_gate.sh` on a throwaway PostgreSQL in Docker).
