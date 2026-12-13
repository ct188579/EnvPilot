import type { ExecutionProgress } from '@/types/env'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useEffect, useState } from 'react'

/**
 * 只在执行期间订阅 `execution-progress`；执行结束后立即清空，
 * 下一次执行不会带着上一次的进度。
 */
export function useExecutionProgress(active: boolean): ExecutionProgress | null {
  const [progress, setProgress] = useState<ExecutionProgress | null>(null)

  useEffect(() => {
    if (!active) {
      setProgress(null)
      return
    }
    let disposed = false
    let unlisten: (() => void) | undefined
    void listen<ExecutionProgress>('execution-progress', (event) => {
      if (!disposed) setProgress(event.payload)
    })
      .then((stop) => {
        if (disposed) stop()
        else unlisten = stop
      })
      .catch(() => {
        // 订阅不上也照样执行；结果由 execute_plan 的返回值给出。
      })
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [active])

  return progress
}

/** 请求取消当前执行；返回 false 表示现在没有正在跑的计划。 */
export function cancelExecution(): Promise<boolean> {
  return invoke<boolean>('cancel_execution')
}
