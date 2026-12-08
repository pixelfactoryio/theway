/** All projects' entries, groups and pins, and the grouping suggestions. Pure: no React, no DOM. */
import type { DashboardSettings, Project } from "../../contract"
import { NONE } from "./list-filter"
import { byLabel } from "./projects"

/** An entry of All projects: a project, or a group of projects made by hand. */
export type Entry = {
  /** `project:<key>` or `group:<id>`. */
  id: string
  kind: "project" | "group"
  label: string
  /** The keys of its projects: the project's own, or the group's listed ones. */
  keys: string[]
}

/** The entry `id` names, `null` when its project or group no longer exists. */
export function entryOf(id: string, projects: readonly Project[], settings: DashboardSettings): Entry | null {
  if (id.startsWith("project:")) {
    const key = id.slice("project:".length)
    const p = projects.find((x) => x.key === key)
    if (p === undefined) return null
    return { id, kind: "project", label: p.label, keys: [key] }
  }
  if (id.startsWith("group:")) {
    const gid = id.slice("group:".length)
    const g = settings.groups.find((x) => x.id === gid)
    if (g === undefined) return null
    const keys = g.projects.filter((k) => projects.some((p) => p.key === k))
    return { id, kind: "group", label: g.name, keys }
  }
  return null
}

/** Every entry for All projects: each group, then each project in no group, by label. */
export function allEntries(projects: readonly Project[], settings: DashboardSettings): Entry[] {
  const grouped = new Set(settings.groups.flatMap((g) => g.projects))
  const groups = settings.groups.flatMap((g) => entryOf(`group:${g.id}`, projects, settings) ?? [])
  const solo = byLabel(projects.filter((p) => !grouped.has(p.key))).flatMap(
    (p) => entryOf(`project:${p.key}`, projects, settings) ?? [],
  )
  return [...groups, ...solo]
}

/** A project label's first word: the text before its first `-`, `.` or `_`, lower-cased. */
const firstWord = (label: string): string => (label.toLowerCase().split(/[-._]/)[0] ?? "").trim()

/** A suggested group: its name, its projects' keys, and the key that dismisses it. */
export type Suggestion = { name: string; keys: string[]; key: string }

/**
 * Groups to suggest: the projects in no group whose labels share a first word of 3 letters or more, two or more of
 * them, minus the suggestions dismissed. Only a suggestion: nothing is grouped until it is accepted.
 */
export function suggestions(projects: readonly Project[], settings: DashboardSettings): Suggestion[] {
  const grouped = new Set(settings.groups.flatMap((g) => g.projects))
  const byWord = new Map<string, Project[]>()
  for (const p of byLabel(projects)) {
    if (grouped.has(p.key)) continue
    const word = firstWord(p.label)
    if (word.length < 3) continue
    byWord.set(word, [...(byWord.get(word) ?? []), p])
  }
  return [...byWord.entries()]
    .filter(([, list]) => list.length >= 2)
    .map(([word, list]) => {
      const keys = list.map((p) => p.key).sort()
      return { name: word, keys, key: keys.join("|") }
    })
    .filter((s) => !settings.dismissed.includes(s.key))
}

/** A new group's id from its name: lower-case words joined by `-`, made unique among `taken`. */
export function groupId(name: string, taken: readonly string[]): string {
  const base =
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 60) || "group"
  if (!taken.includes(base)) return base
  let n = 2
  while (taken.includes(`${base}-${n}`)) n++
  return `${base}-${n}`
}

/** The settings with a new group `name` of `keys`, each taken out of any other group. */
export function withGroup(settings: DashboardSettings, name: string, keys: readonly string[]): DashboardSettings {
  const id = groupId(
    name,
    settings.groups.map((g) => g.id),
  )
  const groups = settings.groups
    .map((g) => ({ ...g, projects: g.projects.filter((k) => !keys.includes(k)) }))
    .filter((g) => g.projects.length > 0)
  return { ...settings, groups: [...groups, { id, name: name.trim(), projects: [...keys] }] }
}

/** The settings with project `key` added to group `id` (and out of any other group). */
export function withProjectIn(settings: DashboardSettings, id: string, key: string): DashboardSettings {
  return {
    ...settings,
    groups: settings.groups
      .map((g) =>
        g.id === id
          ? { ...g, projects: g.projects.includes(key) ? g.projects : [...g.projects, key] }
          : { ...g, projects: g.projects.filter((k) => k !== key) },
      )
      .filter((g) => g.projects.length > 0),
  }
}

