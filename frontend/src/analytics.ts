/**
 * Product analytics (PostHog), kept as small and as private as it can be.
 *
 * - OFF unless a key is set at build time (`VITE_PUBLIC_POSTHOG_KEY`): local runs, tests and CI send nothing.
 * - Only five named events, and the only extra values are from fixed lists below. Never a username, an email, a
 *   shot's note, what was said to Deni, a shot's position, or an id: the type of `track` refuses them, and
 *   `sanitize` drops anything else at run time, so a mistake in a caller cannot leak.
 * - No autocapture, no page views, no session recording, no feature flags, no user profiles: people are never
 *   identified. The browser keeps one random id in localStorage (no cookie); the browser's Do Not Track is respected.
 * - The library is loaded on the first event, so it costs nothing when analytics is off.
 * - It can never break the app: every failure is swallowed.
 */

/** What may be sent, and for each event the only extra values it may carry (a closed list per name). */
const ALLOWED = {
  signed_up: {},
  demo_opened: {},
  deni_asked: {},
  shot_added: { via: ['form', 'chat'] },
  shot_film_watched: { kind: ['shot', 'session'] },
} as const

type Allowed = typeof ALLOWED

export type AnalyticsEvent = keyof Allowed

/** The extra values of one event: exactly the names and values in the list above, nothing else. */
export type AnalyticsProps<E extends AnalyticsEvent> = { [K in keyof Allowed[E]]: Allowed[E][K] extends readonly (infer V)[] ? V : never }

/** Drop everything that is not on the allowed list for this event. Exported for the tests. */
export function sanitize(event: string, props: unknown): Record<string, string> | null {
  const rules = (ALLOWED as Record<string, Record<string, readonly string[]>>)[event]
  if (!rules) return null
  const out: Record<string, string> = {}
  if (props && typeof props === 'object') {
    for (const [name, values] of Object.entries(rules)) {
      const value = (props as Record<string, unknown>)[name]
      if (typeof value === 'string' && values.includes(value)) out[name] = value
    }
  }
  return out
}

interface Config {
  key: string
  host: string
}

/** Read on every call (not once at import), so a test can change it. */
function config(): Config | null {
  const key = (import.meta.env.VITE_PUBLIC_POSTHOG_KEY as string | undefined)?.trim()
  if (!key) return null
  const host = (import.meta.env.VITE_PUBLIC_POSTHOG_HOST as string | undefined)?.trim() || 'https://eu.i.posthog.com'
  return { key, host }
}

type Client = { capture: (event: string, props?: Record<string, string>) => void }
let loading: Promise<Client | null> | null = null

function load(settings: Config): Promise<Client | null> {
  loading ??= import('posthog-js')
    .then(({ default: posthog }) => {
      posthog.init(settings.key, {
        api_host: settings.host,
        autocapture: false,
        capture_pageview: false,
        disable_session_recording: true,
        advanced_disable_flags: true,
        person_profiles: 'never',
        respect_dnt: true,
        persistence: 'localStorage',
      })
      return posthog as Client
    })
    .catch(() => null)
  return loading
}

/** Count one thing that happened. Fire and forget: returns nothing and never throws. */
export function track<E extends AnalyticsEvent>(event: E, ...props: keyof Allowed[E] extends never ? [] : [AnalyticsProps<E>]): void {
  try {
    const settings = config()
    if (!settings) return
    const safe = sanitize(event, props[0])
    if (safe === null) return
    void load(settings).then((client) => {
      try {
        client?.capture(event, safe)
      } catch {
        /* analytics never breaks the app */
      }
    })
  } catch {
    /* analytics never breaks the app */
  }
}

/** For the tests: forget the loaded library. */
export function resetAnalyticsForTests(): void {
  loading = null
}
