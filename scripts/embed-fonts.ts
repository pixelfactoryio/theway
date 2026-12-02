/**
 * Copies the OFL-1.1 licences of the dashboard's fonts (Inter for the interface, Geist Mono for code), which the binary
 * embeds, into `dist/licenses/`, which the npm package ships. Run first in `build`.
 */
import { copyFileSync, mkdirSync } from "node:fs"
import { join } from "node:path"

const ROOT = join(import.meta.dirname, "..")
const LICENSES = join(ROOT, "dist", "licenses")

/** The fontsource package of each font; its licence is `<pkg>-OFL.txt` in `dist/licenses/`. */
const FONTS = ["geist-mono", "inter"] as const

mkdirSync(LICENSES, { recursive: true })
for (const pkg of FONTS) {
  copyFileSync(join(ROOT, "node_modules", "@fontsource-variable", pkg, "LICENSE"), join(LICENSES, `${pkg}-OFL.txt`))
}
