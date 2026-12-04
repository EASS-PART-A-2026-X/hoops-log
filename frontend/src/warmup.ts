/**
 * Waking the free servers up.
 *
 * The backend (and the AI service behind it) run on a free host that puts them to sleep when nobody visits, and the
 * first request after that takes up to a minute. This module starts the wake-up the moment the page opens (a plain
 * GET /health), so it runs while the person is still on the title or login screen, and tells the rest of the app
 * whether it is still waking, so the screens can say so instead of showing an empty log or an error.
 *
 * - `checking`: asked, not answered yet (the first few seconds: nothing is shown).
 * - `waking`:   no answer after a few seconds: the screens say "waking up the servers".
 * - `ready`:    answered, or it failed at once (nothing is asleep, it is simply down: the normal errors then say so),
 *               or a whole minute passed (stop waiting, let the normal errors speak).
 *
 * The optional `VITE_AI_URL` is the AI service's own address: it is pinged too (a blind request, the answer is never
 * read), so Deni is awake by the time someone logs in.
 */
import { useSyncExternalStore } from 'react'
import { BACKEND_URL } from './api'

export type WakeState = 'checking' | 'waking' | 'ready'

/** After this long without an answer the screens say the servers are waking up. */
export const SLOW_AFTER_MS = 3000
/** The longest the app waits for the wake-up before it lets the normal errors speak. */
export const GIVE_UP_MS = 75_000
/** How long after the page opened a "no AI helper" answer is asked again (the AI service may still be waking). */
export const AI_RECHECK_WINDOW_MS = 90_000

let state: WakeState = 'checking'
let started: Promise<void> | null = null
let startedAt = 0
const listeners = new Set<() => void>()

function setState(next: WakeState) {
  if (state === next) return
  state = next
  listeners.forEach((listener) => listener())
}

/** How soon /health is asked again when the host's front door answers with a 5xx while the service boots. */
const RETRY_5XX_MS = 2000

let disabled = false

/** The unit tests have nothing asleep and no network: their setup file switches the wake-up off (this module's own tests on again). */
export function disableWarmup(off: boolean) {
  disabled = off
}

/** Wait, but wake up early when the signal aborts. */
function pause(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms)
    signal.addEventListener(
      'abort',
      () => {
        clearTimeout(timer)
        resolve()
      },
      { once: true },
    )
  })
}

/** Ask /health until the backend answers (any answer but a 5xx), it fails at once (it is down, not asleep) or time is up. */
async function probe(signal: AbortSignal): Promise<void> {
  while (!signal.aborted) {
    try {
      const response = await fetch(`${BACKEND_URL}/health`, { signal })
      if (response.status < 500) return
      // A 5xx is the host's front door answering while the service boots, not the backend: ask again shortly.
    } catch {
      return // refused at once, or this wait was given up: nothing more to wait for
    }
    await pause(RETRY_5XX_MS, signal)
  }
}

/** Start the wake-up (once). The promise resolves when the backend answered, or when waiting any longer is pointless. */
export function startWarmup(): Promise<void> {
  if (started) return started
  if (disabled) return Promise.resolve()
  startedAt = Date.now()
  const aiUrl = (import.meta.env.VITE_AI_URL as string | undefined)?.trim().replace(/\/+$/, '')
  if (aiUrl) void fetch(`${aiUrl}/health`, { mode: 'no-cors' }).catch(() => undefined)

  const controller = new AbortController()
  const slow = setTimeout(() => setState('waking'), SLOW_AFTER_MS)
  const giveUp = setTimeout(() => controller.abort(), GIVE_UP_MS)
  started = probe(controller.signal).finally(() => {
    clearTimeout(slow)
    clearTimeout(giveUp)
    setState('ready')
  })
  return started
}

/** Resolves when the backend is awake (or waiting is pointless). Starts the wake-up if nothing has yet. */
export function whenBackendReady(): Promise<void> {
  return startWarmup()
}

/** Is the AI helper's "not available" answer still believable? Not while the page is young: it may be waking. */
export function aiMayStillBeWaking(): boolean {
  return started !== null && Date.now() - startedAt < AI_RECHECK_WINDOW_MS
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** The wake-up state, for screens that say "waking up" while it is `waking`. */
export function useWakeState(): WakeState {
  return useSyncExternalStore(subscribe, () => state)
}

/** For tests only: forget everything. */
export function resetWarmupForTests() {
  state = 'checking'
  started = null
  startedAt = 0
  listeners.clear()
}
