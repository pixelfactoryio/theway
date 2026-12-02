import { ArrowDown, ArrowRight, RotateCcw } from 'lucide-react';
import Link from 'next/link';
import type { ReactNode } from 'react';

/*
 * The docs introduction's diagram: the workflow loop. A workflow lists steps, a step runs a prompt, and its result
 * decides what runs next. Each box's title links to its concept. Stacked below 640px, one row from 640px.
 */

function Box({ title, href, via, children }: { title: string; href: string; via?: string; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-fd-border bg-fd-card p-3 sm:h-full">
      <Link href={href} className="text-sm font-semibold text-fd-primary underline underline-offset-4">
        {title}
      </Link>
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

function Outcome({ result, children }: { result: string; children: ReactNode }) {
  return (
    <span className="flex items-baseline gap-2">
      <span className="w-12 shrink-0 font-mono text-xs text-fd-foreground">{result}</span>
      <span>{children}</span>
    </span>
  );
}

export function ConceptFlow() {
  return (
    <figure
      className="not-prose my-8 grid grid-cols-1 sm:grid-cols-[minmax(0,1.1fr)_auto_minmax(0,0.9fr)_auto_minmax(0,1.2fr)] sm:items-stretch"
      aria-label="A workflow lists steps; each step runs a prompt; pass runs the next step, fail runs the step's fix then the step again, blocked stops the run."
    >
      <Box title="Workflow" href="/docs/concepts/workflows/" via="a YAML file">
        <span className="flex flex-wrap items-center gap-1">
          <StepChip>implement</StepChip>
          <ArrowRight aria-hidden className="size-3" />
          <StepChip>review</StepChip>
          <ArrowRight aria-hidden className="size-3" />
          <StepChip>open-pr</StepChip>
        </span>
        <span className="mt-1.5 block">Steps, in order.</span>
      </Box>
      <Hop />
      <Box title="Step" href="/docs/concepts/workflows/#steps" via="a Markdown prompt">
        Runs in your session, or through an agent on the model it names.
      </Box>
      <Hop />
      <Box title="Result" href="/docs/concepts/workflows/#pass-fail-blocked">
        <span className="flex flex-col gap-0.5">
          <Outcome result="pass">the next step</Outcome>
          <Outcome result="fail">
            its fix, then the step{' '}
            <span className="whitespace-nowrap">
              again <RotateCcw aria-hidden className="inline size-3 align-[-2px]" />
            </span>
          </Outcome>
          <Outcome result="blocked">the run stops and reports</Outcome>
        </span>
      </Box>
    </figure>
  );
}
