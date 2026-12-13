"use client"

import {
  RiAddLine,
  RiArrowDownSLine,
  RiArrowUpLine,
  RiArrowUpSLine,
  RiCloseLine,
  RiSettings4Line,
  RiSparklingLine,
} from "@remixicon/react"
import { useRef, useState, type ChangeEvent, type ClipboardEvent, type KeyboardEvent } from "react"
import { ComposerLoader } from "@/components/application/composer-loader/composer-loader"
import { Button } from "@/components/base/buttons/button"
import { Popover, PopoverTrigger } from "@/components/base/popover/popover"
import { Radio, RadioGroup } from "@/components/base/radio/radio"
import { Textarea } from "@/components/base/textarea/textarea"
import { useI18n } from "@/lib/i18n"
import { cx } from "@/utils/cx"

/**
 * EnvPilot 的救援输入框：一颗胶囊，左边上传截图，中间是输入，
 * 右边是模型切换与发送。输入框获得焦点（或模型工作中）时点亮边缘光带。
 *
 * 胶囊表面由 ComposerLoader 绘制，所以里面的内容不能再铺自己的背景。
 * 所有控件都是 44px 高，输入框向上长高时按钮仍贴着底边。
 */

export interface ComposerModel {
  id: string
  label: string
}

export interface ComposerExample {
  label: string
  prompt: string
}

/** 发给后端的截图：base64 不含 data URL 前缀。 */
export interface ComposerImage {
  mime: string
  data: string
}

interface Attachment extends ComposerImage {
  id: string
  name: string
  /** data URL，只用于预览。 */
  url: string
}

const MAX_IMAGES = 4
const MAX_IMAGE_BYTES = 4 * 1024 * 1024

/** 老 WebView 可能没有 randomUUID，退回时间戳 + 随机数。 */
function newId() {
  return crypto.randomUUID?.() ?? `${Date.now()}-${Math.random().toString(16).slice(2)}`
}

export interface ComposerProps {
  value: string
  onChange: (value: string) => void
  onSend: (images: ComposerImage[]) => void
  /** 模型正在工作：点亮边缘，同时禁用发送。 */
  busy?: boolean
  placeholder?: string
  models: ComposerModel[]
  modelId: string
  onModelChange: (id: string) => void
  /** 打开设置页管理模型。 */
  onManageModels?: () => void
  /** 左边加号气泡里的示例问题；为空时不展示示例。 */
  examples?: ComposerExample[]
  /** 胶囊下面的一行说明，例如「命令来自仓库 manifest」。 */
  hint?: string
  className?: string
}

