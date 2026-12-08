import { type ReactNode } from "react"

import { useProjects } from "@/data/queries"
import { type Project } from "@/lib/projects"
import { PageLoadError } from "@/shell/load-error"
import { StateLoading } from "@/shell/state"

/**
 * What a page shows while the projects load (the one loading line, after 400ms) or after they failed: `null` once they
 * are known.
 */
export function useProjectsGate(): { projects: Project[] | null; gate: ReactNode } {
  const query = useProjects()
  if (query.isPending) return { projects: null, gate: <StateLoading size="page" /> }
  if (query.isError)
    return {
      projects: null,
      gate: <PageLoadError what="the projects" error={query.error} retry={() => void query.refetch()} />,
    }
  return { projects: query.data?.projects ?? null, gate: null }
}

/** A list page's scrolling body under its filter bar, the panel's full width. */
export function ScrollBody({ children }: { children: ReactNode }) {
  return (
    <div data-scroll-root className="min-h-0 flex-1 overflow-y-auto">
      {children}
    </div>
  )
}
