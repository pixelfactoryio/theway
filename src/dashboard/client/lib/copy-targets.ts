/** What the dashboard copies besides what it shows: the run commands, and the search palette's entry. Pure. */

import type { SearchEntry } from "./search"

/** A command to copy: what it does, then the command itself. */
export type RunCommand = { label: string; command: string }

/** What a copy writes (`value`), and what the toast names it (`what`). */
export type CopyTarget = { value: string; what: string }

/** A workflow's command, without its inputs: the user adds them. */
export const workflowCommand = (name: string): RunCommand => ({
  label: "Run this workflow",
  command: `/theway:workflow --workflow ${name}`,
})

/** What ⌘C copies on a palette entry: a workflow's or a prompt's name (the entry's `id` when its name is a description). */
export function paletteCopyTarget(entry: Pick<SearchEntry, "kind" | "name" | "id">): CopyTarget {
  const own = entry.id ?? entry.name
  switch (entry.kind) {
    case "workflow":
      return { value: own, what: "the workflow name" }
    case "prompt":
      return { value: own, what: "the prompt name" }
  }
}

/** Whether ⌘C copies the palette's entry: no text is selected in its input, so the browser's own copy has none. */
export const copiesEntry = (input: { selectionStart: number | null; selectionEnd: number | null }): boolean =>
  input.selectionStart === input.selectionEnd
