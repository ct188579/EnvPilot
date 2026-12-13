import { cx } from '@/utils/cx'
import type { ReactNode } from 'react'

const PATTERNS = {
  dots: 'noir-pattern-dots',
  'dots-blue': 'noir-pattern-dots-blue',
  lines: 'noir-pattern-lines',
} as const

export function Card({
  className,
  children,
  pattern,
}: {
  className?: string
  children: ReactNode
  pattern?: keyof typeof PATTERNS
}) {
  return (
    <div className={cx('noir-card', className)}>
      {pattern ? <span aria-hidden className={PATTERNS[pattern]} /> : null}
      {children}
    </div>
  )
}
