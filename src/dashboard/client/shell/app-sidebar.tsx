import { cn } from "cn"
import {
  ChevronDownIcon,
  CircleHelpIcon,
  FileTextIcon,
  LayoutGridIcon,
  type LucideIcon,
  SearchIcon,
  SquarePenIcon,
  WorkflowIcon,
} from "lucide-react"
import type { ReactNode } from "react"
import { Link, useLocation } from "wouter"

import { Logo } from "@/shell/logo"
import { Button, buttonVariants } from "@/components/ui/button"
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  SidebarTrigger,
  useSidebar,
} from "@/components/ui/sidebar"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { version } from "@/data/api"
import { useProjects, usePrompts, useWorkflows } from "@/data/queries"
import { GROUP_OPEN } from "@/lib/preferences"
import { routeOf, to } from "@/lib/routes"
import { useDialog } from "@/shell/dialogs"
import { MOD } from "@/shell/platform"
import { useSearchOpen } from "@/shell/search"
import { useStored } from "@/shell/storage"
import { Shortcut } from "@/shell/shortcut"
import { SettingsMenu } from "@/shell/theme"

const DOCS = "https://pixelfactoryio.github.io/theway/docs/cli/#dashboard"

/**
 * A sidebar row: 28px, the sidebar's ink (a step under the content's), `text-sm` (15px) at 400 whether chosen or not; the chosen
 * one on the blue tint in the ink, its icon blue.
 */
const ROW =
  "h-7 gap-2 px-2 font-normal text-sidebar-foreground hover:bg-sidebar-accent data-active:bg-selected data-active:font-medium data-active:text-foreground"

/** A row's count: `text-xs` (14px), the secondary ink, tabular, ending on the row's right edge. */
const COUNT = "ml-auto shrink-0 text-xs text-muted-foreground tabular-nums group-data-[collapsible=icon]:hidden"

/** A row's 16px icon in the secondary ink, blue on the chosen row. */
function RowIcon({ Icon }: { Icon: LucideIcon }) {
  return (
    <Icon
      aria-hidden="true"
      className="size-4 shrink-0 text-muted-foreground group-data-active/menu-button:text-sidebar-primary"
    />
  )
}

/** A sidebar row that opens a page: its icon, its label, and its value at the right. */
function Row({
  href,
  active,
  Icon,
  label,
  value,
  title,
}: {
  href: string
  active: boolean
  Icon: LucideIcon
  label: string
  value: ReactNode
  title?: string
}) {
  return (
    <SidebarMenuItem data-nav-item="">
      <SidebarMenuButton
        render={<Link href={href} />}
        isActive={active}
        aria-current={active ? "page" : undefined}
        tooltip={label}
        title={title}
        className={ROW}
      >
        <RowIcon Icon={Icon} />
        <span className="min-w-0 flex-1 truncate">{label}</span>
        <span className={COUNT}>{value}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  )
}

/**
 * The workspace row: theway's mark and name, then Search and New (New workflow, New prompt), the two ways in that
 * stand on every page. In the icon rail, the mark alone.
 */
function Workspace() {
  const { setOpen } = useSearchOpen()
  const { open: openDialog } = useDialog()
  return (
    <div className="flex h-9 items-center gap-1 pr-0.5 pl-2 group-data-[collapsible=icon]:w-8 group-data-[collapsible=icon]:justify-center group-data-[collapsible=icon]:px-0">
      <Logo className="min-w-0 flex-1 group-data-[collapsible=icon]:flex-none" />
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Search"
              className="text-muted-foreground group-data-[collapsible=icon]:hidden"
              onClick={() => setOpen(true)}
            />
          }
        >
          <SearchIcon aria-hidden="true" />
        </TooltipTrigger>
        <TooltipContent>
          Search <Shortcut keys={[MOD, "K"]} />
        </TooltipContent>
      </Tooltip>
      <DropdownMenu>
        <Tooltip>
          <TooltipTrigger
            render={
              <DropdownMenuTrigger
                render={
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="New"
                    className="text-muted-foreground group-data-[collapsible=icon]:hidden"
                  />
                }
              />
            }
          >
            <SquarePenIcon aria-hidden="true" />
          </TooltipTrigger>
          <TooltipContent>New</TooltipContent>
        </Tooltip>
        <DropdownMenuContent align="end" className="w-44">
          <DropdownMenuItem onClick={() => openDialog("new-workflow")}>
            <WorkflowIcon aria-hidden="true" />
            New workflow
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => openDialog("new-prompt")}>
            <FileTextIcon aria-hidden="true" />
            New prompt
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}

/** Search. */
function Entries() {
  const { setOpen } = useSearchOpen()
  return (
    <SidebarMenu className="gap-px">
      <SidebarMenuItem>
        <SidebarMenuButton onClick={() => setOpen(true)} tooltip="Search" className={ROW}>
          <RowIcon Icon={SearchIcon} />
          <span>Search</span>
          <Shortcut keys={[MOD, "K"]} className="ml-auto group-data-[collapsible=icon]:hidden" />
        </SidebarMenuButton>
      </SidebarMenuItem>
    </SidebarMenu>
  )
}

/**
 * A section of the sidebar: its label with a small caret that folds it, kept per browser under `id`. In the icon rail
 * a section is always open: its label is hidden there.
 */
