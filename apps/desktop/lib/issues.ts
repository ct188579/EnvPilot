import type { Diagnosis, Issue } from '@/types/env'

/** 问题卡只显示后端诊断；没有 playbook 覆盖的症状不在这里编原因。 */
export function issuesFromDiagnoses(diagnoses: Diagnosis[]): Issue[] {
  return diagnoses.map((diagnosis) => ({
    id: `${diagnosis.tool}-${diagnosis.symptom}`,
    title: diagnosis.title,
    severity: diagnosis.symptom === 'probe-failed' ? 'error' : 'warning',
    tool: diagnosis.name,
    toolId: diagnosis.tool,
    playbook: diagnosis.playbook,
    repair: diagnosis.repair,
    evidence: diagnosis.finding.evidence.map((item) => item.excerpt).join('\n'),
  }))
}
