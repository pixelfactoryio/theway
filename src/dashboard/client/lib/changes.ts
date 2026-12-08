/** The labels of a status, and the inline code and link targets of a Markdown text. Pure: no React, no DOM. */
import type { Status } from "../../contract"

export type { Status } from "../../contract"

export const STATUS_LABEL: Record<Status, string> = {
  invalid: "Invalid",
  "in-progress": "In progress",
  "not-started": "Not started",
  ready: "Ready to archive",
  archived: "Archived",
}

/** A task's text cut into plain and code parts at its backtick spans; the backticks are dropped. */
export function inlineCode(text: string): { code: boolean; text: string }[] {
  const parts: { code: boolean; text: string }[] = []
  const re = /`([^`\n]+)`/g
  let at = 0
  for (const m of text.matchAll(re)) {
    const start = m.index ?? 0
    if (start > at) parts.push({ code: false, text: text.slice(at, start) })
    parts.push({ code: true, text: m[1] as string })
    at = start + m[0].length
  }
  if (at < text.length) parts.push({ code: false, text: text.slice(at) })
  return parts
}

/** Whether a Markdown link target is shown as a link: `http:`, `https:` and `mailto:` only. */
export function isLinkTarget(href: string | undefined | null): boolean {
  return typeof href === "string" && /^(?:https?:|mailto:)/i.test(href.trim())
}
