import { useWakeState } from './warmup'

/** Shown while the free servers are waking up, so a slow first minute is explained instead of looking broken. */
export default function WakingNotice({ className = '' }: { className?: string }) {
  if (useWakeState() !== 'waking') return null
  return (
    <p className={`waking-notice ${className}`.trim()} role="status">
      Waking up the servers… the first visit after a quiet spell can take up to a minute. Nothing is lost.
    </p>
  )
}
