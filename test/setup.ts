/** Test preload: every spawned binary that inherits `process.env` sees an empty Claude home, never the developer's. */
import { mkdtempSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

process.env.CLAUDE_CONFIG_DIR = mkdtempSync(join(tmpdir(), "theway-claude-"))
