# Runbook: running Hoops Log

For whoever has to keep the deployed app working (the owner, a classmate, a grader), with no
need to ask the author. How it is built and deployed: [deploy.md](deploy.md). How the AI path
fails and why: [failure-modes.md](failure-modes.md). This page is what to *do*.

```
browser -> hoops-log (static site) -> hoops-log-backend -> Neon Postgres
                                            |
                                            +-> hoops-log-ai -> Groq (models)
```

| Part | Where | Address | Healthy answer |
|---|---|---|---|
| Frontend | Render static site `hoops-log` | `https://hoops-log.onrender.com` | the page loads |
| Backend | Render web service `hoops-log-backend` | `https://hoops-log-backend.onrender.com` | `GET /health` -> `{"status":"ok"}` |
| AI service | Render web service `hoops-log-ai` | `https://hoops-log-ai.onrender.com` | `GET /health` -> `{"status":"ok","model":"groq:...,groq:..."}` (a `null` model means `AI_MODEL` is not set) |
| Database | Neon Postgres (EU) | its own dashboard | logging in works. **The backend's `/health` does not touch the database**, so a green `/health` proves nothing about it |
| Model | Groq (free tier) | console.groq.com | the AI service answers |
| Analytics | PostHog (EU) | its own dashboard | events arrive; **not** needed for the app to work |

The addresses above are from the last deploy; Render may have added a suffix, so the service's
own page is the truth. Region: Frankfurt for everything.

## Is it healthy? (1 minute)

1. Open `https://hoops-log-backend.onrender.com/health` and `https://hoops-log-ai.onrender.com/health`.
   **The first request after a quiet spell takes 30-60 s** (free services sleep after 15 minutes). Wait.
2. Open the site, log in, check that the court shows shots and Deni answers one question.
3. After a deploy, the checks of [deploy.md](deploy.md) step 4 are the full acceptance test (CORS, the AI
   service closed to strangers, login limits). The login-limit check needs two networks and locks a
   throwaway account on purpose: run it after a deploy, **not** in an emergency.

## What a visitor sees, and what to do

| What they see | Usual cause | What to do |
|---|---|---|
| "Waking up the servers… up to a minute" | The free services were asleep. This is normal and the page waits for them | Nothing. The page waits at most about **75 seconds**; after that the notice goes and the normal errors below show. If they do, check the backend's `/health` and its page in Render (status, Events, Logs) |
| "Can't reach the server. Try again in a moment." | The backend is down, still waking, or the browser is offline | Open the backend `/health`. No answer: Render dashboard -> `hoops-log-backend` -> Events/Logs. The page keeps asking by itself **who is logged in** (every 3 s, growing to 15 s), so a returning visitor's name appears when the backend is back |
| Everything loads but login or the shots fail, while `/health` says ok | The database: Neon is asleep, over its quota, or `DATABASE_URL` is wrong. Render does **not** restart the backend for this (its health check only calls `/health`) | Check Neon's dashboard and `DATABASE_URL` (see Secrets); wait a few seconds if Neon was asleep |
| The court shows "Could not load the shots" | The backend answered with an error, or was unreachable | The shots list does **not** retry by itself: press `Try again` on the court (or reload). If the backend is up, read its logs; a database problem shows there |
| Deni "offline", or the add-by-hand form instead of "Tell Deni" | The AI service is asleep, down, or has no model | The page asks again every 5 s for 90 s after it opens (a waking service is noticed). Open the AI `/health`. `model: null` -> set `AI_MODEL` on `hoops-log-ai` and redeploy it. Down -> its Logs |
| Deni: "the free AI model has a usage limit… try again in a minute" | **Every** model of the chain is rate-limited (Groq's free tier counts per model) | Wait a minute. Frequent? See Groq's console for the limits; add another model to `AI_MODEL` (comma separated, evaluate it first) or use a paid key |
| Deni answers off-topic or badly | Prompt or model behavior | The prompt is in `ai-service/app/agent.py`. Change it only together with a run of the evals (`ai-service/evals`), and record the result |
| "Your login ended. Please log in again." | The token expired (7 days), or the account has more than 10 live logins (the oldest one ends), or the database was replaced. A logout only ends that one device's login | Log in again. Nothing is lost, unless the database was replaced |
| Login or sign-up: "Too many attempts" | The limiters, which live **in the backend's memory** (a restart or redeploy clears them): login: 8 wrong passwords per visitor and account, and 120 attempts per visitor, within 5 minutes; sign-up: 30 per hour per visitor (the values in `render.yaml`; the code's own defaults are 30 and 10). The message says how many seconds to wait. A whole classroom behind one address shares one visitor's budget | Wait; it is working as designed. A restart of the backend clears them, which is a last resort |
| The browser console shows a CORS error | **First** check the backend's `/health`: a sleeping or crashed backend also shows up in the browser as a CORS error. If it is up: `FRONTEND_ORIGINS` does not match the site's address exactly (no trailing slash, `https`; it may list several addresses separated by commas) | Fix the value, redeploy the **backend** |
| Blank page or old behavior after a deploy | The frontend build failed, or `VITE_*` values changed without a rebuild | Render -> `hoops-log` -> Events: read the build log. `VITE_*` values are baked in at **build** time: change, then *Clear build cache & deploy* |
| **Both** web services stopped in the middle of the month | The free plan's 750 instance hours a month (shared by the two web services) ran out | They come back next month, or upgrade one service. Do not ping the services around the clock: that is what uses the hours up |
| No PostHog events | The visitor blocks trackers or sends Do Not Track, or the key was not set at build | Not an outage. Check `VITE_PUBLIC_POSTHOG_KEY` in the frontend's build values |

