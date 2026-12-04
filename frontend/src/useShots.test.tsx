// @vitest-environment jsdom
import { act, renderHook, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

const listShots = vi.fn(async () => ({ shots: [], truncated: false }))
vi.mock('./api', async (importOriginal) => ({ ...(await importOriginal<typeof import('./api')>()), listShots: () => listShots() }))

let wake: () => void = () => undefined
vi.mock('./warmup', () => ({
  whenBackendReady: () => new Promise<void>((resolve) => (wake = resolve)),
}))

const { useShots } = await import('./useShots')

describe('useShots on a sleeping server', () => {
  it('does not ask for the shots until the backend is awake, and shows loading meanwhile', async () => {
    const { result } = renderHook(() => useShots())
    await act(() => Promise.resolve())
    expect(listShots).not.toHaveBeenCalled() // asking a sleeping server only times out
    expect(result.current.loading).toBe(true)
    expect(result.current.shots).toBeNull()
    expect(result.current.loadError).toBeNull()
    act(() => wake())
    await waitFor(() => expect(result.current.shots).toEqual([]))
    expect(listShots).toHaveBeenCalledTimes(1)
    expect(result.current.loading).toBe(false)
  })
})
