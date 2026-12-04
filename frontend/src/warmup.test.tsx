// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import WakingNotice from './WakingNotice'
import { AI_RECHECK_WINDOW_MS, GIVE_UP_MS, SLOW_AFTER_MS, aiMayStillBeWaking, disableWarmup, resetWarmupForTests, startWarmup, whenBackendReady } from './warmup'

const fetchMock = vi.fn<(url: string, init?: RequestInit) => Promise<Response>>()

/** A request that stays open until the test answers it (or the app aborts it). */
function pending() {
  let answer: (r: Response) => void = () => undefined
  fetchMock.mockImplementation(
    (_url, init) =>
      new Promise<Response>((resolve, reject) => {
        answer = resolve
        init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')))
      }),
  )
  return { answer: () => answer(new Response('{"status":"ok"}', { status: 200 })) }
}

function Probe() {
  return <WakingNotice />
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('fetch', fetchMock)
  fetchMock.mockReset()
  resetWarmupForTests()
  disableWarmup(false) // the setup file switches it off for every other test file
})
afterEach(() => {
  disableWarmup(true)
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe('waking the servers up', () => {
  it('switched off (as in every other test file), it asks nothing and nobody waits', async () => {
    disableWarmup(true)
    await startWarmup()
    await whenBackendReady()
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('a 5xx from the host\'s front door while the service boots is not "awake": it asks again until a real answer', async () => {
    fetchMock
      .mockResolvedValueOnce(new Response('boot', { status: 503 }))
      .mockResolvedValueOnce(new Response('boot', { status: 502 }))
      .mockResolvedValue(new Response('{"status":"ok"}', { status: 200 }))
    render(<Probe />)
    let released = false
    void startWarmup().then(() => (released = true))
    await act(() => vi.advanceTimersByTimeAsync(SLOW_AFTER_MS + 100))
    expect(released).toBe(false)
    expect(screen.getByRole('status')).toBeTruthy() // still waking
    await act(() => vi.advanceTimersByTimeAsync(2000))
    await act(() => vi.advanceTimersByTimeAsync(2000))
    expect(released).toBe(true)
    expect(fetchMock).toHaveBeenCalledTimes(3)
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('asks the backend\'s /health once, however often it is started', async () => {
    const { answer } = pending()
    void startWarmup()
    void startWarmup()
    void whenBackendReady()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(String(fetchMock.mock.calls[0]![0])).toMatch(/\/health$/)
    answer()
  })

  it('says nothing for the first seconds, then "waking up", then nothing again once it answers', async () => {
    const { answer } = pending()
    render(<Probe />)
    const ready = startWarmup()
    expect(screen.queryByRole('status')).toBeNull()
    await act(() => vi.advanceTimersByTimeAsync(SLOW_AFTER_MS - 100))
    expect(screen.queryByRole('status')).toBeNull() // a normal, quick answer never shows the notice
    await act(() => vi.advanceTimersByTimeAsync(200))
    expect(screen.getByRole('status').textContent).toMatch(/Waking up the servers/)
    answer()
    await act(() => ready)
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('callers waiting for the backend are released when it answers', async () => {
    const { answer } = pending()
    let released = false
    void startWarmup()
    void whenBackendReady().then(() => (released = true))
    await act(() => vi.advanceTimersByTimeAsync(20_000))
    expect(released).toBe(false)
    answer()
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(released).toBe(true)
  })

  it('gives up after a minute and lets the normal errors speak', async () => {
    pending() // never answered
    render(<Probe />)
    let released = false
    void startWarmup().then(() => (released = true))
    await act(() => vi.advanceTimersByTimeAsync(GIVE_UP_MS + 100))
    expect(released).toBe(true)
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('a backend that is simply down (fails at once) is not "waking": no notice, callers released', async () => {
    fetchMock.mockRejectedValue(new TypeError('Failed to fetch'))
    render(<Probe />)
    await act(() => startWarmup())
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('pings the AI service too when its address is set, without reading the answer', async () => {
    vi.stubEnv('VITE_AI_URL', 'https://ai.example.test/')
    pending()
    void startWarmup()
    const urls = fetchMock.mock.calls.map((c) => String(c[0]))
    expect(urls).toContain('https://ai.example.test/health')
    expect(fetchMock.mock.calls.find((c) => String(c[0]).startsWith('https://ai.example.test'))![1]).toMatchObject({ mode: 'no-cors' })
  })

  it('a "no AI helper" answer is only doubted while the page is young', async () => {
    expect(aiMayStillBeWaking()).toBe(false) // never started
    pending()
    void startWarmup()
    expect(aiMayStillBeWaking()).toBe(true)
    await vi.advanceTimersByTimeAsync(AI_RECHECK_WINDOW_MS + 100)
    expect(aiMayStillBeWaking()).toBe(false)
  })
})
