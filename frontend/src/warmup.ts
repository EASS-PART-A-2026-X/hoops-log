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

/** Start the wake-up (once). The promise resolves when the backend answered, or when waiting any longer is pointless. */
export function startWarmup(options: { force?: boolean } = {}): Promise<void> {
  if (started) return started
  // Tests have nothing asleep: nothing to wait for (a test of this module asks for the real thing with `force`).
  if (import.meta.env.MODE === 'test' && !options.force) return Promise.resolve()
  startedAt = Date.now()
  const aiUrl = (import.meta.env.VITE_AI_URL as string | undefined)?.trim().replace(/\/+$/, '')
  if (aiUrl) void fetch(`${aiUrl}/health`, { mode: 'no-cors' }).catch(() => undefined)

  const controller = new AbortController()
  const slow = setTimeout(() => setState('waking'), SLOW_AFTER_MS)
  const giveUp = setTimeout(() => controller.abort(), GIVE_UP_MS)
  started = fetch(`${BACKEND_URL}/health`, { signal: controller.signal })
    .then(() => undefined)
    .catch(() => undefined)
    .finally(() => {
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
