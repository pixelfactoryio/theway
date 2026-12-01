/**
 * The workflow page's forms: the values their selects offer and the rules of their fields. What the forms show is the
 * server's (`WorkflowView`). Pure: no React, no DOM.
 */
import type { RunsOn } from "../../../core/language-schema"

export type { InputForm, MatrixForm, StepForm, TextValue, WithForm, WorkflowForm } from "../../contract"

/** The places a step runs, in the order the selects offer them. */
export const RUNS_ON_ORDER = ["session", "agents"] as const satisfies readonly RunsOn[]

/** The matrix values a textarea's text gives: its lines, trimmed, blank ones dropped. */
export const matrixLines = (value: string): string[] =>
  value
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l !== "")

/** The error of a key field (an input's name, the matrix Key): empty, taken by a sibling, else `null`. */
export function keyError(name: string, siblings: readonly string[]): string | null {
  if (name === "") return "A name is required."
  if (siblings.includes(name)) return "This name is already used."
  return null
}
