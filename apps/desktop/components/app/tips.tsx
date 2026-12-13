import { createContext, useContext, useMemo, useState, type ReactNode } from 'react'

interface TipsContextValue {
  enabled: boolean
  setEnabled: (enabled: boolean) => void
}

const TipsContext = createContext<TipsContextValue | null>(null)

/** Owns the 新手提示 switch, which lives in 设置; cards read it app-wide. */
export function TipsProvider({ children }: { children: ReactNode }) {
  const [enabled, setEnabled] = useState(false)
  const value = useMemo(() => ({ enabled, setEnabled }), [enabled])
  return <TipsContext.Provider value={value}>{children}</TipsContext.Provider>
}

export function useTips() {
  const context = useContext(TipsContext)
  if (!context) throw new Error('useTips 必须在 TipsProvider 内使用')
  return context
}

/** A line that only renders while the 新手提示 switch is on. */
export function Hint({ children }: { children: ReactNode }) {
  const { enabled } = useTips()
  if (!enabled) return null
  return <p className="text-caption-1-regular text-text-tertiary">{children}</p>
}
