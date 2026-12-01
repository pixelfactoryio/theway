/** Finding a prompt of the prompts list in a workflow's context. Pure: the server and the client import it. */

/** The prompt of `name` in a workflow's context: its project's own when it has one, else the global one. */
export function findPrompt<P extends { name: string; project: string | null }>(
  prompts: readonly P[],
  project: string | null,
  name: string,
): P | null {
  return (
    (project !== null ? prompts.find((p) => p.name === name && p.project === project) : undefined) ??
    prompts.find((p) => p.name === name && p.project === null) ??
    null
  )
}
