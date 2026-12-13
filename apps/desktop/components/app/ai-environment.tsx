import { Card } from '@/components/app/card'
import { Chip } from '@/components/base/badges/chip'
import type { ChipColor } from '@/components/base/badges/chip'
import { useI18n } from '@/lib/i18n'
import type { AiEnvironment, Evidence, ProbeState } from '@/types/env'

const STATE: Record<ProbeState, { label: string; color: ChipColor }> = {
  ready: { label: '可用', color: 'lime' },
  absent: { label: '未安装', color: 'gray' },
  error: { label: '探测失败', color: 'rose' },
}

function ProbeChip({ state }: { state: ProbeState }) {
  const { t } = useI18n()
  const { label, color } = STATE[state]
  return (
    <Chip color={color} variant="subtle">
      {t(label)}
    </Chip>
  )
}

function Field({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <span className="text-caption-1-regular text-text-tertiary">{label}</span>
      <span className="font-mono text-caption-1-regular break-words text-text-secondary">{value}</span>
    </div>
  )
}

function EvidenceList({ items }: { items: Evidence[] }) {
  const { t } = useI18n()
  return (
    <div className="flex flex-col gap-2">
      <span className="text-caption-1-semibold text-text-tertiary">{t('证据')}</span>
      {items.length === 0 ? (
        <p className="text-caption-1-regular text-text-tertiary">{t('没跑任何命令，没有证据。')}</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {items.map((item) => (
            <li key={item.source} className="noir-tile flex flex-col gap-1 rounded-xl px-3 py-2">
              <span className="font-mono text-caption-1-regular break-words text-text-secondary">
                {item.source}
              </span>
              <pre className="font-mono text-caption-1-regular break-words whitespace-pre-wrap text-text-tertiary">
                {item.excerpt}
              </pre>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

/** 加速能力只有装好 PyTorch 才探测得到，没装不猜。 */
function acceleration(value: boolean | null): string {
  if (value === null) return '未探测（没装 PyTorch）'
  return value ? '可用' : '不可用'
}

function PyTorchCard({ ai }: { ai: AiEnvironment }) {
  const { t } = useI18n()
  const { pytorch } = ai
  return (
    <Card className="flex flex-col gap-4 p-5">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-title-3-semibold text-text-primary">PyTorch</h3>
        <ProbeChip state={pytorch.state} />
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={t('版本')} value={pytorch.version ?? '—'} />
        <Field label={t('探测用的解释器')} value={ai.python ?? t('未找到 Python')} />
      </div>

      {pytorch.error ? (
        <p className="text-body-regular text-text-error-primary">{pytorch.error}</p>
      ) : null}

      <EvidenceList items={pytorch.evidence} />
    </Card>
  )
}

function OllamaCard({ ai }: { ai: AiEnvironment }) {
  const { t } = useI18n()
  const { ollama } = ai
  return (
    <Card className="flex flex-col gap-4 p-5">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-title-3-semibold text-text-primary">Ollama</h3>
        <ProbeChip state={ollama.state} />
        {ollama.path && !ollama.onPath ? (
          <Chip color="yellow" variant="subtle">
            {t('不在 PATH')}
          </Chip>
        ) : null}
      </div>

      <div className="grid gap-3 sm:grid-cols-3">
        <Field label={t('版本')} value={ollama.version ?? '—'} />
        <Field label={t('解析路径')} value={ollama.path ?? '—'} />
        <Field
          label={t('本机服务')}
          value={
            ollama.state === 'absent'
              ? '—'
              : ollama.daemon
                ? t('连得上')
                : t('连不上')
          }
        />
      </div>

      {ollama.state === 'ready' ? (
        ollama.models.length === 0 ? (
          <p className="text-body-regular text-text-secondary">
            {t('服务连得上，但本机还没有拉过模型。')}
          </p>
        ) : (
          <div className="flex flex-col gap-2">
            <span className="text-caption-1-regular text-text-tertiary">
              {t('本机模型（{count}）', { count: ollama.models.length })}
            </span>
            <div className="flex flex-wrap gap-1.5">
              {ollama.models.map((model) => (
                <Chip key={model} color="soft" variant="caption">
                  {model}
                </Chip>
              ))}
            </div>
          </div>
        )
      ) : null}

      {ollama.error ? (
        <p className="text-body-regular text-text-error-primary">{ollama.error}</p>
      ) : null}

      <EvidenceList items={ollama.evidence} />
    </Card>
  )
}

/** AI 开发环境：只展示真实探测结果，每条结论都带证据；没装就写未安装。 */
export function AiEnvironmentPanel({ ai }: { ai: AiEnvironment }) {
  const { t } = useI18n()
  return (
    <div className="flex flex-col gap-4">
      <Card className="flex flex-col gap-4 p-5">
        <h3 className="text-title-3-semibold text-text-primary">{t('GPU 加速')}</h3>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field label={t('硬件')} value={ai.gpu ?? t('探测不到')} />
          <Field label="CUDA" value={t(acceleration(ai.pytorch.cuda))} />
          <Field label={t('MPS（Apple 芯片）')} value={t(acceleration(ai.pytorch.mps))} />
        </div>
        <p className="text-caption-1-regular text-text-tertiary">
          {t('硬件来自')} <span className="font-mono">system_profiler</span>
          {t('；加速能力由 PyTorch 真调')}{' '}
          <span className="font-mono">torch.cuda.is_available()</span> {t('与')}{' '}
          <span className="font-mono">mps.is_available()</span>
          {t('得到，只有版本号不算。')}
        </p>
      </Card>

      <PyTorchCard ai={ai} />
      <OllamaCard ai={ai} />
    </div>
  )
}
