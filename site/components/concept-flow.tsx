import { ArrowDown, ArrowRight, RotateCcw } from 'lucide-react';
import type { ReactNode } from 'react';

/*
 * The docs introduction's diagram: a request becomes a change through /theway:engineering, and a change goes through a
 * workflow's steps through /theway:workflow; each box names the command that produces it. Stacked below 640px, one row
 * from 640px.
 */

function Box({ title, via, children }: { title: string; via?: string; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-fd-border bg-fd-card p-3 sm:h-full">
      <div className="text-sm font-semibold text-fd-foreground">{title}</div>
      {via ? <div className="mt-0.5 font-mono text-xs text-fd-muted-foreground">{via}</div> : null}
      <div className="mt-1.5 text-[0.8125rem] leading-5 text-fd-muted-foreground">{children}</div>
    </div>
  );
}

function Hop() {
  return (
    <div className="flex justify-center py-1.5 text-fd-muted-foreground sm:self-center sm:px-1.5 sm:py-0">
      <ArrowDown aria-hidden className="size-4 sm:hidden" />
      <ArrowRight aria-hidden className="hidden size-4 sm:block" />
    </div>
  );
}

function StepChip({ children }: { children: ReactNode }) {
  return (
    <span className="rounded-md border border-fd-border bg-fd-background px-1.5 py-0.5 font-mono text-xs text-fd-foreground">
      {children}
    </span>
  );
}

export function ConceptFlow() {
  return (
    <figure
      className="not-prose my-8 grid grid-cols-1 sm:grid-cols-[minmax(0,0.8fr)_auto_minmax(0,1fr)_auto_minmax(0,1.4fr)] sm:items-stretch"
      aria-label="A request becomes a change through /theway:engineering; the change goes through a workflow's steps through /theway:workflow."
    >
      <Box title="Request">What to build or fix, in plain words.</Box>
      <Hop />
      <Box title="Change" via="/theway:engineering">
        Spec: decisions, reasons, risks (TAMM).
        <br />
        Tasks, in order.
      </Box>
      <Hop />
      <Box title="Workflow" via="/theway:workflow">
        <span className="flex flex-wrap items-center gap-1">
          <StepChip>implement</StepChip>
          <ArrowRight aria-hidden className="size-3" />
          <StepChip>review ×2</StepChip>
          <ArrowRight aria-hidden className="size-3" />
          <StepChip>triage</StepChip>
        </span>
        <span className="mt-1.5 block">
          Each step runs a prompt. <span className="font-mono text-xs">pass</span>: next step.{' '}
          <span className="font-mono text-xs">fail</span>: fix, then run again{' '}
          <RotateCcw aria-hidden className="inline size-3 align-[-2px]" />
        </span>
      </Box>
    </figure>
  );
}
