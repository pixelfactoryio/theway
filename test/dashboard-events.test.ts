import { afterEach, expect, test } from "bun:test"
import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { dashboardOf, physical, put, stopDashboards } from "./helpers"

const temps: string[] = []

afterEach(async () => {
  await stopDashboards()
  for (const d of temps.splice(0)) rmSync(d, { recursive: true, force: true })
})

const CHANGE_YAML = "version: theway.change/v1beta1\ndescription: Add a\ntasks:\n  - text: Write it\n"

/** Reads `body` until its text holds `wanted`, for at most `ms`; whether it did. */
async function readUntil(body: ReadableStream<Uint8Array>, wanted: string, ms: number): Promise<boolean> {
  const reader = body.getReader()
  const decoder = new TextDecoder()
  let text = ""
  let timer: ReturnType<typeof setTimeout> | undefined
  const late = new Promise<false>((done) => (timer = setTimeout(() => done(false), ms)))
  const read = (async () => {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) return false
      text += decoder.decode(value, { stream: true })
      if (text.includes(wanted)) return true
    }
  })()
  try {
    return await Promise.race([read, late])
  } finally {
    clearTimeout(timer)
    await reader.cancel()
  }
}

test("GET /api/events sends changed once a change's change.yaml is rewritten", async () => {
  const home = physical(mkdtempSync(join(tmpdir(), "theway-events-")))
  temps.push(home)
  const yaml = join(home, "projects", "-p", "changes", "add-a", "change.yaml")
  put(yaml, CHANGE_YAML)
  const dashboard = await dashboardOf(home)
  const res = await dashboard.request("/api/events")
  expect(res.status).toBe(200)
  expect(res.headers.get("content-type")).toBe("text/event-stream")
  expect(res.headers.get("cache-control")).toBe("no-store")
  writeFileSync(yaml, `${CHANGE_YAML}    done: true\n`)
  expect(await readUntil(res.body as ReadableStream<Uint8Array>, "event: changed\n", 5000)).toBe(true)
})
