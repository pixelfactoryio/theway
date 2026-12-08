/** Formatting Markdown: the formatting keys' edits. Pure: no React, no DOM. */

/** A selection's replacement: the range it replaces, the text put there, and the selection after. */
export type Replace = { from: number; to: number; insert: string; anchor: number; head: number }

/**
 * Bold, Italic or Code on the text `doc` selected from `from` to `to`: an empty selection gets the pair with the cursor
 * between; a selection already wrapped in `marker`, inside it or around it, loses the markers; any other is wrapped.
 */
export function wrapped(doc: string, from: number, to: number, marker: string): Replace {
  const m = marker.length
  const selected = doc.slice(from, to)
  if (from === to) return { from, to, insert: marker + marker, anchor: from + m, head: from + m }
  if (selected.length >= 2 * m && selected.startsWith(marker) && selected.endsWith(marker)) {
    const inner = selected.slice(m, -m)
    return { from, to, insert: inner, anchor: from, head: from + inner.length }
  }
  if (doc.slice(from - m, from) === marker && doc.slice(to, to + m) === marker) {
    return { from: from - m, to: to + m, insert: selected, anchor: from - m, head: to - m }
  }
  return { from, to, insert: marker + selected + marker, anchor: from + m, head: to + m }
}

/** Link on the text selected from `from` to `to`: `[text](https://)`, the link text selected; `[](https://)` with the cursor in the brackets. */
export function linked(doc: string, from: number, to: number): Replace {
  const selected = doc.slice(from, to)
  return { from, to, insert: `[${selected}](https://)`, anchor: from + 1, head: from + 1 + selected.length }
}
