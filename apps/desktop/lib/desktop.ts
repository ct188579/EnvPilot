/** 只有 Tauri 桌面壳里才有 IPC；普通浏览器里不造数据。 */
export function inDesktopShell() {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}
