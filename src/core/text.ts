/** Text helpers with no import, shared by the CLI and the dashboard's client bundle. */

/** `s` with its newlines and carriage returns written as `\n` and `\r`, for an error line. */
export const escaped = (s: string): string => s.replaceAll("\n", "\\n").replaceAll("\r", "\\r")

/** Compares two strings by UTF-16 code units, as `Array.prototype.sort` does by default. */
export const byText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0)

/** Files by name, then a global file (`project` `null`) before a project's, then by project key. */
export const byFile = (
  a: { name: string; project: string | null },
  b: { name: string; project: string | null },
): number =>
  byText(a.name, b.name) ||
  (a.project === b.project ? 0 : a.project === null ? -1 : b.project === null ? 1 : byText(a.project, b.project))

/**
 * A prompt file's text with a leading BOM dropped and CRLF read as LF, its lines, and the index of the header's closing
 * `---` line (`-1` when the file has no fenced header).
 */
export function splitHeader(raw: string): { text: string; lines: string[]; end: number } {
  const text = raw.replace(/^\uFEFF/, "").replaceAll("\r\n", "\n")
  const lines = text.split("\n")
  const fence = (l: string | undefined) => l !== undefined && l.replace(/\r$/, "") === "---"
  const end = fence(lines[0]) ? lines.findIndex((l, i) => i > 0 && fence(l)) : -1
  return { text, lines, end }
}

/** The segments of a path such as `steps[0].with.x`: keys and list indexes, as far as they read. */
export function pathSegments(path: string): (string | number)[] {
  const out: (string | number)[] = []
  const re = /\[(\d+)\]|\.?([^.[\]]+)/y
  let m: RegExpExecArray | null
  while (re.lastIndex < path.length && (m = re.exec(path)) !== null)
    out.push(m[1] !== undefined ? Number(m[1]) : (m[2] as string))
  return out
}