## Deploying

Deploys are **by hand** on purpose (`autoDeploy: false` in `render.yaml`): Render -> the service ->
*Manual Deploy* -> *Deploy latest commit* (of the branch the service tracks: check in its Settings that it says `main`).

| What changed | Redeploy |
|---|---|
| Frontend code, or any `VITE_*` value | the **frontend** only (it is rebuilt; use *Clear build cache & deploy* after changing a `VITE_*` value) |
| Backend code, `FRONTEND_ORIGINS`, `AI_SERVICE_URL`, `DATABASE_URL`, the limits | the **backend** |
| AI service code, `AI_MODEL`, `GROQ_API_KEY` | the **AI service** |

Order when several changed: AI service, backend, frontend. Why: the backend needs the AI service's
address and token to be right, and the frontend is built with the backend's and AI service's
addresses baked in, so it goes last. Before deploying, `main` must have a green
`ci` and a green full `e2e` (Actions tab). After deploying, run the checks above. A service that was
asleep needs its first minute before `/health` answers.

**Roll back:** Render -> the service -> *Events* -> pick the earlier deploy -> *Rollback*. After a
rollback, run the health checks above. **A rollback restores the code, not the environment values**:
if a value was changed (for example `AI_MODEL`), change it back by hand too. There is no database
migration tool: at start the backend creates the tables that are **missing** and adds one known
column, `shot.owner_id`, to databases made before accounts existed (`backend/app/db.py`). Nothing
else is changed. So a release that adds a table rolls back cleanly, but a release that changes
any other existing table needs a **manual change in Neon**, and rolling it back needs the reverse.
Before any manual change, make a copy first (in Neon, create a branch of the database).

## Secrets and keys

Secrets live **only** in Render's environment (and Neon/Groq/PostHog dashboards), never in Git. A
private local copy of the values may exist on the owner's computer; treat it like a password file.

