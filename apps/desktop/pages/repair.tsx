import { Card } from '@/components/app/card'
import { EngineStatus } from '@/components/app/engine-status'
import type { PageProps } from '@/components/app/nav'
import { RepairModal } from '@/components/app/repair-modal'
import { Hint } from '@/components/app/tips'
import { Chip } from '@/components/base/badges/chip'
import { Button } from '@/components/base/buttons/button'
import { useEngine } from '@/lib/engine'
import { localized, useI18n } from '@/lib/i18n'
import { issuesFromDiagnoses } from '@/lib/issues'
import type { Diagnosis, Issue } from '@/types/env'
import { RiChatAiLine, RiRefreshLine } from '@remixicon/react'
import { useState } from 'react'

/** 症状只做标签展示：原因和修法都在 playbook 里，页面不自己编。 */
function symptomLabel(diagnosis: Diagnosis, t: (text: string) => string) {
  switch (diagnosis.symptom) {
    case 'off-path':
      return t('不在 PATH')
    case 'shadowed':
      return t('被同名二进制遮住')
    case 'probe-failed':
      return t('探测失败')
  }
}

export function RepairPage({ onNavigate }: PageProps) {
  const { t, locale } = useI18n()
  const { state, refresh } = useEngine()
  const [repairing, setRepairing] = useState<Issue | null>(null)
  if (state.status !== 'ready') return <EngineStatus />

  const diagnoses = state.environment.diagnoses
  const issues = issuesFromDiagnoses(diagnoses)

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="max-w-2xl text-body-regular text-text-secondary">
          {t(
            '这里只处理诊断出来的环境问题：原因和修法来自人工审核的 playbook，命令由 planner 从 manifest 展开，执行前逐条确认。',
          )}
        </p>
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            size="small"
            leadingIcon={RiChatAiLine}
            onClick={() => onNavigate('rescue')}
          >
            {t('用 AI 救援描述问题')}
          </Button>
          <Button
            variant="secondary"
            size="small"
            leadingIcon={RiRefreshLine}
            onClick={refresh}
          >
            {t('重新扫描')}
          </Button>
        </div>
      </div>

      {diagnoses.length === 0 ? (
        <Card className="flex flex-col gap-3 p-6">
          <h2 className="text-title-3-semibold text-text-primary">
            {t('这次扫描没有发现问题')}
          </h2>
          <p className="text-body-regular text-text-secondary">
            {t(
              '阴影、PATH 缺失和探测失败都会出现在这里；没有 playbook 覆盖的症状不会编一个原因出来。',
            )}
          </p>
          <Hint>
            {t('PATH 缺失和阴影都能直接生成修复计划；探测失败只能按修法手动处理。')}
          </Hint>
        </Card>
      ) : (
        <ul className="grid grid-cols-1 items-start gap-4 xl:grid-cols-2">
          {diagnoses.map((diagnosis, index) => {
            const issue = issues[index]
            return (
              <li key={issue.id}>
                <Card className="flex flex-col gap-3 p-5">
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex min-w-0 flex-col gap-1">
                      <h2 className="text-title-3-semibold text-text-primary">
                        {localized(locale, diagnosis.title, diagnosis.titleEn)}
                      </h2>
                      <p className="text-caption-1-regular text-text-tertiary">
                        {diagnosis.name}
                      </p>
                    </div>
                    <Chip
                      color={diagnosis.symptom === 'probe-failed' ? 'rose' : 'yellow'}
                      variant="caption"
                    >
                      {symptomLabel(diagnosis, t)}
                    </Chip>
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
                      {t('原因')}
                    </span>
                    <p className="text-body-regular text-text-secondary">
                      {localized(locale, diagnosis.cause, diagnosis.causeEn)}
                    </p>
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
                      {t('修法')}
                    </span>
                    <p className="text-body-regular text-text-secondary">
                      {localized(locale, diagnosis.fix, diagnosis.fixEn)}
                    </p>
                  </div>

                  <div className="flex flex-col gap-1">
                    <span className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
                      {t('证据')}
                    </span>
                    <p className="font-mono text-caption-1-regular break-words whitespace-pre-wrap text-text-tertiary">
                      {issue.evidence}
                    </p>
                  </div>

                  {diagnosis.repair ? (
                    <Button
                      className="mt-1 self-start"
                      size="small"
                      variant="secondary"
                      onClick={() => setRepairing(issue)}
                    >
                      {t('生成修复计划')}
                    </Button>
                  ) : (
                    <p className="text-caption-1-regular text-text-tertiary">
                      {t('这条没有声明自动修复，按上面的修法手动处理。')}
                    </p>
                  )}
                </Card>
              </li>
            )
          })}
        </ul>
      )}

      {repairing ? (
        <RepairModal issue={repairing} onClose={() => setRepairing(null)} />
      ) : null}
    </div>
  )
}
