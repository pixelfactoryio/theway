import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import type { DashboardSettings, Project } from "../src/dashboard/contract"
import { NONE, passesAll, valueCounts } from "../src/dashboard/client/lib/list-filter"
import {
  allEntries,
  countOf,
  entryOf,
  groupId,
  PROJECT_FIELDS,
  projectTree,
  projectValues,
  renamed,
  suggestions,
  togglePin,
  regrouped,
  ungrouped,
  withGroup,
  withoutProject,
  withProjectIn,
} from "../src/dashboard/client/lib/workspace"

const project = (key: string, label: string): Project => ({ key, label, path: null })
const PROJECTS = [
  project("-a", "acme"),
  project("-ad", "acme-docs"),
  project("-as", "acme.site"),
  project("-w", "web"),
  project("-x", "xy-one"),
  project("-y", "xy-two"),
]
const settings = (rest: Partial<DashboardSettings> = {}): DashboardSettings => ({
  pinned: [],
  groups: [],
  dismissed: [],
  ...rest,
})
const GROUPED = settings({ groups: [{ id: "acme", name: "Acme", projects: ["-a", "-ad", "-gone"] }] })

test("an entry names a project or a group, with its keys; a gone one is null", () => {
  expect(entryOf("project:-w", PROJECTS, GROUPED)).toEqual({
    id: "project:-w",
    kind: "project",
    label: "web",
    keys: ["-w"],
  })
  // A group's keys leave out the projects no longer listed.
  expect(entryOf("group:acme", PROJECTS, GROUPED)).toEqual({
    id: "group:acme",
    kind: "group",
    label: "Acme",
    keys: ["-a", "-ad"],
  })
  expect(entryOf("project:-gone", PROJECTS, GROUPED)).toBeNull()
  expect(entryOf("group:nope", PROJECTS, GROUPED)).toBeNull()
  expect(entryOf("other", PROJECTS, GROUPED)).toBeNull()
})

test("All projects lists each group, then each project in no group, by label", () => {
  expect(allEntries(PROJECTS, GROUPED).map((e) => e.id)).toEqual([
    "group:acme",
    "project:-as",
    "project:-w",
    "project:-x",
    "project:-y",
  ])
})

test("a suggestion groups ungrouped projects sharing a first word of 3 letters or more, unless dismissed", () => {
  expect(suggestions(PROJECTS, settings())).toEqual([{ name: "acme", keys: ["-a", "-ad", "-as"], key: "-a|-ad|-as" }])
  // "xy" is too short; a grouped project is left out, and one left alone is no group.
  expect(suggestions(PROJECTS, GROUPED)).toEqual([])
  expect(suggestions(PROJECTS, settings({ dismissed: ["-a|-ad|-as"] }))).toEqual([])
})

test("a group's id comes from its name, made unique", () => {
  expect(groupId("Acme Corp!", [])).toBe("acme-corp")
  expect(groupId("acme", ["acme", "acme-2"])).toBe("acme-3")
  expect(groupId("!!!", [])).toBe("group")
})

test("grouping takes the projects out of any other group and drops a group left empty", () => {
  const s = withGroup(settings({ groups: [{ id: "old", name: "Old", projects: ["-x"] }] }), " New ", ["-x", "-y"])
  expect(s.groups).toEqual([{ id: "new", name: "New", projects: ["-x", "-y"] }])
  const moved = withProjectIn(
    settings({
      groups: [
        { id: "a", name: "A", projects: ["-a", "-w"] },
        { id: "b", name: "B", projects: ["-x"] },
      ],
    }),
    "b",
    "-w",
  )
  expect(moved.groups).toEqual([
    { id: "a", name: "A", projects: ["-a"] },
    { id: "b", name: "B", projects: ["-x", "-w"] },
  ])
})

test("removing the last project of a group, or ungrouping it, drops its pin", () => {
  const s = settings({
    groups: [{ id: "g", name: "G", projects: ["-x"] }],
    pinned: ["group:g", "project:-w"],
  })
  for (const next of [withoutProject(s, "-x"), ungrouped(s, "g")]) {
    expect(next.groups).toEqual([])
    expect(next.pinned).toEqual(["project:-w"])
  }
})

test("renaming trims the name; pinning toggles at the end", () => {
  expect(renamed(GROUPED, "acme", "  Acme Inc ").groups[0]?.name).toBe("Acme Inc")
  const pinned = togglePin(settings({ pinned: ["project:-a"] }), "project:-w")
  expect(pinned.pinned).toEqual(["project:-a", "project:-w"])
  expect(togglePin(pinned, "project:-a").pinned).toEqual(["project:-w"])
})

