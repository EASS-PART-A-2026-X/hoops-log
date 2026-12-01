// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const init = vi.fn()
const capture = vi.fn()
const identify = vi.fn()
const alias = vi.fn()
vi.mock('posthog-js', () => ({ default: { init, capture, identify, alias } }))

const KEY = 'phc_test_key'

async function fresh() {
  vi.resetModules()
  const mod = await import('./analytics')
  mod.resetAnalyticsForTests()
  return mod
}
const flush = () => new Promise((resolve) => setTimeout(resolve, 0))

beforeEach(() => {
  init.mockReset()
  capture.mockReset()
  identify.mockReset()
  alias.mockReset()
})
afterEach(() => vi.unstubAllEnvs())

describe('off by default', () => {
  it('sends nothing and does not even load the library when there is no key', async () => {
    vi.stubEnv('VITE_PUBLIC_POSTHOG_KEY', '')
    const { track } = await fresh()
    track('signed_up')
    track('shot_added', { via: 'form' })
    await flush()
    expect(init).not.toHaveBeenCalled()
    expect(capture).not.toHaveBeenCalled()
  })

  it('a key made only of spaces counts as no key', async () => {
    vi.stubEnv('VITE_PUBLIC_POSTHOG_KEY', '   ')
    const { track } = await fresh()
    track('demo_opened')
    await flush()
    expect(init).not.toHaveBeenCalled()
  })
})

describe('with a key', () => {
  beforeEach(() => vi.stubEnv('VITE_PUBLIC_POSTHOG_KEY', KEY))

  it('starts the library once, with the private settings, and sends the named events', async () => {
    vi.stubEnv('VITE_PUBLIC_POSTHOG_HOST', 'https://eu.i.posthog.com')
    const { track } = await fresh()
    track('signed_up')
    track('demo_opened')
    track('deni_asked')
    await flush()
    expect(init).toHaveBeenCalledTimes(1)
    const [key, options] = init.mock.calls[0]!
    expect(key).toBe(KEY)
    expect(options).toMatchObject({
      api_host: 'https://eu.i.posthog.com',
      autocapture: false,
      capture_pageview: false,
      disable_session_recording: true,
      advanced_disable_flags: true,
      person_profiles: 'never',
      respect_dnt: true,
      persistence: 'localStorage',
      capture_exceptions: false,
      capture_dead_clicks: false,
      capture_heatmaps: false,
      enable_heatmaps: false,
      capture_performance: false,
      disable_surveys: true,
      disable_conversations: true,
    })
    expect(capture.mock.calls.map((c) => c[0])).toEqual(['signed_up', 'demo_opened', 'deni_asked'])
  })

  it('uses the EU host when none is given', async () => {
    vi.stubEnv('VITE_PUBLIC_POSTHOG_HOST', '')
    const { track } = await fresh()
    track('signed_up')
    await flush()
    expect(init.mock.calls[0]![1]).toMatchObject({ api_host: 'https://eu.i.posthog.com' })
  })

  it('the extra values are only the allowed ones', async () => {
    const { track } = await fresh()
    track('shot_added', { via: 'chat' })
    track('shot_film_watched', { kind: 'session' })
    await flush()
    expect(capture).toHaveBeenCalledWith('shot_added', { via: 'chat' })
    expect(capture).toHaveBeenCalledWith('shot_film_watched', { kind: 'session' })
  })

  it('never identifies anyone', async () => {
    const { track } = await fresh()
    track('signed_up')
    track('shot_added', { via: 'form' })
    await flush()
    expect(capture).toHaveBeenCalledTimes(2) // it did run
    expect(identify).not.toHaveBeenCalled()
    expect(alias).not.toHaveBeenCalled()
  })

  it('a failing library never breaks the app', async () => {
    capture.mockImplementation(() => {
      throw new Error('boom')
    })
    const { track } = await fresh()
    expect(() => track('signed_up')).not.toThrow()
    await flush()
  })

  it('a library that fails to load is tried again with the next event', async () => {
    const { track } = await fresh()
    init.mockImplementationOnce(() => {
      throw new Error('network blip while starting')
    })
    track('signed_up')
    await flush()
    expect(capture).not.toHaveBeenCalled()
    track('demo_opened')
    await flush()
    expect(init).toHaveBeenCalledTimes(2)
    expect(capture).toHaveBeenCalledWith('demo_opened', {})
  })

  it('a library that cannot start is silently skipped', async () => {
    init.mockImplementation(() => {
      throw new Error('blocked by an ad blocker')
    })
    const { track } = await fresh()
    expect(() => track('signed_up')).not.toThrow()
    await flush()
    expect(capture).not.toHaveBeenCalled()
  })
})

describe('nothing personal can leave, even when a caller makes a mistake', () => {
  beforeEach(() => vi.stubEnv('VITE_PUBLIC_POSTHOG_KEY', KEY))

  it('drops values that are not on the list, and names that are not on the list', async () => {
    const { track } = await fresh()
    const loose = track as unknown as (event: string, props?: unknown) => void
    loose('shot_added', { via: 'chat', username: 'yuly', email: 'yuly@example.com', note: 'my private note', x: 12.5, id: 7 })
    loose('deni_asked', { text: 'where am I best, I am Yuly', player: 'Yuly' })
    loose('signed_up', { email: 'a@b.c' })
    await flush()
    expect(capture).toHaveBeenCalledWith('shot_added', { via: 'chat' })
    expect(capture).toHaveBeenCalledWith('deni_asked', {})
    expect(capture).toHaveBeenCalledWith('signed_up', {})
    expect(JSON.stringify(capture.mock.calls)).not.toMatch(/yuly|example|private|where am I best/i)
  })

  it('a value that is on no list for that event is dropped, even if it is a string', async () => {
    const { track } = await fresh()
    const loose = track as unknown as (event: string, props?: unknown) => void
    loose('shot_added', { via: 'a typed username' })
    loose('shot_film_watched', { kind: 'Yuly' })
    await flush()
    expect(capture).toHaveBeenCalledWith('shot_added', {})
    expect(capture).toHaveBeenCalledWith('shot_film_watched', {})
  })

  it('an event with an unknown name is not sent at all', async () => {
    const { track } = await fresh()
    ;(track as unknown as (event: string) => void)('typed_a_note')
    await flush()
    expect(capture).not.toHaveBeenCalled()
  })

  it('sanitize works on junk input', async () => {
    const { sanitize } = await fresh()
    expect(sanitize('shot_added', null)).toEqual({})
    expect(sanitize('shot_added', 'via=chat')).toEqual({})
    expect(sanitize('shot_added', { via: 5 })).toEqual({})
    expect(sanitize('nope', { via: 'chat' })).toBeNull()
  })
})
