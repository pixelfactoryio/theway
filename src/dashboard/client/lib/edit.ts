/** Editing a workflow or prompt file: the times and counts shown. Pure: no React, no DOM. */
import { errorCount } from "./files"

const pad = (n: number, width = 2): string => String(n).padStart(width, "0")

/** A time as `YYYY-MM-DD HH:MM:SS` in the browser's local time zone. */
export function localTime(iso: string): string {
  const d = new Date(iso)
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

/** A file's name: lowercase letters and digits, in words joined by single hyphens. */
export { NAME } from "../../../core/language-schema"

/** The line `Save with N errors?` (`1 error`). */
export const saveWithErrors = (n: number): string => `Save with ${errorCount(n)}?`

/** A line count of the versions list: `+N −M lines`. */
export const lineCounts = (added: number, removed: number): string => `+${added} −${removed} lines`
