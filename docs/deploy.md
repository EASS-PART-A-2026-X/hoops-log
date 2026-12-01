# Deploying Hoops Log for free (Render + Neon + Groq + PostHog)

What exists after this guide: the app on a public address, three Render services, a Neon Postgres database, the real AI model (Groq), and usage counts in PostHog. Cost: nothing, and no card is needed anywhere (a service just stops when a free limit is used up, it is never billed). Everything below was checked against the providers' own pages on 2 Dec 2026 *except* the items under [To confirm on the first deploy](#to-confirm-on-the-first-deploy).

```
browser -> hoops-log (static site) -> hoops-log-backend -> Neon Postgres
                                            |
                                            +-> hoops-log-ai -> Groq (the model)
```

`render.yaml` in the repo root describes the three services. Secret values are **not** in it: Render asks for them when the Blueprint is first applied.

## The values you need

| Value | Used by | Where it comes from |
|---|---|---|
| `DATABASE_URL` | backend | Neon: the project's **direct** connection string (not "pooled"), `postgresql://user:password@host/db?sslmode=require`. It holds the password: treat it as a secret |
| `AI_SERVICE_TOKEN` | backend **and** ai-service (the same value in both) | any long random text: `openssl rand -hex 32`. It stops strangers from calling the public AI service directly |
| `GROQ_API_KEY` | ai-service | your Groq key (a secret) |
| `FRONTEND_ORIGINS` | backend | the frontend's address once it exists, for example `https://hoops-log.onrender.com` |
| `AI_SERVICE_URL` | backend | the AI service's address once it exists, for example `https://hoops-log-ai.onrender.com` |
| `VITE_BACKEND_URL` | frontend (read at **build** time) | the backend's address, for example `https://hoops-log-backend.onrender.com` |
| `VITE_PUBLIC_POSTHOG_KEY` | frontend (build time) | the public PostHog project token (`phc_...`): not a secret |

Render may add a random suffix to a service name that is already taken: always copy the real address from the service's page.

## Steps

1. **Neon.** Create a project in an EU region, open **Connection details**, turn off "Connection pooling", and copy the connection string. Keep it for step 3.
2. **Render, first apply.** *New > Blueprint*, choose this repository. Render lists the three services and asks for the values marked `sync: false`. Give the ones you have (`DATABASE_URL`, `AI_SERVICE_TOKEN`, `GROQ_API_KEY`, the PostHog token); for the three addresses that do not exist yet, type any placeholder such as `https://example.com`. Apply.
3. **Fill in the real addresses.** When the three services exist, open each one's page, copy its address, and set `FRONTEND_ORIGINS` and `AI_SERVICE_URL` on the backend and `VITE_BACKEND_URL` on the frontend. Then use **Manual Deploy > Deploy latest commit** on all three (the frontend must be built again: its address is baked in).
4. **Check** (the first request after a sleep takes about a minute):
   - `https://<backend>/health` answers `{"status":"ok"}`.
   - Open the frontend, press START, sign up, add a shot (by hand if Deni's AI helper shows as offline, then ask Deni something).
   - In PostHog's Activity page the events `signed_up`, `shot_added`, `deni_asked` arrive.
5. **Before a demo or a video**: wake the services a few minutes earlier, by opening the three `/health` addresses (and the site).

## What to know

- **Sleep.** A free web service sleeps after 15 minutes without traffic and needs about a minute to wake. Neon's database sleeps after 5 minutes and wakes in about a second. The backend waits for it (15 s limit) and checks its connections before use.
- **Limits.** Render: 750 free instance hours a month per workspace (about one always-on service; three services share them, so they cannot all be awake all month) and 5 GB of outbound traffic. Neon: 1 GB of data and 100 compute hours. Groq's free tier: a token limit per minute (the chat says when it is busy and waits once). PostHog: 1 million events a month.
- **One address for everybody.** Behind Render's proxy the backend sees every visitor as the same address, so `LOGIN_ATTEMPTS` and `REGISTER_ATTEMPTS` are shared by all visitors (raised in `render.yaml` to 120 and 30). The failed-login limit is per **account**, so a password guesser still stops after 8 tries on one account. Trusting the proxy's forwarded address would give a limit per visitor, but a wrong setting would let a visitor fake their address, so it is not enabled.
- **The AI service is public.** A free Render plan has no private network service, so the AI service has a public address. Without `AI_SERVICE_TOKEN` anyone could call it and spend the Groq quota: never leave the token empty.
- **Strangers can sign up.** Sign-up is open. The limits above, the chat limit (`AI_RATE_LIMIT`) and the text size limits are what protect the quotas.
- **Data.** Accounts, shots and saved chats live in Neon. Deleting the Neon project deletes everything. Start from a fresh database: old SQLite data is not moved.
- **Redeploy / roll back.** *Manual Deploy* on a service redeploys; its *Events* page offers *Rollback* to an earlier deploy. To stop everything: *Suspend* the three services.
- **Analytics.** `VITE_PUBLIC_POSTHOG_KEY` is baked into the site at build time. Leave it empty and nothing is sent. See the README, "Analytics and privacy". The PostHog project's *Discard client IP data* setting is still to be switched on.

## To confirm on the first deploy

Not verified yet (they need the real accounts): that Render accepts every field of `render.yaml` (`sync: false`, the static site's `headers`, `dockerContext`), that Node 24 is used for the static build (`NODE_VERSION`), that the free Docker services pick up `PORT` (the images listen on it; tested locally with `PORT=10000`), that Neon's direct string works with the Postgres driver as it is (`sslmode=require`; the code is tested against a local Postgres 16, not against Neon), and which address the backend sees for a visitor.