export function Composer({
  value,
  onChange,
  onSend,
  busy = false,
  placeholder = "说说你想装什么，或者哪儿用不了…",
  models,
  modelId,
  onModelChange,
  onManageModels,
  examples = [],
  hint,
  className,
}: ComposerProps) {
  const { t } = useI18n()
  const [focused, setFocused] = useState(false)
  const [modelOpen, setModelOpen] = useState(false)
  const [examplesOpen, setExamplesOpen] = useState(false)
  const [attachments, setAttachments] = useState<Attachment[]>([])
  const [attachmentError, setAttachmentError] = useState<string | null>(null)
  const fileRef = useRef<HTMLInputElement>(null)
  const selected = models.find((model) => model.id === modelId) ?? models[0]
  // 没有模型时后端也生成不了计划，发送键保持禁用，避免点了才报错。
  const canSend = value.trim().length > 0 && !busy && models.length > 0

  function addFiles(files: FileList | File[]) {
    const images = Array.from(files).filter((file) => file.type.startsWith("image/"))
    if (images.length === 0) return

    const room = MAX_IMAGES - attachments.length
    if (room <= 0) {
      setAttachmentError(t('最多附带 {count} 张图片', { count: MAX_IMAGES }))
      return
    }

    const accepted = images.slice(0, room)
    let rejected = images.length > room
    setAttachmentError(null)

    for (const file of accepted) {
      if (file.size > MAX_IMAGE_BYTES) {
        rejected = true
        continue
      }
      const reader = new FileReader()
      reader.onload = () => {
        const url = String(reader.result)
        const comma = url.indexOf(",")
        const semicolon = url.indexOf(";")
        if (comma < 0) return
        const mime =
          semicolon > 5 && semicolon < comma ? url.slice(5, semicolon) : file.type || "image/png"
        const data = url.slice(comma + 1)
        setAttachments((prev) =>
          prev.length >= MAX_IMAGES
            ? prev
            : [...prev, { id: newId(), name: file.name, mime, data, url }],
        )
      }
      reader.readAsDataURL(file)
    }

    if (rejected) {
      setAttachmentError(
        t('最多 {count} 张，单张不超过 4 MB', { count: MAX_IMAGES }),
      )
    }
  }

  function removeAttachment(id: string) {
    setAttachments((prev) => prev.filter((attachment) => attachment.id !== id))
  }

  function handlePaste(event: ClipboardEvent<HTMLDivElement>) {
    const files = event.clipboardData?.files
    if (!files || !Array.from(files).some((file) => file.type.startsWith("image/"))) return
    event.preventDefault()
    addFiles(files)
  }

  function handleFileChange(event: ChangeEvent<HTMLInputElement>) {
    if (event.target.files) addFiles(event.target.files)
    event.target.value = ""
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key !== "Enter" || event.shiftKey) return
    // 输入法组合中的回车用来选词，不能当成发送。
    if (event.nativeEvent.isComposing) return
    event.preventDefault()
    if (canSend) send()
  }

  function send() {
    // 发送后立刻清掉附件与错误提示；文字由父组件的受控 value 负责清空。
    const payload = attachments.map(({ mime, data }) => ({ mime, data }))
    setAttachments([])
    setAttachmentError(null)
    onSend(payload)
  }

  return (
    <div className={cx("flex flex-col gap-2", className)}>
      {attachments.length > 0 && (
        <ul className="flex flex-wrap gap-2 px-1">
          {attachments.map((attachment) => (
            <li
              key={attachment.id}
              className="relative size-16 overflow-hidden rounded-xl border border-border-button-default bg-background-tertiary-default"
            >
              <img src={attachment.url} alt={attachment.name} className="size-full object-cover" />
              <button
                type="button"
                onClick={() => removeAttachment(attachment.id)}
                aria-label={t('移除 {name}', { name: attachment.name })}
                className="absolute end-1 top-1 flex size-5 items-center justify-center rounded-full bg-background-full/80 text-foreground-icon-primary outline-none transition-colors hover:bg-background-full focus-visible:ring-2 focus-visible:ring-border-focus-ring"
              >
                <RiCloseLine className="size-3.5" />
              </button>
            </li>
          ))}
        </ul>
      )}

      {/* 输入框获得焦点或模型工作时点亮彩色光带。 */}
      <ComposerLoader
        active={focused || busy}
        speed={5}
        intensity={busy ? 1 : 0.85}
        arc={150}
        line={3}
        bloom={20}
        bloomStrength={0.35}
        className="rounded-full ring-1 ring-border-button-default"
      >
        <div
          className="flex items-end gap-1.5 p-2"
          onPaste={handlePaste}
          onFocusCapture={() => setFocused(true)}
          onBlurCapture={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
              setFocused(false)
            }
          }}
        >
          <Button
            variant="ghost"
            iconOnly
            leadingIcon={RiAddLine}
            aria-label={t('上传图片')}
            onClick={() => fileRef.current?.click()}
            className="size-11 shrink-0 rounded-full bg-background-tertiary-default text-foreground-icon-secondary hover:bg-background-tertiary-hover"
          />

          <Textarea
            className="min-w-0 flex-1"
            fieldClassName="min-h-11 justify-center bg-transparent ring-0"
            inputClassName="placeholder:overflow-hidden placeholder:text-ellipsis placeholder:whitespace-nowrap focus:placeholder:text-text-tertiary"
            placeholder={placeholder ? t(placeholder) : undefined}
            value={value}
            onChange={onChange}
            onKeyDown={handleKeyDown}
            rows={1}
            autoResize
            maxRows={6}
          />

          {examples.length > 0 && (
            <PopoverTrigger isOpen={examplesOpen} onOpenChange={setExamplesOpen}>
              <Button
                variant="ghost"
                iconOnly
                leadingIcon={RiSparklingLine}
                aria-label={t('看看能问什么')}
                className="size-11 shrink-0 rounded-full bg-transparent text-foreground-icon-secondary hover:bg-button-ghost-hover"
              />
              <Popover aria-label={t('示例问题')} className="w-80" dialogClassName="gap-0 p-0">
                <div className="flex flex-col p-1.5">
                  <span className="px-2.5 pt-1 pb-2 text-body-2-medium text-text-tertiary">
                    {t('试试这些')}
                  </span>
                  {examples.map((example) => (
                    <button
                      key={example.label}
                      type="button"
                      onClick={() => {
                        onChange(t(example.prompt))
                        setExamplesOpen(false)
                      }}
                      className="flex w-full flex-col gap-0.5 rounded-xl px-2.5 py-2 text-start outline-none transition-colors hover:bg-background-secondary-hover focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                    >
                      <span className="text-body-medium text-text-primary">{t(example.label)}</span>
                      <span className="truncate text-caption-1-regular text-text-tertiary">
                        {example.prompt}
                      </span>
                    </button>
                  ))}
                </div>
              </Popover>
            </PopoverTrigger>
          )}

          <PopoverTrigger isOpen={modelOpen} onOpenChange={setModelOpen}>
            <Button
              variant="ghost"
              size="small"
              trailingIcon={modelOpen ? RiArrowUpSLine : RiArrowDownSLine}
              className="h-11 shrink-0 rounded-full bg-transparent px-3 text-text-secondary hover:bg-button-ghost-hover"
            >
              {selected?.label ?? t('未配置模型')}
            </Button>
            <Popover aria-label={t('选择模型')} className="w-80" dialogClassName="gap-0 p-0">
              <div className="flex flex-col p-1">
                {models.length > 0 ? (
                  <>
                    <span className="px-3 pt-1 pb-2 text-body-2-medium text-text-tertiary">
                      {t('模型')}
                    </span>
                    <RadioGroup
                      aria-label="模型"
                      value={modelId}
                      onChange={onModelChange}
                      className="gap-0"
                    >
                      {models.map((model) => (
                        <Radio
                          key={model.id}
                          value={model.id}
                          size="md"
                          className="w-full flex-row-reverse justify-between rounded-xl px-3 py-2.5 hover:bg-background-secondary-hover data-[selected]:bg-background-secondary-default"
                        >
                          {model.label}
                        </Radio>
                      ))}
                    </RadioGroup>
                    <span aria-hidden className="my-1 h-px bg-separator-border" />
                  </>
                ) : (
                  <div className="flex flex-col gap-1 px-3 py-3">
                    <span className="text-body-medium text-text-primary">{t('还没有模型')}</span>
                    <span className="text-caption-1-regular text-text-tertiary">
                      {t('在设置里添加供应商与 API Key 后，这里就能选。')}
                    </span>
                  </div>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setModelOpen(false)
                    onManageModels?.()
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-3 py-2.5 text-start text-body-medium text-text-secondary outline-none transition-colors hover:bg-background-secondary-hover hover:text-text-primary focus-visible:ring-2 focus-visible:ring-border-focus-ring"
                >
                  <RiSettings4Line className="size-4 shrink-0 text-foreground-icon-secondary" aria-hidden />
                  {t('管理模型')}
                </button>
              </div>
            </Popover>
          </PopoverTrigger>

          <Button
            iconOnly
            leadingIcon={RiArrowUpLine}
            aria-label={t('发送')}
            disabled={!canSend}
            onClick={send}
            className="size-11 shrink-0 rounded-full bg-accent-500 text-background-full shadow-xs hover:bg-accent-400 disabled:bg-background-tertiary-default disabled:text-text-disabled"
          />
        </div>
      </ComposerLoader>

      <div className="flex flex-wrap items-center justify-between gap-2 px-1">
        <span
          className={cx(
            "text-caption-1-regular",
            attachmentError ? "text-text-error-primary" : "text-text-tertiary",
          )}
        >
          {attachmentError ??
            (models.length === 0
              ? t('还没有模型，发送前先去设置里添加一个。')
              : hint
                ? t(hint)
                : '')}
        </span>
        <span className="text-caption-1-regular text-text-tertiary">
          {t('Enter 发送 · Shift + Enter 换行')}
        </span>
      </div>

      <input
        ref={fileRef}
        type="file"
        accept="image/*"
        multiple
        className="hidden"
        onChange={handleFileChange}
      />
    </div>
  )
}
