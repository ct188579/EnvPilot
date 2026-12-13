import { Chip } from '@/components/base/badges/chip'
import { StatusDot } from '@/components/base/badges/status-dot'
import type { ChipColor } from '@/components/base/badges/chip'
import { useI18n } from '@/lib/i18n'
import type { Health, RiskLevel } from '@/types/env'

const HEALTH: Record<Health, { label: string; color: ChipColor; dot: 'green' | 'yellow' | 'indigo' }> = {
  ok: { label: '正常', color: 'lime', dot: 'green' },
  warning: { label: '有隐患', color: 'yellow', dot: 'yellow' },
  error: { label: '故障', color: 'rose', dot: 'indigo' },
  absent: { label: '未安装', color: 'gray', dot: 'indigo' },
}

export function HealthChip({ health }: { health: Health }) {
  const { t } = useI18n()
  const { label, color } = HEALTH[health]
  return (
    <Chip color={color} variant="subtle">
      {t(label)}
    </Chip>
  )
}

export function HealthDot({ health }: { health: Health }) {
  return <StatusDot color={HEALTH[health].dot} />
}

const RISK: Record<RiskLevel, ChipColor> = {
  只读: 'gray',
  用户态写: 'blue',
  系统态写: 'yellow',
  破坏性: 'rose',
  不可逆: 'purple',
}

export function RiskChip({ risk }: { risk: RiskLevel }) {
  const { t } = useI18n()
  return (
    <Chip color={RISK[risk]} variant="subtle">
      {t(risk)}
    </Chip>
  )
}
