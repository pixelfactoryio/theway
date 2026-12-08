import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { parse } from "regexparam"
import { matchRoute } from "wouter"
import {
  decoded,
  leavesFile,
  linkHref,
  locationOf,
  pageOf,
  ROUTES,
  routeOf,
  type RouteName,
  to,
} from "../src/dashboard/client/lib/routes"

/** Parameter values a builder must carry through the router unchanged. A `%` followed by two hex digits is excluded. */
const SAMPLES = ["a-b", "a b", "a/b", "a?b", "a#b", "é", "a%b"]

const patternOf = (name: RouteName): string => ROUTES.find((r) => r.name === name)?.pattern as string

/** What the router does with an address: no trailing `?`, the path through `decodeURI`, matched with wouter's parser. */
function routed(pattern: string, address: string): Record<string, string | undefined> | null {
  expect(address.endsWith("?")).toBe(true)
  const [ok, params] = matchRoute(parse, pattern, decodeURI(address.slice(0, -1)))
  return ok ? decoded(params as Record<string, string | undefined>) : null
}

/** The parameters `keys` of `params`. */
const pick = (params: Record<string, string | undefined>, keys: string[]): Record<string, string | undefined> =>
  Object.fromEntries(keys.map((k) => [k, params[k]]))

/** Every builder with parameters, for one sample value: its address, its route, and the patterns it must match. */
const built = (s: string): { address: string; route: RouteName; checks: [string, Record<string, string>][] }[] => [
  {
    address: to.file("workflows", null, s, s),
    route: "workflowGlobal",
    checks: [[patternOf("workflowGlobal"), { name: s, tab: s }]],
  },
  {
    address: to.file("workflows", s, s),
    route: "workflowProject",
    checks: [[patternOf("workflowProject"), { key: s, name: s }]],
  },
  {
    address: to.file("prompts", null, s),
    route: "promptGlobal",
    checks: [[patternOf("promptGlobal"), { name: s }]],
  },
  {
    address: to.file("prompts", s, s, s),
    route: "promptProject",
    checks: [[patternOf("promptProject"), { key: s, name: s, tab: s }]],
  },
]

test("every builder's address matches its route through wouter, its parameters decoding to the values built", () => {
  for (const s of SAMPLES) {
    for (const { address, route, checks } of built(s)) {
      for (const [pattern, want] of checks) {
        const params = routed(pattern, address)
        expect([address, pattern, params === null ? null : pick(params, Object.keys(want))]).toEqual([
          address,
          pattern,
          want,
        ])
      }
      expect([address, routeOf(address).name]).toEqual([address, route])
    }
  }
})

test("the builders encode every parameter and end in their search part", () => {
  expect([to.projects(), to.workflows(), to.prompts()]).toEqual(["/projects?", "/workflows?", "/prompts?"])
  // A project's workflows: the Workflows list filtered on that project.
  expect(to.workflows("acme")).toBe("/workflows?applies=acme")
  expect(to.workflows("a b&c")).toBe("/workflows?applies=a%20b%26c")
  expect(routeOf(to.workflows("acme")).name).toBe("workflows")
  expect(to.file("workflows", null, "ship")).toBe("/workflows/global/ship?")
  expect(to.file("prompts", "-p", "review", "history")).toBe("/prompts/projects/-p/review/history?")
})

test("the static routes name their own route; any other address is the fallback", () => {
  expect(["/projects", "/workflows", "/prompts"].map((p) => routeOf(p).name)).toEqual([
    "projects",
    "workflows",
    "prompts",
  ])
  for (const path of ["/", "/acme", "/group/g1", "/acme/changes/add-foo", "/a/b/c/d/e/f"])
    expect([path, routeOf(path).name]).toEqual([path, "fallback"])
  // The fallback goes to the Workflows list.
  const app = readFileSync(join(import.meta.dirname, "..", "src", "dashboard", "client", "app.tsx"), "utf-8")
  expect(app).toContain("fallback: () => <Redirect to={to.workflows()} replace />")
})

test("pageOf of every builder's address", () => {
  const cases: [string, ReturnType<typeof pageOf>][] = [
    [to.projects(), null],
    [to.workflows(), null],
    [to.workflows("-p"), null],
    [to.prompts(), null],
    ["/-p/changes/add-a?", null],
    [to.file("workflows", null, "x"), { kind: "file", fileKind: "workflows", project: null, name: "x" }],
    [to.file("workflows", "-p", "x", "yaml"), { kind: "file", fileKind: "workflows", project: "-p", name: "x" }],
    [to.file("prompts", null, "x", "history"), { kind: "file", fileKind: "prompts", project: null, name: "x" }],
    [to.file("prompts", "-p", "x"), { kind: "file", fileKind: "prompts", project: "-p", name: "x" }],
  ]
  for (const [address, page] of cases) {
    expect([address, pageOf(address)]).toEqual([address, page])
  }
  for (const s of SAMPLES) {
    expect(pageOf(to.file("prompts", s, s, s))).toEqual({ kind: "file", fileKind: "prompts", project: s, name: s })
  }
})

test("an address's location is the decodeURI of its path", () => {
  for (const s of SAMPLES) {
    for (const { address } of built(s)) {
      expect(locationOf(address)).toBe(decodeURI(address.slice(0, -1)))
      expect(locationOf(`#${address}`)).toBe(decodeURI(address.slice(0, -1)))
    }
  }
})

test("a target leaves a file page when its kind, its global or projects/<key> part, or its name differs", () => {
  const page = { fileKind: "workflows" as const, project: "a", name: "x" }
  for (const same of [
    "/workflows/projects/a/x",
    "/workflows/projects/a/x/yaml",
    "/workflows/projects/a/x/history?q=1",
    "/workflows/projects/a/x?",
  ]) {
    expect([same, leavesFile(page, same)]).toEqual([same, false])
  }
  for (const other of [
    "/workflows/projects/b/x",
    "/workflows/global/x",
    "/prompts/projects/a/x",
    "/workflows/projects/a/y",
    "/workflows?",
    "/",
    "/a/changes",
  ]) {
    expect([other, leavesFile(page, other)]).toEqual([other, true])
  }
  expect(leavesFile({ fileKind: "prompts", project: null, name: "x" }, "/prompts/global/x/preview")).toBe(false)
  expect(pageOf("/prompts/global/x/history")).toEqual({ kind: "file", fileKind: "prompts", project: null, name: "x" })
  expect(pageOf("/prompts")).toBeNull()
})

test("a link's href is the address its click goes to: the search part before the hash, none when it is empty", () => {
  expect(linkHref(to.file("prompts", null, "change"), "/")).toBe("/#/prompts/global/change")
  expect(linkHref(to.workflows(), "/")).toBe("/#/workflows")
  expect(linkHref(to.workflows("-k"), "/")).toBe("/?applies=-k#/workflows")
  expect(linkHref(to.file("workflows", "-k", "ship"), "/app/")).toBe("/app/#/workflows/projects/-k/ship")
  expect(linkHref("#/prompts?", "/")).toBe("/#/prompts")
  // The page it opens is the one the router matches: the hash path, decoded.
  expect(
    routeOf(new URL(linkHref(to.file("prompts", "a b", "x"), "/"), "http://localhost").hash.slice(1)).params,
  ).toEqual({ key: "a b", name: "x" })
})
