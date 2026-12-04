import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { track } from './analytics'
import { ApiError, MAX_PAGES, PAGE_SIZE, chatAvailable, createShot, deleteShot, updateShot } from './api'
import type { Shot, ShotInput, User } from './api'
import NbaCompare from './NbaCompare'
import { PLAYERS } from './court/players'
import { typicalOf } from './court/nba'
import Logo from './Logo'
import { tabTarget } from './focusTrap'
import { deletedText } from './notices'
import PlayersPage from './PlayersPage'
import ShotForm from './ShotForm'
import { useChat } from './coach/useChat'
import ShotList from './ShotList'
import ShotMap from './ShotMap'
import { useShots } from './useShots'
import GameToasts from './GameToasts'
import TrophyDrawer from './TrophyDrawer'
import TitleScreen from './TitleScreen'
import { shouldShowTitle } from './game/titleSeen'
import { TROPHIES } from './game/achievements'
import { trophiesOf, xpOf } from './game/profile'
import ScoreBug, { MuteButton } from './ScoreBug'
import LogoutButton from './auth/LogoutButton'
import DemoBanner from './demo/DemoBanner'
import WakingNotice from './WakingNotice'
import { aiMayStillBeWaking, whenBackendReady } from './warmup'
import EmptyLog from './demo/EmptyLog'
import { DEMO_NAME, useDemoShots } from './demo/useDemoShots'
import { play, unlockAudio } from './game/audio'
import { useCelebrations } from './game/useCelebrations'
import { levelInfo } from './game/xp'
import Coach from './coach/Coach'
import { useCoach } from './coach/useCoach'
import { useCoachChatter } from './coach/useCoachChatter'
import { useCoachEvents } from './coach/useCoachEvents'

/** The drawer covers the page below this width (the layout breakpoint in index.css). */
const NARROW = '(max-width: 960px)'
// How often "is the AI helper there?" is asked again while it may still be waking up.
const AI_RECHECK_EVERY_MS = 5000

interface Notice {
  kind: 'ok' | 'error'
  text: string
}

interface AppProps {
  /** Who is logged in (null when it is not known yet), shown on the log out button. */
  user?: User | null
  onLogout?: () => void
  /** The title screen was already shown (by the login flow), so do not show it again. */
  skipTitle?: boolean
  /** Keep the court covered until this turns false: it then makes its entrance. */
  hold?: boolean
}