test("countOf writes the noun singular for one and plural otherwise", () => {
  expect(countOf(1, "project")).toBe("1 project")
  expect(countOf(0, "project")).toBe("0 projects")
  expect(countOf(3, "group")).toBe("3 groups")
})

test("All projects filters a project by its group (none as (none)) and by its pin, its own or its group's", () => {
  expect(PROJECT_FIELDS).toEqual(["group", "pinned"])
  const s = settings({ groups: GROUPED.groups, pinned: ["group:acme", "project:-w"] })
  const values = (key: string, field: string) => projectValues(s, key, field)
  expect(values("-ad", "group")).toEqual(["acme"])
  expect(values("-w", "group")).toEqual([NONE])
  // A grouped project is pinned through its group; one in no group by its own pin.
  expect(["-a", "-w", "-x"].map((k) => values(k, "pinned"))).toEqual([["yes"], ["yes"], ["no"]])
  expect(values("-a", "other")).toEqual([])
  const keys = PROJECTS.map((p) => p.key)
  const notPinned = [{ field: "pinned", not: false, values: ["no"] }]
  expect(keys.filter((k) => passesAll(k, notPinned, values))).toEqual(["-as", "-x", "-y"])
  // Each Group value counts the projects the Pinned rule keeps: Acme's are pinned through it.
  expect(valueCounts(keys, "group", notPinned, values)).toEqual(new Map([[NONE, 3]]))
})

test("All projects lists a group with its kept projects as sub-rows, and a project alone with none", () => {
  const [group, solo] = allEntries(PROJECTS, GROUPED)
  if (group === undefined || solo === undefined) throw new Error("entries missing")
  const rows = projectTree([
    { e: group, keys: ["-ad"] },
    { e: solo, keys: solo.keys },
  ])
  expect(rows.map((r) => [r.id, r.key, r.keys])).toEqual([
    ["group:acme", null, ["-ad"]],
    [solo.id, solo.keys[0], solo.keys],
  ])
  expect(rows[0]?.subRows.map((m) => [m.id, m.key, m.keys, m.entry.id, m.subRows])).toEqual([
    ["group:acme/-ad", "-ad", ["-ad"], "group:acme", []],
  ])
  expect(rows[1]?.subRows).toEqual([])
})

test("All projects lists its rows with the one list kit, a project's row opening its workflows", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const read = (...path: string[]) => readFileSync(join(client, ...path), "utf-8")
  const page = read("pages/workspace/projects.tsx")
  // No page draws a list or a row of its own: the kit's head and rows do.
  for (const file of ["pages/workspace/projects.tsx", "components/workspace-rows.tsx"])
    expect([file, /<(ul|li|table)\b/.test(read(file))]).toEqual([file, false])
  expect(page).toContain("<ListHead")
  expect(page).toContain("<ListRow")
  // A project's row and a group member's row link to that project's workflows; no column counts changes.
  expect(page.match(/head=\{\{ href: to\.workflows\(/g)?.length).toBe(2)
  expect(page).not.toMatch(/In progress|Not started|Last archived|to\.project\(|to\.group\(/)
  // The column head sticks at the top of the list, the bands under it.
  expect(read("components/list-kit.tsx")).toMatch(/className="sticky top-0 z-20 flex h-8 /)
  expect(read("components/group-band.tsx")).toMatch(/className="sticky top-8 z-10 bg-background px-2 pt-2"/)
})

test("undoing an ungroup puts the group back at its place with its pin, its projects not grouped since", () => {
  const before = settings({
    groups: [
      { id: "a", name: "A", projects: ["-a"] },
      { id: "g", name: "G", projects: ["-x", "-w"] },
      { id: "z", name: "Z", projects: ["-z"] },
    ],
    pinned: ["project:-q", "group:g", "project:-r"],
  })
  const after = withProjectIn(ungrouped(before, "g"), "a", "-w")
  const back = regrouped(after, before, "g")
  expect(back.groups.map((g) => [g.id, g.projects])).toEqual([
    ["a", ["-a", "-w"]],
    ["g", ["-x"]],
    ["z", ["-z"]],
  ])
  expect(back.pinned).toEqual(["project:-q", "group:g", "project:-r"])
  // Once back, a second undo changes nothing.
  expect(regrouped(back, before, "g")).toBe(back)
})