function Section({ id, label, children }: { id: string; label: string; children: ReactNode }) {
  const [chosen, setChosen] = useStored(`theway-sidebar-section:${id}`, GROUP_OPEN)
  const { state, isMobile } = useSidebar()
  const rail = state === "collapsed" && !isMobile
  const open = rail || chosen !== false
  return (
    <Collapsible open={open} onOpenChange={(next) => setChosen(next)} render={<SidebarGroup className="px-2 py-0" />}>
      <SidebarGroupLabel
        render={<CollapsibleTrigger />}
        className="mt-3 h-7 w-fit gap-1 px-2 text-xs font-medium text-muted-foreground hover:text-foreground"
      >
        {label}
        <ChevronDownIcon aria-hidden="true" className={cn("size-3! transition-transform", !open && "-rotate-90")} />
      </SidebarGroupLabel>
      {/* In the icon rail, where the label is hidden, a hairline parts the section from the one above. */}
      <span aria-hidden="true" className="mx-2 my-2 hidden h-px bg-border group-data-[collapsible=icon]:block" />
      <CollapsibleContent>{children}</CollapsibleContent>
    </Collapsible>
  )
}

/** All projects. */
function Places() {
  const projects = useProjects()
  const [location] = useLocation()
  return (
    <>
      <SidebarGroup className="px-2 pt-1 pb-0">
        <SidebarMenu className="gap-px">
          <Row
            href={to.projects()}
            active={routeOf(location).name === "projects"}
            Icon={LayoutGridIcon}
            label="All projects"
            value={projects.data?.projects.length ?? ""}
          />
        </SidebarMenu>
      </SidebarGroup>
    </>
  )
}

/** The home's workflows and prompts, each with its count; a red dot before the count when a file has errors. */
function Library() {
  const workflows = useWorkflows().data?.workflows
  const prompts = usePrompts().data?.prompts
  const [location] = useLocation()
  const rows = [
    {
      label: "Workflows",
      href: to.workflows(),
      Icon: WorkflowIcon,
      list: workflows,
      active: routeOf(location).name === "workflows",
    },
    {
      label: "Prompts",
      href: to.prompts(),
      Icon: FileTextIcon,
      list: prompts,
      active: routeOf(location).name === "prompts",
    },
  ]
  return (
    <Section id="library" label="Library">
      <SidebarMenu className="gap-px">
        {rows.map((row) => {
          const broken = row.list?.filter((f) => f.errors.length > 0).length ?? 0
          return (
            <Row
              key={row.label}
              href={row.href}
              active={row.active}
              Icon={row.Icon}
              label={row.label}
              value={
                <span className="inline-flex items-center gap-2">
                  {broken > 0 ? (
                    <span
                      role="img"
                      aria-label={`${broken} with errors`}
                      className="size-1.5 rounded-full bg-destructive"
                    />
                  ) : null}
                  {row.list?.length ?? ""}
                </span>
              }
              title={broken > 0 ? `${row.label}: ${broken} with errors` : row.label}
            />
          )
        })}
      </SidebarMenu>
    </Section>
  )
}

/**
 * The collapsed sidebar's edge (`SidebarRail`): the 8px between the rail's icons and the work area, a button that
 * expands the sidebar, its 2px line in the sidebar's border ink on hover.
 */
const SIDEBAR_RAIL = "left-10 w-2 group-data-[side=left]:right-auto ltr:translate-x-0"

/**
 * The sidebar, on the app's ground with no border: the workspace row (Search, New); Search; All projects; the
 * Library; the version, Documentation, Settings and the button that folds it. Cmd/Ctrl+B, that button or a click on its edge folds it to a rail of icons, whose
 * edge (`SidebarRail`, out of the tab order) expands it on a click; below 768px it opens over the page.
 */
export function AppSidebar() {
  const { state, isMobile } = useSidebar()
  const shown = version()
  return (
    <Sidebar collapsible="icon" variant="inset">
      <SidebarHeader className="gap-2 p-0">
        <Workspace />
        <Entries />
      </SidebarHeader>
      <SidebarContent role="navigation" aria-label="Projects and library" data-nav-list="" className="-mx-2 gap-0">
        <Places />
        <Library />
      </SidebarContent>
      <SidebarFooter className="flex-row items-center gap-1 p-0 pl-2 group-data-[collapsible=icon]:w-8 group-data-[collapsible=icon]:flex-col group-data-[collapsible=icon]:pl-0">
        <span className="truncate text-xs text-muted-foreground group-data-[collapsible=icon]:hidden">
          {shown !== "" ? `theway ${shown}` : "theway"}
        </span>
        <span className="flex-1 group-data-[collapsible=icon]:hidden" />
        <Tooltip>
          <TooltipTrigger
            render={
              <a
                href={DOCS}
                target="_blank"
                rel="noopener noreferrer"
                aria-label="Documentation"
                className={cn(buttonVariants({ variant: "ghost", size: "icon-sm" }), "text-muted-foreground")}
              />
            }
          >
            <CircleHelpIcon className="size-4" aria-hidden="true" />
          </TooltipTrigger>
          <TooltipContent>Documentation</TooltipContent>
        </Tooltip>
        <SettingsMenu />
        <Tooltip>
          <TooltipTrigger render={<SidebarTrigger className="text-muted-foreground" />} />
          <TooltipContent>
            Show or hide the sidebar <Shortcut keys={[MOD, "B"]} />
          </TooltipContent>
        </Tooltip>
      </SidebarFooter>
      {state === "collapsed" && !isMobile ? (
        <SidebarRail aria-label="Expand the sidebar" className={SIDEBAR_RAIL} />
      ) : null}
    </Sidebar>
  )
}
