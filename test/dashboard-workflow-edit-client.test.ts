import { expect, test } from "bun:test"
import type { PromptRow } from "../src/dashboard/client/lib/files"
import { keyError, matrixLines } from "../src/dashboard/client/lib/workflow-form"
import { placeLine } from "../src/dashboard/client/lib/workflow-place"
import { pickerGroups, stepPromptNames } from "../src/dashboard/client/lib/step-prompts"

const prompt = (
  name: string,
  inputs: [string, boolean][] = [],
  project: string | null = null,
  description: string | null = null,
): PromptRow => ({
  name,
  project,
  description,
  model: null,
  header: true,
  inputs: inputs.map(([n, required]) => ({ name: n, required, default: null, description: `${n} input` })),
  errors: [],
  usedBy: [],
})

test("the matrix values are the trimmed non-empty lines; a key name is required and unused", () => {
  expect(matrixLines("  a \n\n b\r\n  \n")).toEqual(["a", "b"])
  expect(keyError("", ["a"])).toBe("A name is required.")
  expect(keyError("a", ["a"])).toBe("This name is already used.")
  expect(keyError("b", ["a"])).toBeNull()
})

test("every row of the error table places its line", () => {
  const inputs = ["change", "a b"]
  const cases: [string, ReturnType<typeof placeLine>][] = [
    ["steps[2]: must be a map that runs a prompt", { panel: "step", index: 2, field: "alert" }],
    ["steps[0].uses: prompts/x.md not found in ~/.theway/prompts", { panel: "step", index: 0, field: "uses" }],
    ["steps[0].runs-on: must be agents or session", { panel: "step", index: 0, field: "runs-on" }],
    ["steps[0].model: must be one of opus, sonnet, haiku", { panel: "step", index: 0, field: "model" }],
    ["steps[0].matrix: must be a map with exactly one key", { panel: "step", index: 0, field: "matrix" }],
    ["steps[1].with: required input change is not set", { panel: "step", index: 1, field: "with.change" }],
    ["steps[1].with: prompts/x.md declares no input zz", { panel: "step", index: 1, field: "alert" }],
    ["steps[1].on-fail.with: required input why is not set", { panel: "step", index: 1, field: "on-fail.with.why" }],
    [
      "steps[1].on-fail.with: must be a map of prompt input name to a value",
      { panel: "step", index: 1, field: "alert" },
    ],
    ["steps[1].on-fail.model: must be one of opus, sonnet, haiku", { panel: "step", index: 1, field: "on-fail.model" }],
    ["steps[1].on-fail.uses: prompts/x.md not found", { panel: "step", index: 1, field: "on-fail" }],
    ["steps[1].on-fail: needs tries (an integer from 1 to 10)", { panel: "step", index: 1, field: "tries" }],
    ["steps[1].on-fail: unknown key x", { panel: "step", index: 1, field: "on-fail" }],
    ["steps[1].tries: must be an integer from 1 to 10", { panel: "step", index: 1, field: "tries" }],
    ["steps[1].extra: unknown key", { panel: "step", index: 1, field: "alert" }],
    ["workflows/a.yaml and workflows/b.yaml both set default: true", { panel: "workflow", field: "default" }],
    ["description: must be a non-empty string", { panel: "workflow", field: "description" }],
    ["runs-on: must be agents or session", { panel: "workflow", field: "runs-on" }],
    ["default: must be true or false", { panel: "workflow", field: "default" }],
    [
      "inputs.change: description must be a non-empty string",
      { panel: "workflow", field: "inputs.change.description" },
    ],
    ["inputs.change: required must be true or false", { panel: "workflow", field: "inputs.change.required" }],
    [
      "inputs.change: default is refused together with required: true",
      { panel: "workflow", field: "inputs.change.default" },
    ],
    ["inputs.change: type must be text or change", { panel: "workflow", field: "inputs.change.type" }],
    [
      "inputs.a b: must be a param name (lowercase letters, digits and _, starting with a letter)",
      { panel: "workflow", field: "inputs.a b" },
    ],
    ["inputs.change: unknown key x", { panel: "workflow", field: "inputs.change" }],
    ["inputs: must be a map of input name to its declaration", { panel: "workflow", field: "alert" }],
    ["steps: must be a non-empty list", { panel: "workflow", field: "alert" }],
    ["version: must be theway.workflow/v1beta1", { panel: "workflow", field: "alert" }],
    ["prompts/review.md: model: must be one of opus, sonnet, haiku", { panel: "none" }],
    ["something else entirely", { panel: "workflow", field: "alert" }],
  ]
  for (const [line, place] of cases) expect([line, placeLine(line, inputs)]).toEqual([line, place])
})

test("the picker lists the project's own step prompts then the global ones it does not hide, filtered and in name order", () => {
  const rows: PromptRow[] = [
    prompt("zeta", [], null, "Last one"),
    prompt("alpha", [], null, "First"),
    prompt("review", [], null, "Global review"),
    prompt("review", [], "-p", "Own review"),
    { ...prompt("notes", [], null, "A reference"), header: false },
  ]
  const all = pickerGroups(rows, "-p", "")
  expect(all.own.map((p) => p.name)).toEqual(["review"])
  expect(all.global.map((p) => p.name)).toEqual(["alpha", "zeta"])
  expect(pickerGroups(rows, null, "").global.map((p) => p.name)).toEqual(["alpha", "review", "zeta"])
  expect(pickerGroups(rows, "-p", "LAST").global.map((p) => p.name)).toEqual(["zeta"])
  expect(pickerGroups(rows, "-p", "REV").own.map((p) => p.description)).toEqual(["Own review"])
  expect(stepPromptNames(rows, "-p")).toEqual(["alpha", "review", "zeta"])
})

test("a project prompt that is not a step prompt hides the global step prompt of its name", () => {
  const rows: PromptRow[] = [
    prompt("alpha", [], null, "Global alpha"),
    prompt("zeta", [], null, "Global zeta"),
    { ...prompt("alpha", [], "-p", "Own notes"), header: false },
  ]
  expect(pickerGroups(rows, "-p", "").own).toEqual([])
  expect(pickerGroups(rows, "-p", "").global.map((p) => p.name)).toEqual(["zeta"])
  expect(stepPromptNames(rows, "-p")).toEqual(["zeta"])
  expect(stepPromptNames(rows, null)).toEqual(["alpha", "zeta"])
})
