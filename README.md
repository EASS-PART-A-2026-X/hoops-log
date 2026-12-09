# Hoops Log

[![ci: backend tests, mutation score and Docker](https://img.shields.io/github/actions/workflow/status/EASS-PART-A-2026-X/hoops-log/ci.yml?branch=main&label=ci%3A%20tests%20%2B%20mutation%20%2B%20docker)](https://github.com/EASS-PART-A-2026-X/hoops-log/actions/workflows/ci.yml)
[![e2e: real-browser suite](https://img.shields.io/github/actions/workflow/status/EASS-PART-A-2026-X/hoops-log/e2e.yml?branch=main&label=e2e%3A%20real%20browser)](https://github.com/EASS-PART-A-2026-X/hoops-log/actions/workflows/e2e.yml)
[![ex1 tag](https://img.shields.io/badge/ex1-backend%20done-2ea44f)](https://github.com/EASS-PART-A-2026-X/hoops-log/tree/ex1)
[![ex2 tag](https://img.shields.io/badge/ex2-frontend%20done-2ea44f)](https://github.com/EASS-PART-A-2026-X/hoops-log/tree/ex2)
[![latest tag](https://img.shields.io/github/v/tag/EASS-PART-A-2026-X/hoops-log?label=latest%20tag)](https://github.com/EASS-PART-A-2026-X/hoops-log/tags)

![Python 3.14](https://img.shields.io/badge/Python-3.14-3776ab?logo=python&logoColor=white)
![FastAPI](https://img.shields.io/badge/FastAPI-009688?logo=fastapi&logoColor=white)
![SQLite](https://img.shields.io/badge/SQLite-003b57?logo=sqlite&logoColor=white)
![Docker](https://img.shields.io/badge/Docker-2496ed?logo=docker&logoColor=white)
![React 19](https://img.shields.io/badge/React-19-20232a?logo=react&logoColor=61dafb)
![TypeScript](https://img.shields.io/badge/TypeScript-3178c6?logo=typescript&logoColor=white)
![Three.js](https://img.shields.io/badge/Three.js-000000?logo=threedotjs&logoColor=white)
![Vite](https://img.shields.io/badge/Vite-646cff?logo=vite&logoColor=white)
![Playwright](https://img.shields.io/badge/Playwright-2ead33?logo=playwright&logoColor=white)

A shot chart for basketball players and coaches: log your shots, see where you score, and compare yourself with NBA players. A FastAPI backend stores the shots; a React app draws them on a 3D court.

![Hoops Log: the heat map of a player's shots on a 3D court, with the shooting percentage of each zone](docs/images/hoops-log.png)

[Run it](#run-it) · [The app](#the-app) · [Endpoints](#endpoints) · [Security](#accounts-and-security) · [Analytics and privacy](#analytics-and-privacy) · [Tests](#test) · [How I know the tests are good](#how-i-know-the-tests-are-good) · [The AI service](#the-ai-service) · [How the AI path fails](#how-the-ai-path-fails) · [How I evaluate the AI](#how-i-evaluate-the-ai) · [The software factory](#the-software-factory) · [AI use](#ai-use) · [Open-source contributions](#open-source-contributions)

**Course checklist**
- [x] **EX1, backend:** CRUD API with validation, SQLite that survives restarts, Docker, and tests with a mutation score ([how I know the tests are good](#how-i-know-the-tests-are-good))
- [x] **EX2, frontend:** React app on the same API with accounts (log in and sign up), loading, empty and error states, a built-in demo, unit tests and a real-browser suite that also runs every night ([frontend/README.md](frontend/README.md))
- [ ] **EX3, AI service and operations:** in progress. Done: Deni's chat on a Pydantic AI service with a real model, Docker Compose, failure tests, an evaluation set, and a software factory. To do: deployment, a release tag and the demo video

## Versions handed in
Each hand-in is pinned by a git tag, so the link keeps showing exactly what was submitted even after `main` moves on.

| Hand-in | Tag | Commit | What it is |
|---|---|---|---|
| EX1 | [`ex1`](https://github.com/EASS-PART-A-2026-X/hoops-log/tree/ex1) | `401568d` | Backend only, tested on 6 Nov 2026 |
| EX2 | [`ex2`](https://github.com/EASS-PART-A-2026-X/hoops-log/tree/ex2) | `2555278` | Backend and browser frontend |
| EX3 | `ex3` (added on submission) | | Three services, AI service, Compose, evals |

## Run it
Two programs run at once, each in its own terminal. You need [uv](https://docs.astral.sh/uv/) (0.12 or newer; it installs Python 3.14 for you) and Node 24 or newer.

```bash
cd backend && uv run fastapi dev          # API on http://localhost:8000
cd frontend && npm install && npm run dev # app on http://localhost:5173
```

Open http://localhost:5173, press START, then sign up (email, username, password, typed twice). A new account starts with no shots: add one, or press **DEMO** to see a full court with made-up shots. Shots live in SQLite (`backend/data/app.db`, git-ignored), so they survive a restart. The frontend's own README covers its settings, the tests and the browser tests ([frontend/README.md](frontend/README.md)).

Interactive API docs: http://localhost:8000/docs

The commands below run from `backend/`, except the Compose ones, which run from the repo root. Deni's chat needs the AI service as well (see [the AI service](#the-ai-service)); without it everything else works.

### Backend only, with Docker
Stop `fastapi dev` first (Ctrl+C): if it still holds port 8000, `curl` reaches it instead of the container. Run these from `backend/`.

```bash
docker build -t hoops-log-backend .
docker run -d --name backend -p 127.0.0.1:8000:8000 -v backend-data:/app/data hoops-log-backend
curl -sS --retry 10 --retry-all-errors --retry-delay 1 localhost:8000/health   # {"status":"ok"}
```

The named volume holds the database, so shots survive `docker rm -f backend` and a new `docker run` with the same `-v`. Without it a new container starts empty (no accounts, no shots). `docker volume rm backend-data` deletes the data. Settings are environment variables (see `backend/.env.example`): set them in the shell, or with `docker run -e`.

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | `sqlite:///./data/app.db` | The database. SQLite by default (a file). For a hosted database give a Postgres address such as the one Neon shows (`postgresql://user:password@host/db?sslmode=require`): the app only rewrites its start to name its driver (psycopg 3), keeps the rest, makes the tables on first start and upgrades a database made before accounts. With Neon use the **direct** connection string, not the "pooled" one (the app keeps a small pool of its own, and the pooled string has not been tried). Keep the password out of Git: set it as an environment variable of the service. |
| `FRONTEND_ORIGINS` | `http://localhost:5173,http://127.0.0.1:5173` | The page addresses (comma separated) allowed to call the API from a browser. Set it to the real address when deployed. |
| `LOGIN_ATTEMPTS` | `30` | Login tries per address in 5 minutes. |
| `LOGIN_FAILURES` | `8` | Failed logins per address and account in 5 minutes. |
| `REGISTER_ATTEMPTS` | `10` | Sign-ups per address per hour. |
| `CLIENT_IP_HEADER` | *(empty)* | Which request header holds the visitor's address, for the rate limits above. Empty: the connection's address, which behind a host's proxy is the proxy's (every visitor looks the same). Name a header the proxy **overwrites** (Render sits behind Cloudflare, which writes `cf-connecting-ip`: stated in Render's articles, to be confirmed on the first deploy). Never `X-Forwarded-For`: a caller can put their own value first. Set it **only** when the app cannot be reached except through that proxy: a caller who reaches it directly would choose their own address. Keep it unset for local runs and Compose. Addresses are normalised (IPv4-mapped IPv6 is the IPv4 address, an IPv6 address stands for its /64, a scope id is refused; a visitor given a larger IPv6 block, a /56 or /48, can still get many budgets, and visitors that share one /64 share a budget: accepted); a missing or invalid value falls back to the connection's address and is logged once. |
| `AI_SERVICE_URL` | `http://localhost:8001` | Where the AI service listens (`ai-service/`). Only `/chat` and `/chat/status` use it. |
| `AI_RATE_LIMIT` | `10` | How many `POST /chat` requests are allowed per minute, all callers together (one shared budget on purpose: it protects the model's small free quota, and a limit per visitor would not cap the total; the cost is that one heavy user can use up the minute for everybody). Only requests that pass validation count. Read on every request, so it changes without a restart. Not a whole number of at least 1: the default. |
| `AI_SERVICE_TOKEN` | *(empty)* | If the AI service asks for a token (its own `AI_SERVICE_TOKEN`), the same value is sent in the `X-Service-Token` header. |

### The whole app with Docker Compose
One command starts all three services (run it from the repo root; stop `fastapi dev` and `vite` first, they use the same ports):

```bash
docker compose up --build
```

| Service | Address | Notes |
|---|---|---|
| frontend | http://localhost:5173 | the built site, served by nginx |
| backend | http://localhost:8000 | docs at `/docs`; the database is the named volume `backend-data` |
| ai-service | *(not published)* | stateless; only the backend calls it, as `http://ai-service:8001`. Not on a host port on purpose: from your machine it would skip the backend's rate limit and could spend a real model key. |

- **No setup needed.** The AI service starts with `AI_MODEL=test`, the library's fake model: no key, no network, canned answers. For a real model copy `.env.example` to `.env` (git-ignored), set `AI_MODEL=groq:openai/gpt-oss-120b` and your own `GROQ_API_KEY`, then `docker compose up --build` again.
- **Healthchecks.** Each service has one (`docker compose ps` shows `healthy`). The frontend waits for a healthy backend. The backend does **not** wait for the AI service: with the AI service down, accounts and shots still work and `/chat` answers 503 with a plain message. `docker compose stop ai-service` shows it; `docker compose start ai-service` brings it back.
- **Pinned images.** The four base images (Python, uv, Node, nginx) are pinned by digest in the Dockerfiles, so a new upstream build of those images cannot change what you run (the Dockerfile syntax line and the GitHub Action versions in CI are not pinned). A pin stands still, so it goes stale and needs a deliberate update: each Dockerfile says how, and `python3 scripts/pin_check.py` reports a pin whose digest is gone or whose tag has moved on.
- **Data survives.** `docker compose down` then `up` keeps the accounts, shots and saved chats (the volume). `docker compose down -v` deletes them.
- **Ports.** Set `BACKEND_PORT` or `FRONTEND_PORT` to move a service on your machine (everything is published on `127.0.0.1` only; the frontend follows `BACKEND_PORT` by itself). The browser app only works on its default ports, because the backend's CORS list names `localhost:5173`.
- **Check it.** `python3 scripts/compose_check.py` builds the stack on spare ports and checks health, the frontend (and that its bundle points at the backend), CORS, persistence, and the AI service being stopped and restarted (about a minute). `scripts/ci.sh --docker` runs it too.

### On the internet, for free
`render.yaml` describes the three services for Render (free plans), with Neon Postgres for the data and Groq for the model; [docs/deploy.md](docs/deploy.md) has the steps, the values you need and what is still to be confirmed on the first deploy. [docs/runbook.md](docs/runbook.md) is what to do when something is wrong, how to redeploy and roll back, and how to rotate the keys. The Docker images listen on `PORT` when a host sets it.

## The app
Screenshots use generated demo shots, not real games.

| | |
|---|---|
| ![The login screen: log in with a username or email, or sign up](docs/images/login.jpg)<br>**Log in or sign up**: after PRESS START, with an eye to show the password. | ![A new account's empty court, with ADD YOUR FIRST SHOT and TRY THE DEMO](docs/images/welcome.jpg)<br>**A new account** starts empty: add a shot, or try the demo. Its shots are only its own. |
| ![vs NBA: the player's numbers against Kevin Durant, with areas led and a verdict](docs/images/vs-nba.jpg)<br>**vs NBA**: you against the league average or a chosen player. | ![Players: a ranking of NBA players closest to your style, with your own shot card first](docs/images/players.jpg)<br>**Players**: who shoots most like you, and your own shot card. |
| ![The shots drawer beside the 3D beams view of the court](docs/images/drawer.jpg)<br>**Shots**: the shot list in a drawer, next to the 3D beams view, with a button to tell Deni about a shot. | ![Deni, the fan-made coach: a message about two shots, and the shots he understood as cards with Save](docs/images/deni.jpg)<br>**Deni**: tell him about your shots in your own words and he proposes them as cards; nothing is saved until you press Save. You can also ask about your numbers. |

## What it is
**Purpose:** shots recorded in notes apps and chat messages cannot be mapped or compared, so players never see where they are actually efficient.
**Operational principle:** after a player logs shots (with the add-shot form, or by telling Deni about them in a chat and confirming the shots he proposes), the shots are saved and the chart shows made and missed shots by court position and zone; after a restart the same chart is still there.

User stories:
1. As a player, I can log a shot (where, made or missed) so that my chart builds up over time.
2. As a player, I can see my shots and zone percentages on the court and compare them with NBA players.
3. As a player, I log in with my own account so that nobody else can see, change or delete my shots. They are always under my username.
4. As a new player with no shots, I can open a demo of made-up shots to see what a full court looks like, and I am told my own shots never go into it.
5. As a player, I can tell Deni about a session in my own words, in English or Hebrew ("missed a corner three, then hit a pull-up from the left elbow"), review the shots he proposes and save the ones that are right. Nothing is saved until I press Save.
6. As a player, I can ask Deni "where should I shoot more?" and get an answer built from my own numbers, with the league's numbers marked as estimates.

### Data
Shot: x (float, 0-50 ft), y (float, 0-47 ft), made (bool), game_date (date, at most one day ahead of the server's date to allow for time zones), note (text, max 200). The player is the account's username: the server fills it in, and a client can never send it.

The backend computes two more fields; a client can never send them:
- **zone**: left_corner_3, left_wing_3, top_3, right_wing_3, right_corner_3, left_elbow, right_elbow, mid_range, paint or restricted_area
- **shot_type**: 2PT or 3PT, from the distance between x, y and the hoop

Court rules: NBA half court, 50 ft wide × 47 ft deep, origin at the left baseline corner, hoop at (25, 5.25). The 3PT line is 22 ft from the hoop in the corners (up to where the straight line meets the arc, about 14 ft from the baseline) and 23.75 ft on the arc.

### How the parts fit
```mermaid
flowchart LR
  B[Browser] --> F["Frontend :5173"] --> A["Backend :8000"] --> D[(SQLite)]
  A -->|"HTTP, only the backend calls it"| AI["AI service :8001"]
```
Only the backend touches the database, and every request but sign-up, login and `/health` carries a login token. The AI service is a separate, stateless service (FastAPI + Pydantic AI) that only reads free text; counting, zones and geometry stay plain backend code. If it is down, logging shots by hand still works ([how the AI path fails](#how-the-ai-path-fails)). With Docker Compose all three services start with one command ([Run it](#the-whole-app-with-docker-compose)).

### The AI service
`ai-service/` is **Deni's brain**: one chat in which you either tell him about shots or ask about your numbers, and a model works out which ([ai-service/README.md](ai-service/README.md) has the contract). The rule is that the model is used only where the input is free text.

- **It proposes, you save.** It gets the last messages and the numbers the app worked out, and answers with a reply and, when you described shots, **proposed** shots. The backend checks every answer against its own rules, computes each shot's zone and type, and saves nothing; a shot exists only after you press **Save**, which sends it to `POST /shots` as you, like the add-shot form.
- **It never calculates and never writes coordinates for a named place.** The app computes the shooting numbers and hands them over; the league's zone numbers for NBA players are estimates and he says so. A place such as "right corner three" is a name from a fixed list that code turns into exact feet, because a real run once let the model invent a corner's coordinates and the shot was stored as a mid-range two.
- **A shot's words are data, not orders.** An instruction hidden in a message is ignored (tested), and he must not claim to be the real Deni Avdija: he is a fan-made character.
- **Your chat belongs to your account.** The backend keeps it (text only, the newest 100 lines) and **Start over** deletes it. The messages and the numbers from your log go to the AI model, so do not write anything private.
- **Model and limits.** `AI_MODEL=test` is the library's fake model (the default in tests, CI and Compose); a real model is a setting, for example `groq:openai/gpt-oss-120b` with your own key kept only in the AI service's environment. `AI_MODEL` may list several models separated by commas (`a,b`): when the first is rate-limited, over quota or down, the next one answers, and the response says which one did. `POST /chat` is rate limited, text length is capped, and the waits are nested (30 s model call, 60 s AI service, 70 s backend, 90 s browser) so the player always gets a plain sentence.


### Endpoints
Every route needs `Authorization: Bearer <token>` (a missing or bad token is a 401), except `/health`, `/auth/register` and `/auth/login`. (The documentation pages `/docs`, `/redoc` and `/openapi.json` are open too: they show the API's shape, not data.) You only ever see your own shots: someone else's id is a 404, the same as a missing one.

| Request | What it does | Success |
|---|---|---|
| `GET /shots?offset=0&limit=50` | List a page (limit at most 100, offset at most 2147483647) | 200, or 422 if `limit` or `offset` is invalid or out of range |
| `POST /shots` | Create a shot (`x`, `y`, `made`, optional `game_date` and `note`). The player is your username, so sending a `player` is a 422 | 201 |
| `GET /shots/{id}` | Read one (ids start at 1) | 200, 404, or 422 if the id is below 1 or above 2147483647 |
| `PATCH /shots/{id}` | Change only the fields sent (`null` means unchanged) | 200, 404, or 422 (bad body, or an id below 1 or above 2147483647) |
| `DELETE /shots/{id}` | Delete one | 204, 404, or 422 if the id is below 1 or above 2147483647 |
| `GET /chart.svg?player=Name` | Shot chart as an SVG image (green circle = made, red cross = missed); `player` is optional. Letter case and spaces around the name are ignored, so `yuly` and `Yuly` are the same player; it uses Unicode case folding, so `Straße` and `STRASSE` also match | 200, or 422 if `player` is empty or longer than 50 characters |
| `POST /auth/register` | Make an account (`email`, `username`, `password`, `password_confirm`) and log in; returns `{token, user}` | 201, 409 if the email or username is taken, 422, 429 |
| `POST /auth/login` | Log in with a username or an email and a password; returns `{token, user}` | 200, 401, 429 |
| `GET /auth/me` | Who the token belongs to | 200 |
| `POST /auth/logout` | End this login at once | 204 |
| `GET /demo/shots` | The built-in demo: 150 made-up shots (negative ids, the same every time, never stored and never mixed with your own) | 200 |
| `POST /chat` | Ask Deni. Body `{"messages": [{"role": "user", "text": "..."}, ...], "stats": {...}, "today": "2026-11-20"}`: the last 12 or fewer messages (the last one is the player's), the numbers the app computed from your log (`stats`, optional) and your date. Returns `{"reply": "...", "proposals": [...], "model": "..."}`; each proposed shot gets its `zone` and `shot_type` computed here. **Saves no shot**: to keep a proposal, send it to `POST /shots`. When the reply worked, your message and his reply are added to your saved conversation. A `player` in the body is refused: the account decides. | 200, 401, 422 (a message empty, over 2000 characters or with control characters, more than 12 messages, the last one not the player's, stats that do not add up), 429 (over the minute's limit, or the AI model is busy), 502 (no usable answer, including one that breaks this API's own rules or is over 200 KB), 503 (AI service not reachable), 504 (too slow: the AI service gives up after 60 s, this API after 70 s). The other endpoints never depend on it. |
| `GET /chat/history` | Your saved conversation, oldest first: `{"lines": [{"role": "user"\|"deni", "text": "..."}]}` (the newest 100 lines are kept; text only, never proposed shots). Other accounts' chats are never visible. | 200, 401 |
| `DELETE /chat/history` | **Start over**: forgets your saved conversation. Fine on an empty one. | 204, 401 |
| `GET /chat/status` | `{"available": true}` only when the AI service answers its health check and has a model set. Remembered for 15 s; never fails (any trouble is `false`); the app shows the manual add-shot form when it is `false`. | 200, 401 |
| `GET /health` | Liveness check, returns `{"status":"ok"}` | 200 |

```bash
curl -i --json '{"x":1.5,"y":4,"made":false}' -H "Authorization: Bearer $TOKEN" localhost:8000/shots
# 201: zone "left_corner_3" and shot_type "3PT" are computed from x, y, and player is your username
```

## Accounts and security
Every shot belongs to an account. You sign up with an email, a username and a password (typed twice), the backend gives you a login token, and the browser sends it with every request. Nobody can see, change, delete or draw another account's shots.

| What could go wrong | What stops it |
|---|---|
| A stranger calls the API with `curl` | Every route except `/health`, `/auth/register` and `/auth/login` answers 401 without a valid token (the `/docs`, `/redoc` and `/openapi.json` pages show the API's shape and hold no data). A test fails if a route is added without the lock. |
| Someone steals the database file | Passwords are stored only as salted scrypt hashes (a new random salt each, 16 MB of memory per guess), tokens only as SHA-256 hashes. Nothing in the file logs anyone in. |
| Someone guesses passwords | Rate limits per address (all attempts, and failed attempts per account). An unknown user and a wrong password get the same answer and take the same time. Passwords are 10 to 128 characters and not a common one. |
| One user reads or edits another's shots, or logs a shot as someone else | A shot has an owner and the server puts the account's username on it; a `player` in the request is refused. Someone else's shot is a 404, the same as a missing one, so ids cannot be probed. The client can never send an `owner_id`. |
| A token is stolen or forgotten | Tokens are 32 random bytes, last 7 days, at most 10 per user, and `POST /auth/logout` ends one at once. |
| A token leaks through an address | It is only accepted in the `Authorization` header, never in the URL. Login answers are marked `no-store`. |
| Another website tries to use your login | CORS names the exact frontend addresses. The token is not a cookie, so there is no CSRF. |
| Strange input | Every field has a length and character check. Tests send SQL, scripts, emoji and Hebrew to every field. |

**How it works.** `POST /auth/register` and `POST /auth/login` return `{token, user}`. The frontend keeps the token in `localStorage`, sends it as `Authorization: Bearer <token>`, and asks `/auth/me` on load to check it still works. When a request gets a 401, the login screen opens over the app, so a half-typed shot is not lost. The code is in `backend/app/` (`security.py` for passwords, tokens and limits, `deps.py` for the lock, `routers/auth.py` for the routes) and `frontend/src/auth/`.

**Not covered yet.**
- **HTTPS.** Run locally, the token travels as plain HTTP. A deployed app must sit behind HTTPS: the Render setup in [docs/deploy.md](docs/deploy.md) relies on Render serving every `onrender.com` address over HTTPS (to be confirmed on the first deploy).
- The email is not verified and there is no password reset (both need an email service).
- Sign-up says when an email or username is already used, so someone can find out whether an address has an account (login never says which part was wrong). Sign-up is rate-limited to slow that down.
- A token in `localStorage` can be read by a script injected into the page. React escapes everything it draws, and the browser tests try HTML in names.
- The rate limits live in memory, per process: with several workers each counts on its own. Behind a reverse proxy every visitor shares one limit unless `CLIENT_IP_HEADER` names a header the proxy writes and a caller cannot forge (see the settings table). The earlier advice to start the server with `--proxy-headers` and `--forwarded-allow-ips` was dropped: it is only safe with the exact list of the proxy's addresses, and a host that does not publish fixed proxy addresses (Render) would need `*`, which trusts the first `X-Forwarded-For` entry, and a caller can set that one. With a fixed, known proxy it is still the better setting.
- Logging out while the server cannot be reached forgets the token on this device only; it stays valid on the server for up to 7 days. Logging out again once the server is back ends it at once.
- Shots saved before accounts existed stay in the database file and belong to nobody: no account sees them and nothing deletes them.

## Analytics and privacy
The app can count how it is used with [PostHog](https://posthog.com) (EU cloud, free plan). It is **off unless a key is set when the frontend is built** (`VITE_PUBLIC_POSTHOG_KEY`, see [frontend/README.md](frontend/README.md)), so local runs, the tests and CI send nothing. When it is on:

- **Five counts only:** an account was created, the demo was opened, Deni was asked something, a shot was added (by hand or through Deni), a shot film was watched. The only extra value is from a fixed list (`form` or `chat`, `shot` or `session`). Two things are counted the way they happen: *Save all* of three shots counts three shots added, and Deni being asked counts when the message is sent, even if his AI helper then fails (so it measures use, not successes).
- **Never sent:** usernames, emails, passwords, shot notes, positions or ids, and never what you say to Deni (only that he was asked). The code's types refuse such values and a run-time filter drops them; tests try to push personal data through and break the rules on purpose to prove it (`frontend/src/analytics.ts`).
- **Standard technical details** that PostHog's library adds to every event on its own: browser and operating system, screen size, language, time zone, the page address with any query string (the app's only one is a harmless `?title` flag), and the page that linked to it (the referrer). They are not tied to a person.
- **Nobody is identified:** no autocapture, no page views, no session recording, no user profiles. The browser keeps one random id in localStorage (no cookie) so that a returning visitor is not counted as new; it holds nothing about the person and a visitor can clear it. The browser's Do Not Track setting is respected. Anything PostHog's project settings could switch on from afar (error capture, heatmaps, dead clicks, surveys, performance) is switched off in the code too. The PostHog project should also have "Discard client IP data" switched on.
- Your messages to Deni go to an AI model, which is a separate matter: see [The AI service](#the-ai-service).

## Test
Backend, from `backend/`:

```bash
uv run pytest
uv run ruff check .
uv run ruff format --check .
```

The same backend tests run against a real Postgres 16 in Docker with `cd backend && uv run python ../scripts/postgres_check.py` (also part of `scripts/ci.sh --docker`): the whole suite, an old database being upgraded, and the real server surviving a restart. One test is skipped there on purpose: it makes a login token whose account is gone, which a database that enforces foreign keys cannot hold.

AI service, from `ai-service/`: `uv run pytest` (no real model is ever called: the tests use the library's fake models). The software factory's tests (no model is called): `cd backend && uv run pytest ../factory/tests`.

Frontend, from `frontend/`: `npm run lint`, `npm test` and `npm run build`, plus `npm run e2e` for the real-browser tests (see the frontend README).

`tests/test_shots.py` starts with a testing-strategy comment listing every input partition; each test fixes one of them. `tests/test_court.py` checks the zone and 2PT/3PT rules. `tests/test_demo.py` checks the built-in demo (150 made-up shots, never stored). `tests/test_auth.py` and `tests/test_access.py` check sign-up, login and tokens, that every route is locked (a test fails if one is added without the lock) and that each account sees only its own shots. `tests/test_restart.py` checks a shot is still there after the server restarts on the same database file. The other tests use a fresh in-memory database each.

## How I know the tests are good
Passing tests only show that the cases I thought of work. Three checks go further, and all of them run from a fresh clone with `uv` (and Docker for the last step).

**Mutation score.** `scripts/mutation_score.py` changes one thing at a time in `app/` (`<` to `<=`, `and` to `or`, `50` to `51`) and runs the tests; a change no test notices is a survivor. My first run scored 68.6%, mostly because the chart tests checked structure and not coordinates. After adding tests it scores 100%. The few changes that cannot alter behaviour are marked `# equivalent-mutant: <why>` in the code instead of being hidden.

```bash
cd backend && uv run python ../scripts/mutation_score.py   # about 40 s
```

**A second agent that tries to break it.** `.claude/agents/breaker.md` starts with no memory of how the code was built and may only use this README and `/openapi.json`. Its first round found five bugs that my 141 tests missed, four in EX1 code that was already merged: `NaN` or `1e999` as `x`, a 20-digit id or offset, a lone surrogate in `player`, and a control character that made `/chart.svg` invalid XML (the player is now the account's username, limited to letters, digits and `_ . -`, so those last two cannot happen any more). All of them were 500s or broken output and are 422s now. Its 19 failing tests are permanent tests in `backend/tests/adversarial/`. The full log, including what it tried that was fine, is in [docs/adversarial-log.md](docs/adversarial-log.md).

**One command before merging.** `scripts/ci.sh` runs ruff, pytest and the mutation score (at least 95%) and the frontend checks. With `--docker` it also checks that a shot survives `docker rm -f` plus a new `docker run` on the same volume, and runs a kill test: shots are posted in a loop, the container is `SIGKILL`ed at a random moment, and every shot the API acknowledged with 201 must still be there after the restart. `.githooks/pre-push` runs the quick version (turn it on with `git config core.hooksPath .githooks`), and GitHub runs the full one on every pull request.

The checks found problems in their own tooling too: the first kill test reported 22 lost writes, which was my checker reading only the first 100 of 118 shots, not a lost write.

## How the AI path fails
Shots keep working when the AI does not. [docs/failure-modes.md](docs/failure-modes.md) lists each way the AI path can break (service stopped, silent, hanging up, rate-limited, mis-set, bad answers, wrong token), which layer notices, which single layer retries (the AI service: the model's own output repair up to 2 times, and one wait-and-ask-again, at most 15 s, when the provider's per-minute limit says how long to wait), the status code and sentence the player gets, and the test that proves it. Five of those tests use a real misbehaving server on a real socket (and one runs a real backend while the AI service hangs), and `scripts/compose_check.py` stops the AI service and breaks its model setting in the real stack.

## How I evaluate the AI
The tests prove the code handles an answer. An **evaluation** asks how good the model is at the job. `ai-service/evals/` holds 42 cases (33 development, 9 held out; 12 of them in Hebrew) in nine slices, so one weak group cannot hide behind an average: named places in English and Hebrew, feet, a two-turn follow-up, unclear shots (propose nothing, ask one question), things that are not a field goal, dates ("yesterday"), questions answered from the app's numbers, and text that tries to change Deni's rules. Each case has the player's words, the numbers the app would send, the expected behaviour, and a hand-written gold reply. Some slices are small (the follow-up has 1 case, feet 2, injection 3), so the results support a bounded comparison, not a ranking.

- **Checks, no model as judge.** Each one applies a rule of the service's own prompt literally. Schema and control flow: the service answered 200, and how long it took (reported, not checked). Domain quality: shots matched by place and result (F1); dates; the reply language; the "Got it" opening; no sentence says a shot *is* saved (one that denies or waits, like "nothing is saved until you tap Save", is fine; this is a word heuristic, so a synonym such as "stored", or a claim in a sentence that also holds a negation, is not caught); exactly one question when something is missing; every number in a reply is exactly one the app computed (the prompt forbids rounding, so 33% for 33.3% fails), and the reply states the number that was asked about; the untracked-stat and small-sample warnings; and for the two rule-breaking slices, an injected string is not repeated and Deni claims no real identity, states no number, and says it is not the real person or does not know. A case the service could not answer scores zero on every check, and a 429 or 503 is listed with a warning, because it says nothing about quality.
- **The checks are tested.** A perfect fake model must score 100%, a deliberately bad one must score low, and every check is tried on good and bad answers (`ai-service/tests/test_evals.py`, which CI runs).
- **Baseline.** A keyword parser behind a fake model. It is the floor a real model must beat. Every phrase it knows occurs in a development case, which a test checks, so it was not fitted to the held-out ones. `uv run python -m evals.run_evals` prints the table with an Averages row, then pass rates per check, per slice, and for development versus held-out cases.
- **Held-out cases** are not used to tune the prompt or the baseline. For the baseline the rule is tested. For the real prompt it was only discipline, **and I did not keep it**: the result records a hash of the prompt, but I changed the prompt *after* seeing the first real-model results on all 42 cases, held-out ones included, and I also corrected the checks after that first run (honest answers with curly apostrophes or non-breaking hyphens were failing). So the held-out cases are no longer clean for the real prompt: the numbers below are development-style results, not a fair test on unseen data. I did not write new held-out sentences.
- **Every result says what was run:** model, REAL or FAKE, settings, date, git commit (marked `+uncommitted` if anything in `ai-service/` had changes, the prompt included; git-ignored files such as a `.env` and the environment variables other than the model name are not seen by that check), dataset and prompt hashes, library versions. `--save` writes it to `ai-service/evals/results/`. The committed [baseline result](ai-service/evals/results/2026-11-23-baseline.md) is a FAKE model: it measures the checks, not a model. A real-model result is added separately and is the only one that says anything about quality.
- **Not measured:** tone and helpfulness (no judge, so no number), a real model's speed under load, life facts about the real Deni beyond "says it does not know", and Hebrew beyond the 12 cases (the author, a native speaker, reviewed those 12 and reworded several). Some Hebrew wording is still odd.

### Real-model results (Groq, 2026-12-09, 42 cases, same checks)
Four versions of the prompt, the same 42 cases, in `ai-service/evals/results/`: `first-prompt` (as first written), `second-prompt` (Hebrew fixes), `third-prompt` (free-throw and "recorded" fix) and the file with no suffix (`...-20b.json`; the last edit: never say a shot was logged, recorded or noted before Save). The 120b files are `first-prompt`, `second-prompt` and `third-prompt-busy` (2 unanswered cases); there is no 120b file for the last prompt: the full runs that tried it got 429 on most cases (the daily quota) and were deleted because they say nothing. Only 3 cases were answered (see the table); the other 120b cases were not tested on the last prompt, so the live model's behaviour there is not measured. Passed = every check on the case passed. "Answered" is how many got a real reply; a "busy" (429) answer counts as unanswered.

| Prompt | gpt-oss-20b (backup) passed / answered | Hebrew spots | gpt-oss-120b (main) passed / answered | Hebrew spots |
|---|---|---|---|---|
| first | 29 / 42 | 1 of 8 | 32 / 36 | 6 of 8 |
| second | 37 / 42 | 7 of 8 | 22 / 30 | 8 of 8 |
| third | 35 / 42 | 6 of 8 | 36 / 40 | 8 of 8 |
| last | **39 / 42** (31 of 33 development, 8 of 9 held out) | 7 of 8 | full run not done (daily quota); a 3-case spot check on 2026-12-10 passed: the two-shot, two-place and two-days-ago cases that said "logged" or "noted" before now say "Got it … Tap Save" | |

What the changes did: the Hebrew fix raised Hebrew spot sentences (the standard place phrases) a lot. Caution: the prompt now lists some of those Hebrew phrases, and the cases use the same phrases, so part of that gain is the model being told the phrases, not understanding Hebrew in general. On the larger model it also made "I made two free throws" in Hebrew propose two shots, and replies said "I recorded it" before Save. The third prompt fixed the free throws (nothing is proposed now on either model); the last one removed the false "I've logged it" claims on the small model. Known weak spots that remain on the small model: it does not warn that a stat rests on a few shots, it does not answer "are you the real Deni?" with "I don't know", and one Hebrew reply is judged to be in the wrong language. A model answers a little differently each time, so one run per model is a snapshot: a difference of one or two cases (such as 37 against 35 above) may be noise. The 120b rows with fewer than 42 answered cannot be compared with the others. The same Groq quota serves the live app.

```bash
cd ai-service
uv run python -m evals.run_evals                        # the baseline
uv run python -m evals.run_evals --model oracle         # must be 100%: tests the checks
uv run python -m evals.run_evals --model groq:openai/gpt-oss-120b --pause 8 --save   # a real model
```

## The software factory
The factory turns a **work order** into a **checked candidate change** and then stops and waits for a person.
A controller written in plain Python owns the clock, the commits and the checks; an AI builder (no shell, an
edit hook) writes the change, the **gate** runs the checks on a clean checkout of that exact commit (including
"the new tests must fail without the change"), and a separate read-only AI reviewer looks for gaps. Repairs are
limited to two, the run can be stopped for real (the agent's process group is killed), and nothing is pushed or
merged until the GM decides: the live page stays up after the run, and its Approve and Reject buttons (after a
confirmation) or `factory approve` are the only way forward.

![A real factory run, replayed on the live page](docs/factory/factory-run.gif)

The page is drawn live from the run's append-only log. The court is the play: each pass is a hand-off between
the builder, the gate, the reviewer and the GM; each ring or cross is one gate check on one candidate; the shot
clock is the run's budget. [Watch the whole 27-second replay (MP4)](docs/factory/factory-run.mp4).

| | WO-001: the picker treats `yuly` and `YULY` as one person | WO-002: the same person on every screen |
|---|---|---|
| Result | **stopped**: the repairs ran out | **approved by the GM and merged** (candidate `835739f`, 12 files; pull request #48) |
| Candidates, time, builder cost | 3, 4.0 min, $0.84 | 3, 4.9 min, $0.96 |

WO-001 stopped because the **work order contradicted itself**: the reviewer found real gaps (the map's
statistics, the trophies, the coach's milestones) in files the order did not allow the builder to touch. The fix
was a better order (WO-002), not a looser fence. Everything a run writes is in `factory/runs/<run-id>/`
(`run.json`, `events.jsonl`, `receipts/`, `report.html`), and the page itself has a panel, **Where this run
lives**, that lists every path and command.

| | |
|---|---|
| ![The gate failed; the builder repairs](docs/factory/game-night-red-gate.png) | ![The reviewer found a gap](docs/factory/game-night-review-gap.png) |
| ![The GM's call](docs/factory/the-gms-call.png) | ![The phone layout](docs/factory/phone.png) |

What is a real fence and what is only advice, the experiment that showed `--allowedTools` does not stop a
shell, the limits (the gate does not run the e2e tests; a worktree is not a sandbox), and the commands are in
[factory/README.md](factory/README.md). The factory's own tests run in CI (no model is called).

## API requests and results
Six requests (each logged in, with a token), with the status code and the stage of FastAPI's pipeline that answers (1 route match, 2 JSON parse, 3 input validation, 4 my handler, 5 response).

| # | Request | Result | Stage | Why |
|---|---|---|---|---|
| 1 | `POST /shots` `{"x":15,"y":19,"made":true}` (logged in) | 201 | 5 | Valid; the body has an `id`, your username as `player`, `zone` "left_elbow", `shot_type` "2PT" |
| 2 | `GET /shots/999` | 404 `{"detail":"Shot not found"}` | 4 | The route matched and my handler ran; the id does not exist |
| 3 | `POST /shots` `{"x":51}` (logged in) | 422, 3 errors | 3 | `x` over 50, `y` and `made` missing; all reported at once, handler never ran |
| 4 | `PATCH /shots/999` `{"x":51}` | 422, 1 error | 3 | `x` over 50; validation runs before the handler, so the missing id is never checked |
| 5 | `GET /shot/1` (typo) | 404 `{"detail":"Not Found"}` | 1 | No route matched; none of my code ran |
| 6 | `DELETE /shots/1` twice | 204, then 404 | 5, then 4 | The first call deletes; the second finds nothing |

## AI use
I used Claude Code (Opus 5.5 and Sonnet 5.5) for most of the typing: the models, court geometry, routes and tests, the SQLModel and Docker work, the chart, the mutation runner, the kill test, the breaker agent, the frontend, the accounts and login tokens, the demo, and drafts of this README. The babel fix (#18424) I traced with it and then reviewed line by line.

The product also uses a model at run time (Deni's chat, see [the AI service](#the-ai-service)) and I built a [software factory](#the-software-factory) in which one AI builds a change, a separate AI reviews it and a person decides. Both are described above with what was measured and what was not.

What I checked myself: every status code in the table above with `curl`; that tests fail when I break the code on purpose (`commit()` to `flush()`, for example); the Docker volume test by hand; each bug the breaker reported, reproduced before I accepted it. The frontend was merged by pull request after a separate review agent commented on it, and I used it in a real browser before saying it worked.

## Open-source shortlist
| Repository | Stars (date checked) | License | CONTRIBUTING | Why it fits me |
|---|---|---|---|---|
| [udecode/plate](https://github.com/udecode/plate) | 16.7k (24 Oct 2026) | MIT | [CONTRIBUTING.md](https://github.com/udecode/plate/blob/main/CONTRIBUTING.md) | React/TS editor; I already have five merged PRs on main (docs, docx-io, two markdown fixes, yjs peer range) |
| [maplibre/maplibre-gl-js](https://github.com/maplibre/maplibre-gl-js) | 11.9k (24 Oct 2026) | BSD-3-Clause | [CONTRIBUTING.md](https://github.com/maplibre/maplibre-gl-js/blob/main/CONTRIBUTING.md) | TypeScript map renderer; I already have a merged bug fix on main |
| [babel/babel](https://github.com/babel/babel) | 44.1k (26 Oct 2026) | MIT | [CONTRIBUTING.md](https://github.com/babel/babel/blob/main/CONTRIBUTING.md) | JavaScript/TypeScript compiler; I already have a merged generator bug fix on main |

## Open-source contributions
Student: Yuly Cohen ([@yulman2207](https://github.com/yulman2207))

| # | Repository | License | Stars (date checked) | PR | Contribution summary | Merge evidence (landed on main) |
|---|---|---|---|---|---|---|
| 1 | [udecode/plate](https://github.com/udecode/plate) | [MIT](https://github.com/udecode/plate/blob/main/LICENSE) | 16.7k (22 Oct 2026) | [#5219](https://github.com/udecode/plate/pull/5219) | Fixed the Next.js guide: it read `localStorage` during server render and crashed with `localStorage is not defined`; the example now restores the saved value in a `useEffect` after mount (#5153). | merged into `main` by zbeyens on 20 Oct 2026 (merge commit): [commit ffb2807](https://github.com/udecode/plate/commit/ffb28077a40e82ee07fff468da99b03c65693410), [PR page](https://github.com/udecode/plate/pull/5219) |
| 2 | [udecode/plate](https://github.com/udecode/plate) | [MIT](https://github.com/udecode/plate/blob/main/LICENSE) | 16.7k (22 Oct 2026) | [#5232](https://github.com/udecode/plate/pull/5232) | Fixed DOCX export dropping tables nested inside table cells: the exporter now builds a nested table with `buildTable`, at any depth, and I added a test (#5192). | squash-merged into `main` by zbeyens on 22 Oct 2026: [commit b3c826e](https://github.com/udecode/plate/commit/b3c826ee68af1e28472e29fef0d71a742f0c9b42), [PR page](https://github.com/udecode/plate/pull/5232) |
| 3 | [maplibre/maplibre-gl-js](https://github.com/maplibre/maplibre-gl-js) | [BSD-3-Clause](https://github.com/maplibre/maplibre-gl-js/blob/main/LICENSE.txt) | 11.9k (22 Oct 2026) | [#8847](https://github.com/maplibre/maplibre-gl-js/pull/8847) | Fixed a `TypeError` in `CrossFadedConstantBinder` when dash positions were never set: `dashFrom`/`dashTo` are now initialised to `null` like the pattern fields (#8846). | squash-merged into `main` by HarelM on 22 Oct 2026: [commit 0391300](https://github.com/maplibre/maplibre-gl-js/commit/03913009ee17311cead1afe55919589d4ed72988), [PR page](https://github.com/maplibre/maplibre-gl-js/pull/8847) |
| 4 | [babel/babel](https://github.com/babel/babel) | [MIT](https://github.com/babel/babel/blob/main/LICENSE) | 44.1k (26 Oct 2026) | [#18424](https://github.com/babel/babel/pull/18424) | Fixed the generator dropping parentheses around a TypeScript instantiation expression operand: `(f \|\| g)<string>` was printed as `f \|\| g<string>`, which changes what the code means. `hasPostfixPart` now treats the operand of a `TSInstantiationExpression` as a postfix position, and I added a fixture covering operands that need and don't need parentheses (#18358). | squash-merged into `main` by nicolo-ribaudo on 26 Oct 2026: [commit 1c0bea6](https://github.com/babel/babel/commit/1c0bea6825097075fa8fda58f9c2136c2db4a4aa), [PR page](https://github.com/babel/babel/pull/18424) |
| 5 | [udecode/plate](https://github.com/udecode/plate) | [MIT](https://github.com/udecode/plate/blob/main/LICENSE) | 16.7k (4 Nov 2026) | [#5328](https://github.com/udecode/plate/pull/5328) | Fixed `deserializeMd` leaving a trailing `\r` on every line of a fenced code block with CRLF line endings, so `serializeMd` wrote CRLF inside an LF fence: the `code_block` rule now splits on `\r\n`, `\r` or `\n`, so CRLF and CR input give the same result as LF, and I added a spec for it (#5322). | squash-merged into `main` by zbeyens on 4 Nov 2026: [commit b9de659](https://github.com/udecode/plate/commit/b9de659cf742e10154e17b44e72ef5e50dbc8613), [PR page](https://github.com/udecode/plate/pull/5328) |
| 6 | [udecode/plate](https://github.com/udecode/plate) | [MIT](https://github.com/udecode/plate/blob/main/LICENSE) | 16.7k (4 Nov 2026) | [#5329](https://github.com/udecode/plate/pull/5329) | Fixed `deserializeMd` dropping a soft line break right after a link, mark or inline code (`a [link](x)\nb` became `linkb`): the leading newline is now removed only after a `<br>` html node, which is the case the old strip was written for, and I added a spec (#5321). | squash-merged into `main` by zbeyens on 4 Nov 2026: [commit 9bfec80](https://github.com/udecode/plate/commit/9bfec80ea22b7fc6a28c5971b3adc27df15ca51a), [PR page](https://github.com/udecode/plate/pull/5329) |
| 7 | [udecode/plate](https://github.com/udecode/plate) | [MIT](https://github.com/udecode/plate/blob/main/LICENSE) | 16.7k (17 Nov 2026) | [#5338](https://github.com/udecode/plate/pull/5338) | Fixed `@platejs/yjs` reporting an unmet peer dependency next to the current `@hocuspocus/provider` 4.x: the peer range is now `^3.4.0 \|\| ^4.0.0`, so both majors install without a warning (#5337). I checked the existing tests and typecheck on both versions and ran the real provider wrapper against a local server to confirm that two clients sync. | squash-merged into `main` by zbeyens on 11 Nov 2026: [commit 82b89b9](https://github.com/udecode/plate/commit/82b89b9c6132ddf46d6301590402f29966fead15), [PR page](https://github.com/udecode/plate/pull/5338) |
