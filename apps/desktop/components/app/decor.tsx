import { cx } from '@/utils/cx'

/**
 * Decorative line art for the overview hero: concentric squares rotated a few
 * degrees apart, so the stack reads as a single folded shape. Purely
 * presentational — it carries no data and is hidden from assistive tech.
 */
export function HeroArt({ className }: { className?: string }) {
  const rotations = Array.from({ length: 18 }, (_, index) => index * 5)

  return (
    <svg viewBox="0 0 400 400" fill="none" aria-hidden className={cx('pointer-events-none', className)}>
      <defs>
        <linearGradient id="noir-hero-art" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" style={{ stopColor: 'var(--noir-violet)' }} />
          <stop offset="100%" style={{ stopColor: 'var(--noir-gauge-from)' }} />
        </linearGradient>
      </defs>
      <g strokeWidth="1" style={{ stroke: 'url(#noir-hero-art)' }}>
        {rotations.map((angle) => (
          <rect key={angle} x="90" y="90" width="220" height="220" transform={`rotate(${angle} 200 200)`} />
        ))}
      </g>
    </svg>
  )
}
