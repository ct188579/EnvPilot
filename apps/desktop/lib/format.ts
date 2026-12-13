import type { SystemInfo } from '@/types/env'

export function formatSize(bytes: number | null, unknown = '探测不到'): string {
  if (bytes === null) return unknown
  const gb = bytes / 1024 ** 3
  return `${gb >= 100 ? Math.round(gb) : gb.toFixed(1)} GB`
}

export function systemLabel(system: SystemInfo): string {
  const name = system.os === 'macos' ? 'macOS' : system.os
  return system.osVersion ? `${name} ${system.osVersion}` : name
}

export function archLabel(arch: string): string {
  return arch === 'aarch64' ? 'Apple Silicon' : arch
}

export function formatTime(ms: number, locale = 'zh-CN'): string {
  return new Date(ms).toLocaleString(locale, {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}