| Secret | Rotate by |
|---|---|
| `GROQ_API_KEY` | Create a new key in the Groq console, put it in `hoops-log-ai` -> Environment, redeploy the AI service, then delete the old key |
| `AI_SERVICE_TOKEN` | Render -> Environment Groups -> `hoops-log-shared`: change the value (Render generated it once; make a new one with `openssl rand -hex 32` if there is no regenerate button), then redeploy the **backend and the AI service** (both read it; check the service's Events that a deploy really ran, a saved value is not always a deploy). **Until both have been redeployed the chat is down** (the backend answers 502 for a token mismatch): do both right after each other. An empty token with `AI_REQUIRE_TOKEN=true` makes the AI service refuse to start, so Deni stays down until a value is set |
| `DATABASE_URL` | Reset the password in Neon, copy the new **direct** connection string into `hoops-log-backend`, redeploy the backend. **The site is down between the reset and the redeploy**, so do them together. Never leave the variable empty or missing: **without `DATABASE_URL` the backend silently uses a local SQLite file that is lost at every redeploy, and `/health` still says ok.** A URL of the wrong Neon project shows up as empty accounts and shots. After the change, log in with an existing account to prove it is the right database |
| PostHog key | It is public by design (it ships in the page); nothing to rotate |

If a key may have been seen by someone it should not have (pasted in chat, in a log, in a
screenshot), rotate it now; do not wait.

## Limits worth knowing

Render free: 750 instance hours a month per workspace (about one service awake all month), a service
sleeps after 15 minutes idle. Neon free: 1 GB, 100 compute hours, the database sleeps after about 5
minutes and wakes in about a second. Groq free: a token limit per minute **per model**. PostHog: 1
million events a month. The chat has its own limit (`AI_RATE_LIMIT`, 10 a minute for everybody
together). More in [deploy.md](deploy.md) ("What to know").

## Logs and what to look for

Render -> the service -> *Logs*. In the **AI service**: `AI model rate-limited; waiting` (a short
limit, waited out once), `every AI model of the chain failed: ...` (names what each model said),
`chat used N model calls, X input and Y output tokens` (what a request cost), `AI model busy or over quota`,
`AI model timed out`, `AI model setup problem` (a missing key or an unknown provider). In the **backend**:
request errors and database trouble, and the warning `CLIENT_IP_HEADER is set but ...: using the
connection's address` (visitors are then not told apart: see deploy.md step 4). Messages shown to players never carry keys or provider details;
the details are only in the logs.

## Data

Accounts, shots and saved chats are in Neon. Deleting the Neon project deletes everything. Check
Neon's own backup / restore window in its dashboard (not verified here); an export is not automated.
The shots of a test account are ordinary rows: there is no admin screen to delete accounts.

**If Neon's free quota is used up** (1 GB of data or the compute hours; not tested here): expect the
backend to answer with server errors and the court to say it could not load the shots. Look at
Neon's usage page; the quota comes back with the next month, or upgrade.

**If someone abuses the app** (sign-up is open): the quickest switches are lowering `REGISTER_ATTEMPTS`
on the backend and redeploying, or *Suspend* the backend in Render (that alone stops sign-up, login and shots; the AI service is only reached through the backend), then the AI service and the frontend if needed. There is no
admin screen and no way to ban one account.

## Known limits (honest list)

- A free service needs up to a minute to wake after a quiet spell: the page says so and waits, it
  cannot prevent it. Keeping both always awake would use up the monthly hours.
- Only the backup model (`gpt-oss-20b`) was run through the real-model evaluation; the main model
  (`gpt-oss-120b`) was not, because it costs too much. See the main README for the 20b results.
- A broken model setting still shows as "available" until a chat fails
  ([failure-modes.md](failure-modes.md), Known limits).
- Sign-up is open and emails are not verified; the limits above protect the quotas.

## Cutting a release

1. `main` has a green `ci` and a green full `e2e` at the commit to release.
2. Deploy the changed services (see above) and run the acceptance checks of [deploy.md](deploy.md) step 4.
3. Tag that commit (`vX.Y.Z`, or `vX.Y.Z-rc1` first), with release notes: what is in it, what is
   tested, the known limits above. Move a tag only deliberately; a moved tag is a forced update.
