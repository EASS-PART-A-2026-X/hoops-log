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
| `AI_SERVICE_TOKEN` | backend **and** ai-service | **nothing to paste**: Render generates it once (`envVarGroups` in `render.yaml`) and both services read it. It stops strangers from calling the public AI service directly |
| `GROQ_API_KEY` | ai-service | your Groq key (a secret) |
| `FRONTEND_ORIGINS` | backend | the frontend's address once it exists, for example `https://hoops-log.onrender.com` |
| `AI_SERVICE_URL` | backend | the AI service's address once it exists, for example `https://hoops-log-ai.onrender.com` |
| `VITE_BACKEND_URL` | frontend (read at **build** time) | the backend's address, for example `https://hoops-log-backend.onrender.com` |
| `VITE_AI_URL` | frontend (read at **build** time, optional) | the AI service's address, for example `https://hoops-log-ai.onrender.com`. The page pings its `/health` once on load (the answer is never read) so Deni is awake by the time someone logs in. Not set = it is simply not woken early. Set it by hand in the Render dashboard like `VITE_BACKEND_URL` (the address may carry a suffix), then deploy the site again. The site sends no Content-Security-Policy, so nothing blocks this blind request. |
| `VITE_PUBLIC_POSTHOG_KEY` | frontend (build time) | the public PostHog project token (`phc_...`): not a secret |

Render may add a random suffix to a service name that is already taken: always copy the real address from the service's page.

## Steps

