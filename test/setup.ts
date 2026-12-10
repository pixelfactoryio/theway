/**
 * Test preload: every spawned binary that inherits `process.env` sees an empty Claude home, never the developer's; and
 * `plugin/workflows/theway-agents.js` is imported as a module whose default export is the script, so coverage counts it.
 */
import { mkdtempSync, readFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

process.env.CLAUDE_CONFIG_DIR = mkdtempSync(join(tmpdir(), "theway-claude-"))

// The script is a Workflow tool body (a top-level `return`): its first line becomes the head of a function of the
// tool's parameters, and a closing brace follows its last line. Its line numbers are unchanged.
Bun.plugin({
  name: "theway-agents",
  setup(build) {
    build.onLoad({ filter: /[\\/]plugin[\\/]workflows[\\/]theway-agents\.js$/ }, ({ path }) => {
      const text = readFileSync(path, "utf-8")
      const head = "export const meta = {"
      if (!text.startsWith(`${head}\n`)) throw new Error(`${path} does not start with ${head}`)
      return {
        contents: `export default async function (args, agent, parallel, log) { const meta = {${text.slice(head.length)}}\n`,
        loader: "js",
      }
    })
  },
})
