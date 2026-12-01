import { useCallback, useEffect, useRef, useState } from 'react'
import { ApiError, SENT_TURNS, deleteChatHistory, getChatHistory, sendChat } from '../api'
import type { ChatTurn, Shot, ShotInput } from '../api'
import type { MapShot } from '../court/stats'
import { track } from '../analytics'
import { shooterKey } from '../shooter'
import { today } from '../today'
import { buildStats } from './chatStats'
import type { Line } from './lines'
import { isOpen, keyOf, markLookalikes } from './proposals'
import type { Card } from './proposals'

export interface ChatMessage {
  id: number
  role: 'user' | 'deni'
  text: string
  /** Not Deni: the app saying it could not reach the AI. Never sent to the AI as part of the conversation. */
  failed?: boolean
  /** A player's message that got no answer (it failed or was cancelled): not sent again as part of the conversation. */
  unanswered?: boolean
  /** The shots Deni proposed with this reply, for the player to Save or Discard. */
  cards?: Card[]
}

interface Options {
  /** The shots the app is showing, and whose they are (the logged-in account's name). */
  shots: MapShot[]
  player: string
  /** Makes Deni say a line (caption, face and voice). */
  say: (line: Line) => void
  /** Create one shot in the backend, nothing else. Rejects with an ApiError when refused. */
  onCreate: (input: ShotInput) => Promise<Shot>
  /** Called ONCE after one shot, or after a whole "Save all", with what was really saved (it refreshes the list). */
  onSaved: (saved: Shot[]) => Promise<void>
  /** Told after every try: did the AI answer? The app uses it to decide whether to offer the manual form. */
  onOutcome: (answered: boolean) => void
}

/**
 * The conversation with Deni. The backend keeps it for the logged-in account (text only, never the cards), so when
 * the chat is first needed the saved conversation is loaded, and "Start over" makes the backend forget it.
 * Every message goes to the backend with the last few before it and the numbers the app worked
 * out from the log; Deni's reply comes back with any shots the player described, as cards. Nothing is saved until
 * the player presses Save on a card.
 */