1. **Neon.** Create a project in an EU region, open **Connection details**, turn off "Connection pooling", and copy the connection string. Keep it for step 3.
2. **Render, first apply.** *New > Blueprint*, choose this repository. Render lists the three services and asks for the values marked `sync: false`. Give the ones you have (`DATABASE_URL`, `GROQ_API_KEY`, the PostHog token); for the three addresses that do not exist yet, type the placeholder `https://placeholder.invalid` (a name that can never be a real site). Apply. Do this only after the changes "backend on Postgres", "CLIENT_IP_HEADER" and "AI_REQUIRE_TOKEN" are merged: the first deploy needs all three.
3. **Fill in the real addresses.** When the three services exist, open each one's page, copy its address, and set `FRONTEND_ORIGINS` and `AI_SERVICE_URL` on the backend and `VITE_BACKEND_URL` on the frontend. Then use **Manual Deploy > Deploy latest commit** on all three (the frontend must be built again: its address is baked in).
4. **Check** (the first request after a sleep takes about a minute):
   - `https://<backend>/health` answers `{"status":"ok"}`.
   - Open the frontend, press START, sign up, add a shot (by hand if Deni's AI helper shows as offline, then ask Deni something).
   - In PostHog's Activity page the events `signed_up`, `shot_added`, `deni_asked` arrive.
   - **CORS** (only the frontend's address may call the backend): `curl -s -o /dev/null -D - -H "Origin: https://<frontend>" https://<backend>/shots` answers `401` with a header `access-control-allow-origin: https://<frontend>`; with `-H "Origin: https://evil.example"` that header is absent. The address must match exactly, with no trailing slash.
   - **The AI service is closed to strangers**: `curl -s -o /dev/null -w "%{http_code}" -X POST https://<ai>/chat -H "Content-Type: application/json" -d '{}'` answers `401`, not `200` or `422`.
   - **Visitors are told apart, and a forged header buys nothing** (the `CLIENT_IP_HEADER` check; needs two networks, for example your computer and your phone on mobile data). Sign up an account first, call it `<name>`. From the computer, run nine wrong logins in a row:
     `for i in $(seq 1 9); do curl -s -o /dev/null -w "%{http_code} " -X POST https://<backend>/auth/login -H 'Content-Type: application/json' -d '{"login":"<name>","password":"wrong wrong wrong"}'; done`
     Expected: `401` eight times, then `429` (the limit is 8 failures per visitor and account). Then run the same loop again with `-H 'CF-Connecting-IP: 5.6.7.8'` added to the curl: it must print `429` nine times (a forged header did not make you a new visitor). Finally, from the **other network**, send ONE wrong login for `<name>`: it must be `401`, not `429` (that visitor has a budget of their own).
     Reading it: forged call gives `401` -> the header is NOT overwritten, so anyone can fake it: set `CLIENT_IP_HEADER` to an empty value in `render.yaml`, redeploy and tell me. Other network gives `429` -> every visitor still looks like one address, so the header is not what the host writes: the same fix, and keep the raised limits. Both as expected -> delete the two raised limits (`LOGIN_ATTEMPTS`, `REGISTER_ATTEMPTS`) from `render.yaml`.
5. **Before a demo or a video**: wake the services a few minutes earlier, by opening the three `/health` addresses (and the site).

## What to know

- **Sleep.** A free web service sleeps after 15 minutes without traffic and needs about a minute to wake. Neon's database sleeps after 5 minutes and wakes in about a second. The backend waits for it (15 s limit) and checks its connections before use.
- **Limits.** Render: 750 free instance hours a month per workspace (about one always-on service; the two web services share them, so they cannot both be awake all month; the static site does not use them) and 5 GB of outbound traffic. Neon: 1 GB of data and 100 compute hours. Groq's free tier: a token limit per minute (the chat says when it is busy and waits once). PostHog: 1 million events a month.
- **Telling visitors apart.** Behind Render's proxy the backend would see every visitor as the same address, so one script could use up the login and sign-up limits for everybody. `CLIENT_IP_HEADER=cf-connecting-ip` makes the backend use the header Cloudflare (in front of Render) writes the visitor's address into and overwrites if a caller sends one; `X-Forwarded-For` is never used, because Render appends to it and a caller's own value stays first. That Render's Cloudflare really behaves this way comes from Render's own articles and community answers and is checked in step 4 above. The failed-login limit is per **account** either way, so a password guesser stops after 8 tries on one account.
- **The AI service is public.** Render's free web services can send but not receive private network traffic (Render's free-instance docs), so the backend calls the AI service by its public address. The token is the only lock: `AI_REQUIRE_TOKEN=true` makes the AI service refuse to start or answer without one. When the AI service is asleep, the backend's quick availability check (3 seconds) shows Deni's AI helper as offline for the first minute: open the AI service's `/health` first when you warm things up.
- **The site has no pages of its own.** It is one page (the tabs are state, not addresses), so no rewrite rule for deep links is needed.
- **HTTPS.** Render serves every `onrender.com` address over HTTPS and redirects plain HTTP (stated in Render's docs; look at the padlock in step 4). Login tokens therefore travel encrypted. Keep the sign-up warning in the README ("Not covered yet") in mind: the email is not verified.
- **Strangers can sign up.** Sign-up is open. The limits above, the chat limit (`AI_RATE_LIMIT`) and the text size limits are what protect the quotas.
- **Data.** Accounts, shots and saved chats live in Neon. Deleting the Neon project deletes everything. Start from a fresh database: old SQLite data is not moved.
- **Redeploy / roll back.** *Manual Deploy* on a service redeploys; its *Events* page offers *Rollback* to an earlier deploy. To stop everything: *Suspend* the three services.
- **Analytics.** `VITE_PUBLIC_POSTHOG_KEY` is baked into the site at build time. Leave it empty and nothing is sent. See the README, "Analytics and privacy". The PostHog project's *Discard client IP data* setting is still to be switched on.

## Confirmed on the first deploy, and what is still open

Confirmed on 2026-12-17 by using the live site: Render accepted `render.yaml`, the free Docker services pick up `PORT`, Neon's string works with the Postgres driver (the live backend stores and returns shots), the site and both APIs are served over HTTPS. **Still not verified:** which address the backend sees for a visitor (that Render's Cloudflare writes `cf-connecting-ip`), and the PostHog *Discard client IP data* setting. The paragraph below is the list as it was written before the deploy.

Not verified yet (they need the real accounts): that Render accepts every field of `render.yaml` (`sync: false`, the static site's `headers`, `dockerContext`), that Node 24 is used for the static build (`NODE_VERSION`), that the free Docker services pick up `PORT` (the images listen on it; tested locally with `PORT=10000`), that Neon's direct string works with the Postgres driver as it is (`sslmode=require`; the code is tested against a local Postgres 16, not against Neon), and which address the backend sees for a visitor.
