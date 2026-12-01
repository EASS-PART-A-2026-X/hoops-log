// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApiError, deleteChatHistory, getChatHistory, sendChat } from './api'

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
const fetchMock = vi.fn()
vi.stubGlobal('fetch', fetchMock)
afterEach(() => fetchMock.mockReset())

describe('getChatHistory', () => {
  it('asks for the history of the logged-in account: no name goes in the address', async () => {
    fetchMock.mockResolvedValue(json({ lines: [] }))
    await getChatHistory()
    const url = String(fetchMock.mock.calls[0]![0])
    expect(url).toContain('/chat/history')
    expect(url).not.toContain('player')
  })

  it('returns the lines, oldest first as sent, and drops ones it cannot use', async () => {
    fetchMock.mockResolvedValue(
      json({ lines: [{ role: 'user', text: 'a' }, { role: 'robot', text: 'x' }, { role: 'deni', text: '' }, { role: 'deni', text: 7 }, null, { role: 'deni', text: 'b' }] }),
    )
    expect(await getChatHistory()).toEqual([
      { role: 'user', text: 'a' },
      { role: 'deni', text: 'b' },
    ])
  })

  it('refuses an answer that is not a list of lines', async () => {
    fetchMock.mockResolvedValue(json({ nothing: true }))
    await expect(getChatHistory()).rejects.toBeInstanceOf(ApiError)
  })

  it('fails like any other request when the backend says no', async () => {
    fetchMock.mockResolvedValue(json({ detail: 'x' }, 500))
    await expect(getChatHistory()).rejects.toBeInstanceOf(ApiError)
  })
})

describe('deleteChatHistory', () => {
  it('sends a DELETE for the logged-in account', async () => {
    fetchMock.mockResolvedValue(new Response(null, { status: 204 }))
    await deleteChatHistory()
    const [url, init] = fetchMock.mock.calls[0]!
    expect(String(url)).toContain('/chat/history')
    expect(String(url)).not.toContain('player')
    expect(init.method).toBe('DELETE')
  })
})

describe('sendChat', () => {
  const reply = { reply: 'hi', proposals: [], model: 'm' }
  it('never sends a player: the backend takes the account from the login', async () => {
    fetchMock.mockImplementation(async () => json(reply))
    await sendChat([{ role: 'user', text: 'x' }], null, '2026-11-22')
    expect(JSON.parse(fetchMock.mock.calls[0]![1].body)).not.toHaveProperty('player')
  })
})
