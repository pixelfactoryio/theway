/** The entries of the ⌘K search, grouped as the dialog lists them. Pure: no React, no DOM. */

import { appliesTo, type PromptRow, type WorkflowRow } from "./files"
import { to } from "./routes"

/**
 * One entry, read as a list row: its cmdk `value` (unique), what it is (`kind`), its `name` first (a description; the
 * file name itself when there is none, then `mono`), the `id` after it in mono (`null` when the name is the file
 * name), the `detail` at the row's right, and the page it opens.
 */
export type SearchEntry = {
  value: string
  kind: "workflow" | "prompt"
  name: string
  mono: boolean
  id: string | null
  detail: string
  href: string
}

/** A name and its ID: the description first and the ID after it, or the ID alone in the name's place. */
const named = (description: string | null | undefined, id: string): Pick<SearchEntry, "name" | "mono" | "id"> =>
  description !== null && description !== undefined && description !== ""
    ? { name: description, mono: false, id }
    : { name: id, mono: true, id: null }

/** A group of entries under its heading. */
type SearchGroup = { heading: string; entries: SearchEntry[] }

/**
 * What the search lists: the lists of workflows and prompts (`undefined` while one loads: no entries from it) and a
 * project's label.
 */
export type SearchInput = {
  workflows: readonly WorkflowRow[] | undefined
  prompts: readonly PromptRow[] | undefined
  label: (key: string) => string
}

/** A workflow's or prompt's entry: its description then its name, where it applies, its page. */
function fileEntry(
  kind: "workflows" | "prompts",
  row: { name: string; project: string | null; description: string | null },
  label: (key: string) => string,
): SearchEntry {
  const one = kind === "workflows" ? "workflow" : "prompt"
  return {
    value: `${one}:${row.project ?? "global"}/${row.name}`,
    kind: one,
    ...named(row.description, row.name),
    detail: appliesTo(row.project, label),
    href: to.file(kind, row.project, row.name),
  }
}

/** The groups Workflows and Prompts, in this order, an empty one dropped. */
export function searchGroups(input: SearchInput): SearchGroup[] {
  const { label } = input
  const groups: SearchGroup[] = [
    { heading: "Workflows", entries: (input.workflows ?? []).map((w) => fileEntry("workflows", w, label)) },
    { heading: "Prompts", entries: (input.prompts ?? []).map((p) => fileEntry("prompts", p, label)) },
  ]
  return groups.filter((g) => g.entries.length > 0)
}
