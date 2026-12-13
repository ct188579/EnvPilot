import { PlanPanel } from '@/components/app/plan-panel'
import { Modal, ModalBody, ModalHeader } from '@/components/base/modal/modal'
import { inDesktopShell } from '@/lib/desktop'
import { useEngine } from '@/lib/engine'
import { cancelExecution, useExecutionProgress } from '@/lib/execution'
import { useI18n } from '@/lib/i18n'
import type {
  ExecuteOutput,
  ExecutionView,
  Issue,
  PlanApproval,
  PlanView,
} from '@/types/env'
import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

/** 一条诊断的修复计划：只出计划，执行仍然要逐条确认；关掉弹窗后按结果重新扫描。 */
export function RepairModal({ issue, onClose }: { issue: Issue; onClose: () => void }) {
  const { t } = useI18n()
  const { refresh } = useEngine()
  const shell = inDesktopShell()
  const [plan, setPlan] = useState<PlanView | null>(null)
  const [execution, setExecution] = useState<ExecutionView | null>(null)
  const [recordError, setRecordError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(
    shell ? null : t('当前页面不在桌面壳里运行，生成不了计划'),
  )
  const [busy, setBusy] = useState(shell)
  const [executing, setExecuting] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const [changed, setChanged] = useState(false)
  const progress = useExecutionProgress(executing)

  useEffect(() => {
    if (!shell) return
    let cancelled = false
    invoke<PlanView>('plan_goal', {
      action: 'repair',
      tool: issue.toolId,
      version: null,
      playbook: issue.playbook,
    })
      .then((view) => {
        if (!cancelled) setPlan(view)
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(String(reason))
      })
      .finally(() => {
        if (!cancelled) setBusy(false)
      })
    return () => {
      cancelled = true
    }
  }, [issue, shell])

  async function stop() {
    if (cancelling) return
    setCancelling(true)
    try {
      if (!(await cancelExecution())) setCancelling(false)
    } catch (reason) {
      setCancelling(false)
      setError(String(reason))
    }
  }

  async function execute(approvals: PlanApproval[]) {
    if (!plan || busy) return
    setBusy(true)
    setExecuting(true)
    setCancelling(false)
    setExecution(null)
    setRecordError(null)
    setError(null)
    try {
      const output = await invoke<ExecuteOutput>('execute_plan', {
        input: {
          action: plan.goal.action,
          tool: plan.goal.tool,
          version: plan.goal.version,
          playbook: plan.goal.playbook,
          approvals,
        },
      })
      setPlan(output.execution.plan)
      setExecution(output.execution)
      setRecordError(output.recordError)
      if (output.execution.outcome.status !== 'needsConfirmation') setChanged(true)
    } catch (reason) {
      setExecution(null)
      setError(String(reason))
    } finally {
      setBusy(false)
      setExecuting(false)
      setCancelling(false)
    }
  }

  function close() {
    onClose()
    if (changed) refresh()
  }

  return (
    <Modal
      isOpen
      onOpenChange={(next) => {
        if (!next && !busy) close()
      }}
      isDismissable={!busy}
      isKeyboardDismissDisabled={busy}
      size="lg"
    >
      {() => (
        <>
          <ModalHeader
            title={t('修复 {tool}', { tool: issue.tool })}
            description={t(
              '修复方式由 playbook 声明，命令由仓库展开；执行前会按当前快照重新生成计划。',
            )}
          />
          <ModalBody>
            <div className="flex flex-col gap-4">
              {error ? <p className="text-body-regular text-text-error-primary">{error}</p> : null}
              {busy && !plan ? (
                <p className="text-body-regular text-text-tertiary">{t('正在出计划…')}</p>
              ) : null}
              {plan ? (
                <PlanPanel
                  plan={plan}
                  execution={execution}
                  busy={busy}
                  progress={progress}
                  cancelling={cancelling}
                  recordError={recordError}
                  onExecute={(approvals) => void execute(approvals)}
                  onUsePlan={(next) => {
                    setPlan(next)
                    setExecution(null)
                    setRecordError(null)
                    setError(null)
                  }}
                  onCancel={close}
                  onStop={() => void stop()}
                />
              ) : null}
            </div>
          </ModalBody>
        </>
      )}
    </Modal>
  )
}