export default function App({ user = null, onLogout, skipTitle = false, hold = false }: AppProps = {}) {
  // Your own shots, and (only when the demo is on) the made-up ones. The demo never mixes with yours.
  const mine = useShots()
  const [demo, setDemo] = useState(false)
  const demoData = useDemoShots(demo)
  const shots = demo ? demoData.shots : mine.shots
  const truncated = demo ? false : mine.truncated
  const loading = demo ? demoData.loading : mine.loading
  const loadError = demo ? demoData.loadError : mine.loadError
  const refresh = demo ? demoData.retry : mine.refresh
  const [notice, setNotice] = useState<Notice | null>(null)
  const [tab, setTab] = useState<'log' | 'nba' | 'players'>('log')
  // The player the vs NBA tab compares you with; null means the league average.
  const [benchmarkId, setBenchmarkId] = useState<number | null>(null)
  // Face-offs already played this session, so they do not replay every time the vs NBA tab is opened.
  const [faceOffSeen, setFaceOffSeen] = useState<string[]>([])
  const markFaceOffSeen = useCallback((key: string) => setFaceOffSeen((seen) => (seen.includes(key) ? seen : [...seen, key])), [])
  // The side drawer with the shot list and the add form: closed by default, so the page is just the map.
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [drawerView, setDrawerView] = useState<'list' | 'add'>('list')
  // Is Deni's AI helper there? null = not asked yet (treated as there). When it is not, shots are added by hand.
  const [aiAvailable, setAiAvailable] = useState<boolean | null>(null)
  // While the page is young the AI service may still be waking up (it sleeps on the free host): a "no" is asked
  // again every few seconds for a while, so the add-by-hand form does not appear for an helper that is just coming up.
  const aiTimer = useRef<number | undefined>(undefined)
  // One question at a time: a newer one (from the coach opening, or a failed answer) replaces an older one, and so
  // does leaving the page, so no timer is left running and two chains never poll side by side.
  const aiAsk = useRef(0)
  const checkAi = useCallback(function ask() {
    window.clearTimeout(aiTimer.current)
    const mine = ++aiAsk.current
    void whenBackendReady()
      .then(chatAvailable)
      .then((available) => {
        if (mine !== aiAsk.current) return
        setAiAvailable(available)
        if (!available && aiMayStillBeWaking()) aiTimer.current = window.setTimeout(ask, AI_RECHECK_EVERY_MS)
      })
  }, [])
  useEffect(() => {
    // Plain holders, not DOM nodes: the cleanup must bump the very same ones (see useShots for the same pattern).
    const asks = aiAsk
    const timer = aiTimer
    checkAi()
    return () => {
      asks.current++
      window.clearTimeout(timer.current)
    }
  }, [checkAi])
  // The demo's shots cannot be added to: its drawer only ever shows the list.
  const toggleRef = useRef<HTMLButtonElement>(null)
  // The trophy wall: a second drawer, from its own button in the top bar. Only one drawer is open at a time.
  const [trophyOpen, setTrophyOpen] = useState(false)
  const trophyToggleRef = useRef<HTMLButtonElement>(null)
  const closeTrophies = useCallback(() => setTrophyOpen(false), [])
  const drawerRef = useRef<HTMLElement>(null)
  const appRef = useRef<HTMLDivElement>(null)
  const topbarRef = useRef<HTMLElement>(null)
  const [pickedId, setPickedId] = useState<number | null>(null)
  // Where to scroll after the next render: the target row or the map only exists once the
  // selection has been drawn (a row past the first 100, say), so scrolling cannot happen in the click.
  const [scrollTarget, setScrollTarget] = useState<{ id: string; block: ScrollLogicalPosition } | null>(null)
  // A deleted shot cannot stay selected.
  const selectedId = shots?.some((s) => s.id === pickedId) ? pickedId : null

  // After a write, show the backend's fresh data, not our guess of it.
  // One shot or a whole batch is saved: say so once, play one sound, and show the backend's fresh list once.
  async function afterSaved(saved: Shot[], via: 'form' | 'chat') {
    const last = saved.at(-1)
    if (!last) return
    for (let i = 0; i < saved.length; i++) track('shot_added', { via })
    const text = saved.length === 1 ? `Saved shot #${last.id}.` : `Saved ${saved.length} shots.`
    setNotice({ kind: 'ok', text })
    play(last.made ? 'swish' : 'rim')
    // Shots from the chat are saved to the account, so it is the account's list that is refreshed (not the demo's).
    await mine.refresh()
  }

  async function add(input: ShotInput) {
    await afterSaved([await createShot(input)], 'form')
    setDrawerView('list') // show the new row
  }

  // The by-hand form is only offered while Deni's AI helper is not available; if it comes back, the view moves on.
  const manualAdd = aiAvailable === false
  const view = demo || (drawerView === 'add' && !manualAdd) ? 'list' : drawerView

  async function save(id: number, input: ShotInput) {
    try {
      await updateShot(id, input)
    } catch (caught) {
      if (caught instanceof ApiError && caught.kind === 'not_found') {
        // The refresh removes this row, and its form with it, so say it here as well.
        setNotice({ kind: 'error', text: caught.message })
        await refresh()
      }
      throw caught // the form shows it and keeps the draft
    }
    setNotice({ kind: 'ok', text: `Updated shot #${id}.` })
    await refresh()
  }

  async function remove(id: number) {
    try {
      await deleteShot(id)
      setNotice({ kind: 'ok', text: deletedText(id) })
    } catch (caught) {
      const text = caught instanceof ApiError ? caught.message : 'Could not delete the shot.'
      setNotice({ kind: 'error', text })
    }
    await refresh()
  }

  // Browsers keep sound off until the visitor does something: the first click or key unlocks it.
  useEffect(() => {
    const unlock = () => {
      unlockAudio()
      window.removeEventListener('pointerdown', unlock)
      window.removeEventListener('keydown', unlock)
    }
    window.addEventListener('pointerdown', unlock)
    window.addEventListener('keydown', unlock)
    return () => {
      window.removeEventListener('pointerdown', unlock)
      window.removeEventListener('keydown', unlock)
    }
  }, [])

  // Escape closes the drawer if it is open, otherwise deselects. Only on the log tab: the other
  // tabs show neither. While the trophy drawer is open Escape belongs to it, so one press never
  // closes the drawer and also deselects a shot.
  useEffect(() => {
    if (tab !== 'log' || trophyOpen || (!drawerOpen && selectedId === null)) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      if (drawerOpen) setDrawerOpen(false)
      else setPickedId(null)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [selectedId, tab, drawerOpen, trophyOpen])

  // The toast sits just under the top bar, which is taller when its tabs wrap on a phone.
  useEffect(() => {
    const bar = topbarRef.current
    const app = appRef.current
    if (!bar || !app) return
    const sync = () => app.style.setProperty('--topbar-h', `${bar.offsetHeight}px`)
    sync()
    const observer = new ResizeObserver(sync)
    observer.observe(bar)
    return () => observer.disconnect()
  }, [])

  // Good news goes away by itself; errors stay until dismissed.
  useEffect(() => {
    if (notice?.kind !== 'ok') return
    const timer = window.setTimeout(() => setNotice(null), 6000)
    return () => window.clearTimeout(timer)
  }, [notice])

  // A drawer that covers the page (small screens) is a dialog; on desktop it stays a side panel
  // next to the usable map.
  const [narrow, setNarrow] = useState(() => window.matchMedia(NARROW).matches)
  useEffect(() => {
    const query = window.matchMedia(NARROW)
    const onChange = () => setNarrow(query.matches)
    query.addEventListener('change', onChange)
    return () => query.removeEventListener('change', onChange)
  }, [])

  // Focus moves into the drawer when it opens and back to the "Shots" button when it closes, unless it
  // closed because the trophy drawer took its place: then focus stays in the trophy drawer. (This effect
  // runs after the trophy drawer's own, so without the check it would pull focus out of it.)
  const wasOpen = useRef(false)
  useEffect(() => {
    if (drawerOpen) drawerRef.current?.querySelector<HTMLElement>('button')?.focus()
    else if (wasOpen.current && !trophyOpen) toggleRef.current?.focus()
    wasOpen.current = drawerOpen
  }, [drawerOpen, trophyOpen])

  // While the drawer covers the page, Tab stays inside it, wherever focus is (even on the body,
  // after a click on plain text or after the focused button went away). Only a focusable element
  // of the drawer counts as being in it; the drawer itself (focused by that click) does not.
  useEffect(() => {
    if (!narrow || !drawerOpen) return
    const onKey = (e: KeyboardEvent) => {
      const drawer = drawerRef.current
      if (e.key !== 'Tab' || !drawer) return
      const items = [...drawer.querySelectorAll<HTMLElement>('button, input, select, textarea, a[href]')].filter(
        (el) => !el.closest('[hidden]') && !(el as HTMLButtonElement).disabled,
      )
      const active = document.activeElement as HTMLElement | null
      const target = tabTarget(items, active, !!active && items.includes(active), e.shiftKey)
      if (target) {
        e.preventDefault()
        target.focus()
      }
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [narrow, drawerOpen])

  useEffect(() => {
    if (!scrollTarget) return
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    document
      .getElementById(scrollTarget.id)
      ?.scrollIntoView({ block: scrollTarget.block, behavior: reduced ? 'auto' : 'smooth' })
  }, [scrollTarget])

  // Clicked a shot on the map: highlight its row. Clicked "Show on map": highlight the shot.
  function pickFromMap(id: number | null) {
    // Clicking the selected shot again, empty space, or "Clear selection" deselects.
    if (id === null || id === selectedId) {
      setPickedId(null)
      return
    }
    setPickedId(id)
    // The row only exists on screen while the drawer is open.
    if (drawerOpen) setScrollTarget({ id: `shot-${id}`, block: 'nearest' })
  }
  function locate(id: number | null) {
    setPickedId(id)
    if (id === null) return
    setDrawerOpen(false) // the drawer would cover the map
    setScrollTarget({ id: 'map-title', block: 'start' })
  }

  // Whose shots everything shows: always the account's own (or the demo's). There is nothing to choose.
  const shooter = demo ? DEMO_NAME : (user?.username ?? '')
  const shooterShots = shots
  const barName = <span className="bug-name">{shooter || 'You'}</span>

  // The demo and the shot list are two different lists: switching drops what was selected in the other one.
  function setDemoOn(on: boolean) {
    if (on) track('demo_opened')
    setDemo(on)
    setPickedId(null)
    setDrawerOpen(false)
    setTrophyOpen(false)
    setDrawerView('list')
  }
  function startAdding() {
    setTrophyOpen(false)
    if (manualAdd) {
      // His AI helper is not there: the by-hand form is the way.
      setDrawerView('add')
      setDrawerOpen(true)
    } else {
      // Shots are added by telling Deni.
      setDrawerOpen(false)
      setCoachOpen(true)
    }
  }

  const benchPlayer = PLAYERS.find((p) => p.id === benchmarkId)
  const baseline = useMemo(
    () => (benchPlayer ? { name: benchPlayer.name, typical: typicalOf(benchPlayer) } : null),
    [benchPlayer],
  )

  // The drawer shows the same shots as the map: the chosen player's, or everyone's.
  const made = shooterShots?.filter((s) => s.made).length ?? 0
  const level = useMemo(() => levelInfo(xpOf(shooterShots ?? [])), [shooterShots])
  // Trophies and level-ups are for your own shots: the demo's made-up ones never set them off.
  const celebrations = useCelebrations(mine.shots, mine.truncated)
  const trophyList = useMemo(() => trophiesOf(shooterShots ?? []), [shooterShots])
  const trophyCount = trophyList.filter((t) => t.unlocked).length
  // The title screen: shown once per tab. The app is already loading behind it.
  const [title, setTitle] = useState(() => !skipTitle && shouldShowTitle())
  // True from the moment the player presses start, while the wipe is still running.
  const [started, setStarted] = useState(false)
  const covered = (title && !started) || hold
  const coach = useCoach()
  useCoachChatter({
    coach,
    ready: !covered && shots !== null,
    context: () => ({
      shots: shooterShots ?? [],
      shooter,
      now: new Date(),
      dates: (shooterShots ?? []).map((s) => s.game_date),
      xpToNext: level.span - level.into,
    }),
  })
  // The coach's big 3D view is open: the court behind it stops drawing, so only one 3D picture runs at a time.
  const [coachOpen, setCoachOpen] = useState(false)
  // Opening his view asks again, so a helper that came back (or went away) is noticed.
  useEffect(() => {
    if (coachOpen) checkAi()
  }, [coachOpen, checkAi])
  // Deni always talks about the account's own log, even while the demo is on: the demo's made-up shots and name
  // must never reach his saved conversation, his numbers or "Start over".
  const chat = useChat({
    shots: mine.shots ?? [],
    player: user?.username ?? '',
    say: coach.say,
    onCreate: createShot,
    onSaved: (saved) => afterSaved(saved, 'chat'),
    // An answer means it is there; a failure is checked against the backend's own view of it.
    onOutcome: (answered) => (answered ? setAiAvailable(true) : checkAi()),
  })
  useCoachEvents({
    coach,
    shots: mine.shots,
    truncated: mine.truncated,
    ready: !covered,
    tab,
    name: user?.username ?? '',
    shotCount: mine.shots?.length ?? 0,
    rank: level.title,
    toasts: celebrations.toasts,
  })
  const titleStats = useMemo(
    () =>
      shooterShots
        ? {
            name: shooter,
            level: level.level,
            rank: level.title,
            shots: shooterShots.length,
            trophies: trophyCount,
            trophyTotal: TROPHIES.length,
          }
        : null,
    [shooterShots, shooter, level, trophyCount],
  )

  return (
    <>
    {title && <TitleScreen stats={titleStats} onStart={() => setStarted(true)} onDone={() => setTitle(false)} />}
    <div className="app" ref={appRef} inert={title}>
      <header className="topbar" ref={topbarRef}>
        <button type="button" className="brand" onClick={() => setTab('log')} aria-label="Hoops Log, go to My log">
          <Logo />
          <span aria-hidden="true">HOOPS LOG</span>
        </button>
        <ScoreBug
          armed={!covered}
          partial={truncated}
          name={shooter}
          picker={barName}
          made={made}
          attempts={shooterShots?.length ?? 0}
          level={level}
          pop={celebrations.pop}
          trophyButtonRef={trophyToggleRef}
          trophies={{
            unlocked: trophyCount,
            total: trophyList.length,
            open: trophyOpen,
            onToggle: () => {
              setDrawerOpen(false)
              setTrophyOpen((open) => !open)
            },
          }}
        />
        {tab === 'log' && (
          <button
            type="button"
            ref={toggleRef}
            className="drawer-toggle"
            aria-expanded={drawerOpen}
            aria-controls="shots-drawer"
            onClick={() => {
              setTrophyOpen(false)
              setDrawerOpen((open) => !open)
            }}
          >
            Shots
            {shooterShots && <span className="drawer-count">{shooterShots.length}</span>}
          </button>
        )}
        <div className="bar-tools">
          <button
            type="button"
            className="demo-btn"
            aria-pressed={demo}
            title={demo ? 'Leave the demo and go back to your own shots' : 'See what a full court looks like, with made-up shots'}
            onClick={() => setDemoOn(!demo)}
          >
            DEMO
          </button>
          <MuteButton />
          {onLogout && <LogoutButton name={user?.username ?? null} onLogout={onLogout} />}
        </div>
        <nav className="tabs" aria-label="Pages">
          <button type="button" aria-current={tab === 'log' ? 'page' : undefined} onClick={() => setTab('log')}>
            My log
          </button>
          <button type="button" aria-current={tab === 'nba' ? 'page' : undefined} onClick={() => setTab('nba')}>
            vs NBA
          </button>
          <button type="button" aria-current={tab === 'players' ? 'page' : undefined} onClick={() => setTab('players')}>
            Players
          </button>
        </nav>
      </header>

      <WakingNotice />
      {demo && <DemoBanner onExit={() => setDemoOn(false)} />}

      {/* Outside the tab views, so a notice is seen (and its timer is not wasted) on every tab. */}
      <div role="status" aria-live="polite" className="notice-slot">
        {notice && (
          <p className={`notice ${notice.kind}`}>
            {notice.text}
            <button type="button" className="link" onClick={() => setNotice(null)}>
              Dismiss
            </button>
          </p>
        )}
      </div>

      <TrophyDrawer open={trophyOpen} onClose={closeTrophies} list={trophyList} shooter={shooter} partial={truncated} narrow={narrow} toggleRef={trophyToggleRef} />

      <GameToasts toasts={celebrations.toasts} onDismiss={celebrations.dismiss} />

      <main className={tab === 'log' ? 'page fit' : 'page'}>
        {tab === 'players' && (
          <PlayersPage
            shots={shooterShots}
            shooter={shooter}
            benchmarkId={benchmarkId}
            onCompare={(id) => {
              setBenchmarkId(id)
              setTab('nba')
            }}
          />
        )}
        {tab === 'nba' && (
          <NbaCompare shots={shooterShots} shooter={shooter} benchmarkId={benchmarkId} onBenchmark={setBenchmarkId}
            onBrowse={() => setTab('players')}
            faceOffSeen={faceOffSeen}
            onFaceOffSeen={markFaceOffSeen}
          />
        )}
        {/* Always mounted, only hidden, so the form, row edits and map filters survive a tab switch.
            The map's scene stops drawing while hidden and re-measures when shown again. */}
        <div className="log-view" hidden={tab !== 'log'}>
          <ShotMap
            shots={shots}
            empty={demo ? undefined : <EmptyLog onAdd={startAdding} onDemo={() => setDemoOn(true)} />}
            loadError={loadError}
            retrying={loading}
            onRetry={() => void refresh()}
            selectedId={selectedId}
            onSelect={pickFromMap}
            baseline={baseline}
            visible={tab === 'log'}
            suspended={covered}
            paused={coachOpen}
          />

          {drawerOpen && <div className="drawer-scrim" onClick={() => setDrawerOpen(false)} aria-hidden="true" />}
          {/* Always mounted (only hidden when closed), so a half-typed shot survives closing the drawer. */}
          <aside
            id="shots-drawer"
            ref={drawerRef}
            className={drawerOpen ? 'drawer open' : 'drawer'}
            role={narrow && drawerOpen ? 'dialog' : undefined}
            aria-modal={narrow && drawerOpen ? true : undefined}
            tabIndex={-1}
            aria-label="Shots"
            aria-busy={loading}
            inert={!drawerOpen}
          >
            <div className="drawer-head">
              <div className="chips" role="group" aria-label="Drawer view">
                <button type="button" className="chip" aria-pressed={view === 'list'} onClick={() => setDrawerView('list')}>
                  Shots{shooterShots ? ` (${shooterShots.length})` : ''}
                </button>
                {/* Shots are added by telling Deni. The form is only here when his AI helper is not available. */}
                {!demo && manualAdd && (
                  <button type="button" className="chip" aria-pressed={view === 'add'} onClick={() => setDrawerView('add')}>
                    Add a shot
                  </button>
                )}
              </div>
              <button type="button" className="drawer-close" onClick={() => setDrawerOpen(false)}>
                <span aria-hidden="true">✕</span>
                <span className="sr-only">Close the shot list</span>
              </button>
            </div>

            <div className="drawer-body">
              <section hidden={view !== 'add'} aria-labelledby="add-title">
                <h2 id="add-title">Add a shot</h2>
                <p className="add-note">Only you will see this shot. It never goes into the demo.</p>
                <p className="shot-hint">Deni's AI helper is not available right now, so add the shot by hand.</p>
                <ShotForm submitLabel="Add shot" onSubmit={add} />
              </section>

              <section hidden={view !== 'list'} aria-labelledby="list-title">
                <div className="list-head">
                  <h2 id="list-title">Shots</h2>
                  {shooterShots && shooterShots.length > 0 && (
                    <span className="count">
                      {made} made of {shooterShots.length}
                    </span>
                  )}
                  {!manualAdd && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        setDrawerOpen(false)
                        setCoachOpen(true)
                      }}
                    >
                      Tell Deni about a shot
                    </button>
                  )}
                </div>

                {truncated && (
                  <p className="state error">
                    Showing the first {MAX_PAGES * PAGE_SIZE} shots only; there are more.
                  </p>
                )}

                {loadError && (
                  <div className="state error" role="alert">
                    <p>{loadError}</p>
                    <button type="button" className="btn" onClick={() => void refresh()} disabled={loading}>
                      {loading ? 'Trying…' : 'Try again'}
                    </button>
                  </div>
                )}

                {!shots && loading && <p className="state">Loading shots…</p>}

                {shooterShots && shooterShots.length === 0 && !loadError && (
                  <p className="state">
                    {manualAdd
                      ? 'No shots yet. Open "Add a shot" to log your first one, or try the demo to see a full court.'
                      : 'No shots yet. Tell Deni about your first shot, or try the demo to see a full court.'}
                  </p>
                )}

                {shooterShots && shooterShots.length > 0 && (
                  <ShotList
                    // Another player starts the list again at its first page, without remounting the rows.
                    resetKey={shooter}
                    shots={shooterShots}
                    selectedId={selectedId}
                    onLocate={locate}
                    onSave={save}
                    onDelete={remove}
                    readOnly={demo}
                  />
                )}
              </section>
            </div>
          </aside>
        </div>
      </main>
      <Coach coach={coach} chat={chat} aiAvailable={aiAvailable} open={coachOpen} onOpenChange={setCoachOpen} />
    </div>
    </>
  )
}
