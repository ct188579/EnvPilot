import { Button } from '@/components/base/buttons/button'
import { inDesktopShell } from '@/lib/desktop'
import { localized, useI18n } from '@/lib/i18n'
import type { FailureExplanation, PlanView } from '@/types/env'
import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'

/**
 * 执行失败后的归因：模型只从人工审核过的 playbook 里选一条，
 * 修复计划仍由 planner 按当前快照生成，执行同样要逐条确认。
 */
export function FailureExplain({
  tool,
  step,
  reason,
  onUsePlan,
}: {
  tool: string
  /** 失败步骤的说明，交给模型做归因。 */
  step: string
  reason: string
  onUsePlan: (plan: PlanView) => void
}) {
  const { t, locale } = useI18n()
  const [busy, setBusy] = useState(false)
  const [explanation, setExplanation] = useState<FailureExplanation | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function explain() {
    if (busy) return
    if (!inDesktopShell()) {
      setError(t('当前页面不在桌面壳里运行，生成不了归因'))
      return
    }
    setBusy(true)
    setError(null)
    setExplanation(null)
    try {
      setExplanation(
        await invoke<FailureExplanation>('explain_failure', { input: { tool, step, reason } }),
      )
    } catch (cause) {
      setError(String(cause))
    } finally {
      setBusy(false)
    }
  }

  const detail = explanation?.detail ?? null
  const plan = explanation?.plan ?? null

  return (
    <div className="flex flex-col gap-2">
      <Button
        className="self-start"
        size="xs"
        variant="secondary"
        disabled={busy}
        onClick={() => void explain()}
      >
        {busy ? t('正在归因…') : t('让模型归因')}
      </Button>

      {error && <p className="text-body-regular text-text-error-primary">{error}</p>}

      {explanation &&
        (explanation.playbook === null ? (
          <p className="text-body-regular text-text-secondary">
            {explanation.reason
              ? t(
                  '模型没有从已审核的 playbook 里找到匹配：{reason}。这类长尾问题按日志人工处理。',
                  { reason: explanation.reason },
                )
              : t('模型没有从已审核的 playbook 里找到匹配。这类长尾问题按日志人工处理。')}
          </p>
        ) : (
          <div className="noir-tile flex flex-col gap-2 rounded-2xl p-3">
            <p className="text-body-medium text-text-primary">
              {explanation.reason
                ? t('模型选中 {playbook}：{reason}', {
                    playbook: explanation.playbook,
                    reason: explanation.reason,
                  })
                : t('模型选中 {playbook}', { playbook: explanation.playbook })}
            </p>
            {detail && (
              <>
                <p className="text-body-regular text-text-secondary">
                  {t('原因：{cause}', {
                    cause: localized(locale, detail.cause, detail.causeEn),
                  })}
                </p>
                <p className="text-body-regular text-text-secondary">
                  {t('修法：{fix}', {
                    fix: localized(locale, detail.fix, detail.fixEn),
                  })}
                </p>
              </>
            )}
            {detail?.repair ? (
              plan ? (
                <>
                  <p className="text-caption-1-regular text-text-tertiary">
                    {t('按当前快照能出 {count} 步修复计划，执行前会展示命令和影响范围。', {
                      count: plan.steps.length,
                    })}
                  </p>
                  <Button
                    className="self-start"
                    size="xs"
                    variant="secondary"
                    onClick={() => onUsePlan(plan)}
                  >
                    {t('用这个修复计划')}
                  </Button>
                </>
              ) : (
                <p className="text-caption-1-regular text-text-tertiary">
                  {t('现在出不了修复计划：{error}', { error: explanation.planError ?? '' })}
                </p>
              )
            ) : (
              <p className="text-caption-1-regular text-text-tertiary">
                {t('这条 playbook 没有声明可自动执行的修复，按上面的修法处理。')}
              </p>
            )}
          </div>
        ))}
    </div>
  )
}
