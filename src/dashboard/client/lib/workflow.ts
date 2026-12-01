/**
 * A workflow page's selection and labels. The drawing is the server's (`WorkflowView` of the check and edit answers).
 * Pure: no React, no DOM.
 */
import { FILE_PREFIX, type RunsOn, runsOnOf } from "../../../core/language-schema"
import type { Drawing } from "../../contract"

export type { Drawing, OnFailCard, Shown, StepCard } from "../../contract"
export { findPrompt } from "../../find-prompt"

/** A line about step N (0-based), and whether it is about its on-fail. */
const STEP_LINE = /^steps\[(\d+)\](\.on-fail(?![\w-]))?/

/** What a card selection names. */
export type Selection = { kind: "inputs" } | { kind: "step"; index: number } | { kind: "on-fail"; index: number }

/** Whether two selections name the same card. */
export const sameSelection = (a: Selection | null, b: Selection | null): boolean =>
  a === b ||
  (a !== null &&
    b !== null &&
    a.kind === b.kind &&
    (a.kind === "inputs" || (b.kind !== "inputs" && a.index === b.index)))

/** The search parameter that holds a workflow page's selected card. */
const SELECTED = "step"

/**
 * A selection as the search part of a workflow page's address (`step=inputs`, `step=3`, `step=3-on-fail`: steps
 * counted from 1, as their cards show them); `""` for none.
 */
export function selectionSearch(selection: Selection | null): string {
  if (selection === null) return ""
  const value =
    selection.kind === "inputs" ? "inputs" : `${selection.index + 1}${selection.kind === "on-fail" ? "-on-fail" : ""}`
  return new URLSearchParams({ [SELECTED]: value }).toString()
}

/** The selection a workflow page's search part names (`selectionSearch`); `null` for none or a value it cannot read. */
export function selectionFromSearch(search: string): Selection | null {
  const value = new URLSearchParams(search).get(SELECTED)
  if (value === null) return null
  if (value === "inputs") return { kind: "inputs" }
  const m = /^([1-9]\d*)(-on-fail)?$/.exec(value)
  if (m === null) return null
  const index = Number(m[1]) - 1
  return m[2] !== undefined ? { kind: "on-fail", index } : { kind: "step", index }
}

/** Whether a line is the workflow's own: it starts neither with `steps[` nor with another file's prefix. */
const isWorkflowLine = (line: string): boolean => !line.startsWith("steps[") && !FILE_PREFIX.test(line)

/** Where a drawing's steps run, by the rule the Workflows list uses (`runsOnOf`). */
export function stepsRunOn(drawing: Drawing): RunsOn | "mixed" | null {
  return runsOnOf(drawing.steps.map((s) => s.target))
}

/**
 * The card a line of the error alert selects on the Editor tab: a `steps[N]` line selects step N+1's card (its on-fail
 * card for `steps[N].on-fail`) whatever its line; a placed line of the workflow's own selects the Inputs card; any
 * other line selects nothing.
 */
export function selectionOf(line: { text: string; line: number | null }, drawing: Drawing): Selection | null {
  const m = STEP_LINE.exec(line.text)
  if (m !== null) {
    const index = Number(m[1])
    const step = drawing.steps[index]
    if (step === undefined) return null
    return m[2] !== undefined && step.onFail !== null ? { kind: "on-fail", index } : { kind: "step", index }
  }
  if (line.line !== null && isWorkflowLine(line.text)) return { kind: "inputs" }
  return null
}

/** The label of a YAML key: every `-` and `.` becomes a space and the first letter is upper-cased (`runs-on` → `Runs on`). */
export function keyLabel(key: string): string {
  const words = key.replace(/[-.]/g, " ")
  return words.charAt(0).toUpperCase() + words.slice(1)
}
