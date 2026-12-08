import { expect, test } from "bun:test"
import type { PromptRow, WorkflowRow } from "../src/dashboard/client/lib/files"
import { copiesEntry, paletteCopyTarget } from "../src/dashboard/client/lib/copy-targets"
import { type SearchInput, searchGroups } from "../src/dashboard/client/lib/search"

const workflow = (name: string, project: string | null, description: string | null = null): WorkflowRow => ({
  name,
  project,
  description,
  default: false,
  steps: 1,
  runsOn: "agents",
  errors: [],
})

const prompt = (name: string, project: string | null, description: string | null = null): PromptRow => ({
  name,
  project,
  description,
  model: null,
  header: true,
  inputs: [],
  errors: [],
  usedBy: [],
})

const label = (key: string): string => (key === "-k" ? "kt" : key)

const input = (rest: Partial<SearchInput> = {}): SearchInput => ({
  workflows: [workflow("agents", null, "Run through agents"), workflow("ship", "-k")],
  prompts: [prompt("review", null), prompt("local", "-k", "A local prompt")],
  label,
  ...rest,
})

test("the groups are Workflows and Prompts with their hrefs; each entry names it first, its ID after", () => {
  const groups = searchGroups(input())
  expect(groups.map((g) => g.heading)).toEqual(["Workflows", "Prompts"])
  // Only workflow and prompt entries.
  expect([...new Set(groups.flatMap((g) => g.entries.map((e) => e.kind)))]).toEqual(["workflow", "prompt"])
  expect(groups[0]?.entries).toEqual([
    {
      value: "workflow:global/agents",
      kind: "workflow",
      name: "Run through agents",
      mono: false,
      id: "agents",
      detail: "All projects",
      href: "/workflows/global/agents?",
    },
    {
      value: "workflow:-k/ship",
      kind: "workflow",
      name: "ship",
      mono: true,
      id: null,
      detail: "kt only",
      href: "/workflows/projects/-k/ship?",
    },
  ])
  expect(groups[1]?.entries).toEqual([
    {
      value: "prompt:global/review",
      kind: "prompt",
      name: "review",
      mono: true,
      id: null,
      detail: "All projects",
      href: "/prompts/global/review?",
    },
    {
      value: "prompt:-k/local",
      kind: "prompt",
      name: "A local prompt",
      mono: false,
      id: "local",
      detail: "kt only",
      href: "/prompts/projects/-k/local?",
    },
  ])
})

test("a list still loading or empty gives no group", () => {
  expect(searchGroups(input({ prompts: undefined })).map((g) => g.heading)).toEqual(["Workflows"])
  expect(searchGroups(input({ workflows: [] })).map((g) => g.heading)).toEqual(["Prompts"])
  expect(searchGroups(input({ workflows: undefined, prompts: undefined }))).toEqual([])
})

test("⌘C copies an entry's name: a workflow's or a prompt's", () => {
  expect(paletteCopyTarget({ kind: "workflow", name: "Review a change", id: "review" })).toEqual({
    value: "review",
    what: "the workflow name",
  })
  expect(paletteCopyTarget({ kind: "workflow", name: "review", id: null })).toEqual({
    value: "review",
    what: "the workflow name",
  })
  expect(paletteCopyTarget({ kind: "prompt", name: "implement", id: null })).toEqual({
    value: "implement",
    what: "the prompt name",
  })
})

test("⌘C copies the entry only while no text is selected in the input", () => {
  expect(copiesEntry({ selectionStart: 3, selectionEnd: 3 })).toBe(true)
  expect(copiesEntry({ selectionStart: 0, selectionEnd: 0 })).toBe(true)
  expect(copiesEntry({ selectionStart: 1, selectionEnd: 4 })).toBe(false)
})