/** The settings with project `key` out of every group; a group left empty is removed with its pin. */
export function withoutProject(settings: DashboardSettings, key: string): DashboardSettings {
  const groups = settings.groups.map((g) => ({ ...g, projects: g.projects.filter((k) => k !== key) }))
  const gone = groups.filter((g) => g.projects.length === 0).map((g) => `group:${g.id}`)
  return {
    ...settings,
    groups: groups.filter((g) => g.projects.length > 0),
    pinned: settings.pinned.filter((p) => !gone.includes(p)),
  }
}

/** The settings without group `id`: its projects stand alone again; no change data is touched. */
export const ungrouped = (settings: DashboardSettings, id: string): DashboardSettings => ({
  ...settings,
  groups: settings.groups.filter((g) => g.id !== id),
  pinned: settings.pinned.filter((p) => p !== `group:${id}`),
})

/** `list` with `item` back at its index in `before` when `before` held it and `list` does not. */
const restored = (list: readonly string[], before: readonly string[], item: string): string[] => {
  const at = before.indexOf(item)
  if (at === -1 || list.includes(item)) return [...list]
  return [...list.slice(0, at), item, ...list.slice(at)]
}

/**
 * Undoing `ungrouped`: `settings` with the group `id` of `before` back at its place, with its projects not grouped since,
 * and its pin back at its place. Unchanged when `before` has no such group or `settings` has it again.
 */
export function regrouped(settings: DashboardSettings, before: DashboardSettings, id: string): DashboardSettings {
  const at = before.groups.findIndex((g) => g.id === id)
  const group = before.groups[at]
  if (group === undefined || settings.groups.some((g) => g.id === id)) return settings
  const taken = new Set(settings.groups.flatMap((g) => g.projects))
  const back = { ...group, projects: group.projects.filter((k) => !taken.has(k)) }
  return {
    ...settings,
    groups: [...settings.groups.slice(0, at), back, ...settings.groups.slice(at)],
    pinned: restored(settings.pinned, before.pinned, `group:${id}`),
  }
}

/** The settings with group `id` renamed. */
export const renamed = (settings: DashboardSettings, id: string, name: string): DashboardSettings => ({
  ...settings,
  groups: settings.groups.map((g) => (g.id === id ? { ...g, name: name.trim() } : g)),
})

/** The settings with `id` pinned (at the end) or unpinned. */
export const togglePin = (settings: DashboardSettings, id: string): DashboardSettings => ({
  ...settings,
  pinned: settings.pinned.includes(id) ? settings.pinned.filter((p) => p !== id) : [...settings.pinned, id],
})

export { countOf } from "./list-filter"

/** The fields of All projects' filter bar: the project's group, and whether it is pinned. */
export const PROJECT_FIELDS = ["group", "pinned"] as const

/**
 * A project's values in All projects' filter fields: `group` its group's ID (`NONE` when in none); `pinned` `yes` when
 * it is pinned, itself or through its group, else `no`.
 */
export function projectValues(settings: DashboardSettings, key: string, field: string): string[] {
  const group = settings.groups.find((g) => g.projects.includes(key))
  if (field === "group") return [group?.id ?? NONE]
  if (field === "pinned") {
    const id = group !== undefined ? `group:${group.id}` : `project:${key}`
    return [settings.pinned.includes(id) ? "yes" : "no"]
  }
  return []
}

/** A row of All projects: a project (`key`), or a group (`key` `null`) with its listed projects as `subRows`. */
export type ProjectRow = {
  /** The entry's ID, or `<group's ID>/<project's key>` for a group's project. */
  id: string
  entry: Entry
  key: string | null
  /** The projects it counts: its own key, or the group's listed ones. */
  keys: string[]
  subRows: ProjectRow[]
}

/** The rows of All projects: each entry with the projects it lists (`keys`), a group's as its sub-rows. */
export const projectTree = (entries: readonly { e: Entry; keys: readonly string[] }[]): ProjectRow[] =>
  entries.map(({ e, keys }) =>
    e.kind === "group"
      ? {
          id: e.id,
          entry: e,
          key: null,
          keys: [...keys],
          subRows: keys.map((k) => ({ id: `${e.id}/${k}`, entry: e, key: k, keys: [k], subRows: [] })),
        }
      : { id: e.id, entry: e, key: e.keys[0] as string, keys: [...keys], subRows: [] },
  )
