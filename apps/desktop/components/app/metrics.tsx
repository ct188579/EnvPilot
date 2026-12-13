import { cx } from '@/utils/cx'
import { RiArrowRightSLine } from '@remixicon/react'
import { useId, type ReactNode } from 'react'
import { useI18n } from '@/lib/i18n'
import { Card } from './card'
import { Hint } from './tips'

export type MetricTone = 'ok' | 'warning' | 'error'

export const TONE_DOT: Record<MetricTone, string> = {
  ok: 'bg-status-lime-text',
  warning: 'bg-status-yellow-text',
  error: 'bg-status-rose-text',
}

/** A solid status dot with its label, the row every metric card leads with. */
export function StatusLine({
  tone,
  label,
  className,
}: {
  tone: MetricTone
  label: string
  className?: string
}) {
  return (
    <span className={cx('inline-flex items-center gap-2', className)}>
      <span aria-hidden className={cx('size-2 shrink-0 rounded-full', TONE_DOT[tone])} />
      <span className="whitespace-nowrap text-body-medium text-text-primary">{label}</span>
    </span>
  )
}

/** Ring gauge: the value as an arc over a faint track, with a bright head. */
export function RingGauge({
  value,
  max = 100,
  unit,
  size = 116,
  stroke = 10,
}: {
  value: number
  max?: number
  unit?: string
  size?: number
  stroke?: number
}) {
  const gradientId = useId().replace(/[^a-zA-Z0-9]/g, '')
  const center = size / 2
  const radius = (size - stroke) / 2
  const circumference = 2 * Math.PI * radius
  const ratio = Math.min(1, Math.max(0, value / max))
  const headAngle = ratio * 2 * Math.PI

  return (
    <div className="relative shrink-0" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden>
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" style={{ stopColor: 'var(--noir-gauge-from)' }} />
            <stop offset="100%" style={{ stopColor: 'var(--noir-gauge-to)' }} />
          </linearGradient>
        </defs>
        <circle
          cx={center}
          cy={center}
          r={radius}
          fill="none"
          strokeWidth={stroke}
          style={{ stroke: 'var(--noir-track)' }}
        />
        <circle
          cx={center}
          cy={center}
          r={radius}
          fill="none"
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={circumference}
          strokeDashoffset={circumference * (1 - ratio)}
          transform={`rotate(-90 ${center} ${center})`}
          style={{ stroke: `url(#${gradientId})` }}
        />
        <circle
          cx={center + radius * Math.sin(headAngle)}
          cy={center - radius * Math.cos(headAngle)}
          r={stroke / 2}
          style={{ fill: 'var(--noir-gauge-from)' }}
        />
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center gap-0.5">
        <span className="text-title-1-semibold text-text-primary tabular-nums">{value}</span>
        {unit ? <span className="text-caption-1-regular text-text-tertiary">{unit}</span> : null}
      </div>
    </div>
  )
}

/** A labelled level bar: label and reading above, the fill below. */
export function UtilBar({
  label,
  value,
  valueLabel,
}: {
  label: string
  value: number
  valueLabel?: string
}) {
  const percentage = Math.min(100, Math.max(0, value))

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between gap-3">
        <span className="text-body-regular text-text-tertiary">{label}</span>
        <span className="text-body-medium text-text-primary tabular-nums">
          {valueLabel ?? `${percentage}%`}
        </span>
      </div>
      <div className="h-1 w-full overflow-hidden rounded-full bg-background-tertiary-default">
        <span className="noir-bar-fill block h-full rounded-full" style={{ width: `${percentage}%` }} />
      </div>
    </div>
  )
}

/** A single series drawn as a line over a fading area. */
export function Sparkline({
  values,
  height = 96,
  className,
}: {
  values: number[]
  height?: number
  className?: string
}) {
  const gradientId = useId().replace(/[^a-zA-Z0-9]/g, '')
  const width = 320
  const min = Math.min(...values)
  const max = Math.max(...values)
  const span = max - min || 1
  const step = width / (values.length - 1)
  const points = values.map((value, index) => [
    index * step,
    height - 4 - ((value - min) / span) * (height - 8),
  ])
  const line = points
    .map(([x, y], index) => `${index === 0 ? 'M' : 'L'}${x.toFixed(1)} ${y.toFixed(1)}`)
    .join(' ')
  const area = `${line} L${width} ${height} L0 ${height} Z`

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      style={{ height }}
      aria-hidden
      className={cx('w-full', className)}
    >
      <defs>
        <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" style={{ stopColor: 'var(--noir-violet)', stopOpacity: 0.45 }} />
          <stop offset="100%" style={{ stopColor: 'var(--noir-violet)', stopOpacity: 0 }} />
        </linearGradient>
      </defs>
      <path d={area} style={{ fill: `url(#${gradientId})` }} />
      <path
        d={line}
        fill="none"
        strokeWidth={2}
        vectorEffect="non-scaling-stroke"
        style={{ stroke: 'var(--noir-violet)' }}
      />
    </svg>
  )
}

export interface MetricCardProps {
  title: string
  subtitle?: string
  status?: { tone: MetricTone; label: string }
  /** Replaces the chevron rail's default emptiness: a ring gauge or any figure. */
  gauge?: ReactNode
  utilization?: { label: string; value: number; valueLabel?: string }
  /** Shown only while the header's 新手提示 switch is on. */
  hint?: ReactNode
  onAction?: () => void
  className?: string
}

export function MetricCard({
  title,
  subtitle,
  status,
  gauge,
  utilization,
  hint,
  onAction,
  className,
}: MetricCardProps) {
  const { t } = useI18n()
  const rail = (
    <RiArrowRightSLine className="size-5 text-foreground-icon-secondary" aria-hidden />
  )

  return (
    <Card className={cx('flex items-stretch', className)}>
      <div className="flex min-w-0 flex-1 flex-col gap-4 p-5">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="flex min-w-[8rem] flex-1 flex-col gap-1">
            <h3 className="text-title-3-semibold text-text-primary">{title}</h3>
            {subtitle ? <p className="text-body-regular text-text-tertiary">{subtitle}</p> : null}
            {status ? <StatusLine className="mt-2" tone={status.tone} label={status.label} /> : null}
          </div>
          {gauge}
        </div>
        {hint ? <Hint>{hint}</Hint> : null}
        {utilization ? (
          <div className="mt-auto">
            <UtilBar {...utilization} />
          </div>
        ) : null}
      </div>
      {onAction ? (
        <button
          type="button"
          onClick={onAction}
          aria-label={t('查看 {title}', { title })}
          className="noir-rail flex w-11 shrink-0 items-center justify-center outline-none transition-colors hover:bg-background-secondary-hover focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-border-focus-ring"
        >
          {rail}
        </button>
      ) : null}
    </Card>
  )
}

/** A compact reading: label, value, and an optional status line. */
export function StatTile({
  label,
  value,
  status,
  className,
}: {
  label: string
  value: string
  status?: { tone: MetricTone; label: string }
  className?: string
}) {
  return (
    <Card className={cx('flex flex-col gap-2 p-4', className)}>
      <span className="text-body-regular text-text-tertiary">{label}</span>
      <span className="text-title-1-semibold text-text-primary tabular-nums">{value}</span>
      {status ? <StatusLine tone={status.tone} label={status.label} /> : null}
    </Card>
  )
}