export function useChat({ shots, player, say, onCreate, onSaved, onOutcome }: Options) {
  const [chats, setChats] = useState<Record<string, ChatMessage[]>>({})
  const [thinking, setThinking] = useState(false)
  // The shots are saved for the logged-in account: the server uses the account's name, so there is nothing to type.
  const savingFor = player
  // Chats and saved-history requests are kept per PERSON (shooterKey), not per spelling: the spelling shown can
  // change (yuly / YULY) and the conversation must not seem to vanish.
  const chatKey = shooterKey(player)
  // The latest chats for the callbacks below, which run later (events, after awaits) and must not read old ones.
  const chatsRef = useRef(chats)
  useEffect(() => {
    chatsRef.current = chats
  })
  const nextId = useRef(1)
  // A ticket per question: one that was cancelled (or whose chat was cleared) is ignored when its answer arrives.
  const latest = useRef(0)
  const pending = useRef<AbortController | null>(null)
  // Shots saved from the cards, so a later reply that proposes the same shot can say so.
  const savedKeys = useRef<string[]>([])
  useEffect(() => () => pending.current?.abort(), [])

  // Whose saved conversation was already asked for, and how many times "Start over" was pressed (an answer that
  // arrives after one is old news and is dropped).
  const asked = useRef(new Set<string>())
  const startedOver = useRef(0)
  useEffect(() => {
    if (player === '' || asked.current.has(chatKey)) return
    asked.current.add(chatKey)
    const startedAt = startedOver.current
    getChatHistory()
      .then((lines) => {
        if (lines.length === 0 || startedAt !== startedOver.current) return
        // The saved lines come BEFORE anything said while they were loading.
        const earlier: ChatMessage[] = lines.map((line) => ({ id: nextId.current++, role: line.role, text: line.text }))
        setChats((all) => ({ ...all, [chatKey]: [...earlier, ...(all[chatKey] ?? [])] }))
      })
      .catch(() => {
        // No saved conversation to show (the backend may be down): start empty, and ask again next time.
        asked.current.delete(chatKey)
      })
  }, [player, chatKey])

  const messages = chats[chatKey] ?? []

  const append = useCallback((who: string, message: Omit<ChatMessage, 'id'>) => {
    const full = { ...message, id: nextId.current++ }
    const key = shooterKey(who)
    setChats((all) => ({ ...all, [key]: [...(all[key] ?? []), full] }))
    return full.id
  }, [])

  const askedFor = useRef<{ who: string; id: number } | null>(null)
  const patchMessage = useCallback((who: string, messageId: number, patch: Partial<ChatMessage>) => {
    const key = shooterKey(who)
    setChats((all) => ({ ...all, [key]: (all[key] ?? []).map((m) => (m.id === messageId ? { ...m, ...patch } : m)) }))
  }, [])

  /** Change one card from what it is NOW (not from a copy taken earlier, which Save all would make stale). */
  const patchCard = useCallback((who: string, messageId: number, index: number, patch: Partial<Card>) => {
    const key = shooterKey(who)
    setChats((all) => ({
      ...all,
      [key]: (all[key] ?? []).map((m) =>
        m.id === messageId ? { ...m, cards: m.cards?.map((old, i) => (i === index ? { ...old, ...patch } : old)) } : m,
      ),
    }))
  }, [])

  const send = useCallback(
    async (raw: string) => {
      const text = raw.trim()
      if (text === '' || pending.current !== null) return
      track('deni_asked') // only that he was asked: never what was said
      const who = player
      // What the AI is shown: the chat so far (not the app's own error notes) and the new message, at most SENT_TURNS.
      const history: ChatTurn[] = (chatsRef.current[shooterKey(who)] ?? [])
        .filter((m) => !m.failed && !m.unanswered)
        .map((m) => ({ role: m.role, text: m.text }))
      const turns = [...history, { role: 'user' as const, text }].slice(-SENT_TURNS)
      const askedId = append(who, { role: 'user', text })
      askedFor.current = { who, id: askedId }
      const ticket = ++latest.current
      const controller = new AbortController()
      pending.current = controller
      setThinking(true)
      try {
        const answer = await sendChat(turns, buildStats(shots, who), today(), controller.signal)
        if (ticket !== latest.current) return
        const marks = markLookalikes(savingFor, answer.proposals, savedKeys.current)
        const cards: Card[] = answer.proposals.map((shot, i) => ({ shot, status: 'pending', lookalike: marks[i] }))
        append(who, { role: 'deni', text: answer.reply, cards })
        say({ text: answer.reply, mood: answer.proposals.length > 0 ? 'happy' : 'idle' })
        onOutcome(true)
      } catch (caught) {
        if (ticket !== latest.current) return
        // The question got no answer: it must not be sent again as if it had, or two user turns would follow each other.
        patchMessage(who, askedId, { unanswered: true })
        append(who, {
          role: 'deni',
          failed: true,
          text: caught instanceof ApiError ? caught.message : 'Something went wrong. Try again.',
        })
        onOutcome(false)
      } finally {
        if (ticket === latest.current) {
          pending.current = null
          setThinking(false)
        }
      }
    },
    [append, onOutcome, patchMessage, player, savingFor, say, shots],
  )

  const cancel = useCallback(() => {
    if (pending.current !== null && askedFor.current) patchMessage(askedFor.current.who, askedFor.current.id, { unanswered: true })
    latest.current++
    pending.current?.abort()
    pending.current = null
    setThinking(false)
  }, [patchMessage])

  const reset = useCallback(() => {
    cancel()
    startedOver.current++
    setChats((all) => ({ ...all, [chatKey]: [] }))
    if (player !== '') {
      const who = player
      deleteChatHistory().catch(() => {
        // The page is empty but the backend still has the conversation: say so, instead of looking done.
        append(who, { role: 'deni', failed: true, text: 'I could not forget our earlier chat just now. It may come back when you reopen this. Try Start over again.' })
      })
    }
  }, [append, cancel, player, chatKey])

  /** Create one proposed shot; the card shows how it went. Returns the saved shot, or null when it failed. */
  const create = useCallback(
    async (messageId: number, index: number): Promise<Shot | null> => {
      const card = chatsRef.current[chatKey]?.find((m) => m.id === messageId)?.cards?.[index]
      if (!card || savingFor === '') return null
      const { shot } = card
      patchCard(player, messageId, index, { status: 'saving', message: undefined })
      try {
        const saved = await onCreate({ x: shot.x, y: shot.y, made: shot.made, game_date: shot.game_date, note: shot.note })
        savedKeys.current.push(keyOf(savingFor, shot))
        patchCard(player, messageId, index, { status: 'saved' })
        return saved
      } catch (caught) {
        const message = caught instanceof ApiError ? caught.message : 'Could not save this shot.'
        patchCard(player, messageId, index, { status: 'error', message })
        return null
      }
    },
    [onCreate, patchCard, player, chatKey, savingFor],
  )

  const save = useCallback(
    async (messageId: number, index: number) => {
      const saved = await create(messageId, index)
      if (saved) {
        await onSaved([saved])
      }
    },
    [create, onSaved],
  )

  const discard = useCallback(
    (messageId: number, index: number) => {
      patchCard(player, messageId, index, { status: 'discarded' })
    },
    [patchCard, player],
  )

  const saveAll = useCallback(
    async (messageId: number) => {
      const cards = chatsRef.current[chatKey]?.find((m) => m.id === messageId)?.cards ?? []
      // One at a time, in order, so the shot numbers follow the order of the chat; then ONE refresh and ONE notice.
      const todo = cards.flatMap((card, index) => (isOpen(card) ? [index] : []))
      const saved: Shot[] = []
      for (const index of todo) {
        const one = await create(messageId, index)
        if (one) saved.push(one)
      }
      if (saved.length > 0) {
        await onSaved(saved)
      }
    },
    [create, onSaved, chatKey],
  )

  return { messages, thinking, savingFor, send, cancel, reset, save, discard, saveAll }
}

export type ChatApi = ReturnType<typeof useChat>
