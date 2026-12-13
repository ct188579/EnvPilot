import { invoke } from '@tauri-apps/api/core'
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react'
import type { Environment } from '@/types/env'
import { inDesktopShell } from '@/lib/desktop'

export type EngineState =
  | { status: 'loading' }
  | { status: 'ready'; environment: Environment; scannedAt: Date }
  | { status: 'unavailable'; reason: string }
  | { status: 'error'; message: string }

interface EngineContextValue {
  state: EngineState
  refresh: () => void
}

const EngineContext = createContext<EngineContextValue | null>(null)

export function EngineProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<EngineState>(() =>
    inDesktopShell()
      ? { status: 'loading' }
      : { status: 'unavailable', reason: '当前页面不在 EnvPilot 桌面壳里运行' },
  )
  const [nonce, setNonce] = useState(0)

  useEffect(() => {
    if (!inDesktopShell()) return

    let cancelled = false
    invoke<Environment>('read_environment')
      .then((environment) => {
        if (!cancelled) {
          setState({ status: 'ready', environment, scannedAt: new Date() })
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setState({
            status: 'error',
            message: error instanceof Error ? error.message : String(error),
          })
        }
      })

    return () => {
      cancelled = true
    }
  }, [nonce])

  const refresh = useCallback(() => {
    if (!inDesktopShell()) return
    setState({ status: 'loading' })
    setNonce((value) => value + 1)
  }, [])
  const value = useMemo(() => ({ state, refresh }), [state, refresh])

  return <EngineContext.Provider value={value}>{children}</EngineContext.Provider>
}

export function useEngine() {
  const context = useContext(EngineContext)
  if (!context) throw new Error('useEngine 必须在 EngineProvider 里使用')
  return context
}
