import Link from 'next/link';
import type { Metadata } from 'next';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ReactNode } from 'react';
import { ArrowRight, FileCode2, RotateCcw, SquareTerminal } from 'lucide-react';
import { resolveLinkItems } from 'fumadocs-ui/layouts/shared';
import { DashboardShot } from '@/components/dashboard-shot';
import { InstallPill } from '@/components/install-pill';
import { WorkflowDemo } from '@/components/workflow-demo';
import { githubUrl } from '@/lib/layout.shared';
import { inlineCode } from '@/lib/inline-code';
import { column, installCommands, openGraphBase, pageUrl, tagline, title } from '@/lib/site';

export const metadata: Metadata = {
  alternates: { canonical: pageUrl('/') },
  openGraph: { ...openGraphBase, title, description: tagline, url: pageUrl('/') },
};

/* The GitHub mark the docs' sidebar draws (Fumadocs' link item for `githubUrl`). */
const githubMark = resolveLinkItems({ githubUrl }).find((item) => item.type === 'icon')?.icon;

/* The example every session crop on the page follows. */
const change = 'add-rate-limiting';

/* One line of a file crop: plain text, or a YAML key and its value. */
type Line = { text: string; key?: string; dim?: boolean };

/* One line of a session crop: the user's prompt, a tool call with its result, or the agent's message. */
type Entry =
  | { kind: 'prompt'; text: string }
  | { kind: 'tool'; name: string; args: string; result?: string }
  | { kind: 'report'; label: string; result: 'pass' | 'fail'; note?: string }
  | { kind: 'message'; text: string }
  | { kind: 'text'; text: string; dim?: boolean };

type Crop = { kind: 'file'; path: string; language: string; lines: Line[] } | { kind: 'session'; entries: Entry[] };

/* One run of the shipped agents workflow: the steps of the file crop above it, in the file's order. */
const run: Entry[] = [
  { kind: 'prompt', text: `/theway:workflow --workflow agents ${change}` },
  { kind: 'report', label: '1.branch', result: 'pass' },
  { kind: 'report', label: '2.implement', result: 'pass', note: '3 commits' },
  { kind: 'report', label: '3.review[prompts/conformance.md]', result: 'pass' },
  { kind: 'report', label: '3.review[prompts/correctness.md]', result: 'pass' },
  { kind: 'report', label: '4.triage', result: 'fail', note: '1 confirmed' },
  { kind: 'report', label: '4.fix-review', result: 'pass' },
  { kind: 'report', label: '4.triage (round 2)', result: 'pass' },
  { kind: 'report', label: '5.open-pr', result: 'pass', note: 'PR #42' },
  { kind: 'report', label: '6.ci', result: 'pass' },
  { kind: 'message', text: 'PR #42 is open and CI passes.' },
];

/* The three results of a step, each with its one consequence. */
const results: [string, string][] = [
  ['pass', 'the next step runs'],
  ['fail', 'the step’s fix runs, then the step again; with no fix, the run fails'],
  ['blocked', 'the run stops and comes back to you'],
];

/* The shipped agents workflow, read at build time from the repository, so the crop is the real file. */
const agentsWorkflow: Line[] = readFileSync(join(process.cwd(), '..', 'test', 'fixtures', 'home', 'workflows', 'agents.yaml'), 'utf-8')
  .trimEnd()
  .split('\n')
  .map((line) => {
    const top = /^([a-z-]+):\s?(.*)$/.exec(line);
    return top ? { key: top[1], text: top[2] } : { text: line };
  });

/* The keys of a step, as the Workflows docs page lists them. */
const stepKeys: [string, string][] = [
  ['uses', 'the prompt the step runs'],
  ['with', "values for the prompt's inputs"],
  ['runs-on', 'session or agents'],
  ['model', 'opus, sonnet or haiku'],
  ['matrix', 'one run of the step per value'],
  ['on-fail', 'the fix that runs when the step fails'],
  ['tries', 'how many times on-fail runs, at most'],
];

/* The review loop of the agents workflow (test/fixtures/home/workflows/agents.yaml), on the full-change example. */
type LoopStep = { who: string; text: string; repeat?: string; crop: Crop };

const loop: LoopStep[] = [
  {
    who: 'prompts/review.md',
    text: 'Two agents review the diff, one against `spec.md`, one for correctness. A review answers `pass` and puts its findings in its report.',
    crop: {
      kind: 'session',
      entries: [
        { kind: 'report', label: '3.review[prompts/conformance.md]', result: 'pass', note: '1 finding' },
        { kind: 'text', text: 'src/app.js: close() does not clear the sweep timer. spec.md, Memory bound: "cleared on server close".' },
        { kind: 'report', label: '3.review[prompts/correctness.md]', result: 'pass', note: '1 finding' },
        { kind: 'text', text: 'src/app.js: the 429 body differs from the 404 body.' },
      ],
    },
  },
  {
    who: 'prompts/triage.md',
    text: 'An agent checks each finding against the code and `spec.md`. The step fails when a finding is confirmed.',
    crop: {
      kind: 'session',
      entries: [
        { kind: 'report', label: '4.triage', result: 'fail', note: '1 confirmed' },
        { kind: 'text', text: '0 confirmed: no clearInterval on close.' },
        { kind: 'text', text: '1 false_positive: both bodies are JSON {"error": ...}.', dim: true },
      ],
    },
  },
  {
    who: 'prompts/fix-review.md',
    text: 'An agent fixes the confirmed findings and commits on the feature branch.',
    repeat: 'triage runs once more',
    crop: {
      kind: 'session',
      entries: [
        { kind: 'report', label: '4.fix-review', result: 'pass', note: '1 commit' },
        { kind: 'report', label: '4.triage (round 2)', result: 'pass' },
        { kind: 'text', text: '0 resolved: close() clears the sweep timer.' },
      ],
    },
  },
];

/* The other parts of a workflow, each with the docs section or the example that shows it. */
const more: [string, string, string][] = [
  [
    'Session or agents',
    'A step is done by Claude in your session, or by a separate agent on the model you choose.',
    '/docs/concepts/steps/#session-or-agents',
  ],
  [
    'Matrix',
    'One step run several times, once per value in a list you give it. Through agents, the runs go in parallel.',
    '/docs/examples/workflow/#matrix',
  ],
  ['Inputs', 'What you give a workflow when you run it, such as the file to test.', '/docs/concepts/workflows/#inputs'],
  ['Reports', 'What a step says when it ends. Every later step reads it.', '/docs/concepts/results/#reports'],
  [
    'One project',
    'A project’s own version of a workflow or a prompt replaces the general one.',
    '/docs/examples/own-workflow/#for-one-project',
  ],
];

/* The four workflows theway ships, each with the docs page that shows a run of it. */
const shipped: [string, string, string][] = [
  [
    'engineering',
    'Claude writes a spec and its ordered tasks from your request, and two critic agents review them.',
    '/docs/commands/engineering/',
  ],
  ['engineering-light', 'The same for a small change with nothing to decide, with a short spec and one critic.', '/docs/examples/light-fix/'],
  ['develop', 'Claude does the tasks in your session and commits nothing.', '/docs/examples/full-change/'],
  [
    'agents',
    'Agents do the tasks on a branch, review the diff, open the pull request and fix failed checks.',
    '/docs/examples/workflow/',
  ],
];

const examples: [string, string, string][] = [
  ['A workflow of your own', 'Three prompts, the workflow, its check and a run.', '/docs/examples/own-workflow/'],
  ['A failed step and its fix', '`matrix`, `on-fail` and `tries` in a run of `agents`.', '/docs/examples/workflow/'],
  ['A blocked run', 'A step that needs your decision stops the run.', '/docs/examples/escalation/'],
];

const docs: [string, string, string][] = [
  ['Installation', 'Install, update, pin a version, uninstall.', '/docs/installation/'],
  ['Workflows', 'How to write a workflow.', '/docs/concepts/workflows/'],
  ['CLI', 'Every `theway` command, with its output and errors.', '/docs/cli/'],
];

const h2 = 'text-balance text-title font-semibold tracking-display';
const button = 'inline-flex h-10 items-center justify-center gap-2 rounded-lg px-4 text-ui font-medium transition-colors';
const window = 'overflow-hidden rounded-xl border border-line bg-panel shadow-panel';
/* Code in the ink: the fact rows' values. */
const codeInk = '[&_code]:font-mono [&_code]:text-code [&_code]:text-ink';
/* Inline code in running text: the docs' surface, the ink at 7% with 4px corners and 2px across. */
const prose = `${codeInk} [&_code]:rounded-[4px] [&_code]:bg-[color-mix(in_oklab,var(--foreground)_7%,transparent)] [&_code]:px-0.5 [&_code]:box-decoration-clone`;
/* Running text keeps one measure per size: about 74 characters of the 17px lead, 75 of the 15px text. */
const leadMeasure = 'max-w-[36rem]';
const textMeasure = 'max-w-[33rem]';
/* Long lines of a crop (paths, tool output) wrap anywhere inside the panel, as Claude Code wraps them. */
const wrap = 'min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]';

/* A crop's header: the file or the session it shows, as the dashboard's 40px header. */
function CropHeader({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <div className="flex h-10 items-center gap-2 border-b border-line px-4 text-code text-dim">
      {icon}
      <span className="min-w-0 truncate font-mono">{children}</span>
    </div>
  );
}

function FileCrop({ crop }: { crop: Extract<Crop, { kind: 'file' }> }) {
  return (
    <figure className={window}>
      <CropHeader icon={<FileCode2 aria-hidden="true" className="size-4 shrink-0" />}>
        {crop.path.split('/').slice(-2).join('/')}
      </CropHeader>
      <div className="py-3 font-mono text-code">
        {crop.lines.map((line, i) => (
          <div key={i} className="flex">
            <span aria-hidden="true" className="w-11 shrink-0 select-none pr-4 text-right text-dim">
              {i + 1}
            </span>
            {line.key ? (
              <span className={wrap}>
                <span className="text-(--code-property)">{line.key}</span>
                <span className="text-dim">:</span> {line.text}
              </span>
            ) : (
              <span className={`${wrap} ${line.dim ? 'text-dim' : ''}`}>{line.text}</span>
            )}
          </div>
        ))}
      </div>
      <figcaption className="flex h-7 items-center gap-3 border-t border-line px-4 text-code text-dim">
        <span className="font-mono">{crop.path.split('/').pop()}</span>
        <span>{crop.language}</span>
        <span>{crop.lines.length} lines</span>
      </figcaption>
    </figure>
  );
}

function SessionCrop({ entries }: { entries: Entry[] }) {
  return (
    <figure className={`terminal ${window}`}>
      <CropHeader icon={<SquareTerminal aria-hidden="true" className="size-4 shrink-0" />}>claude — my-api</CropHeader>
      <div className="flex flex-col gap-1.5 py-4 font-mono text-code">
        {entries.map((entry, i) => {
          switch (entry.kind) {
            case 'prompt':
              return (
                <div key={i} className="mx-3 mb-1.5 rounded-md bg-band px-3 py-1.5">
                  <span className="text-dim">&gt; </span>
                  {entry.text}
                </div>
              );
            case 'tool':
              return (
                <div key={i} className="px-4">
                  <div className={wrap}>
                    <span className="text-success">● </span>
                    <span className="font-medium">{entry.name}</span>
                    <span className="text-dim">({entry.args})</span>
                  </div>
                  {entry.result ? (
                    <div className="flex pl-4 text-dim">
                      <span className="shrink-0 whitespace-pre">⎿ </span>
                      <span className={wrap}>{entry.result}</span>
                    </div>
                  ) : null}
                </div>
              );
            case 'report':
              return (
                <div key={i} className="flex gap-3 px-4">
                  <span className={`flex-1 ${wrap}`}>{entry.label}</span>
                  {entry.note ? <span className="hidden text-dim sm:inline">{entry.note}</span> : null}
                  <span className={`w-10 text-right ${entry.result === 'pass' ? 'text-success' : 'text-(--destructive)'}`}>
                    {entry.result}
                  </span>
                </div>
              );
            case 'text':
              return (
                <div key={i} className={`flex px-4 ${entry.dim ? 'text-dim' : ''}`}>
                  <span className="shrink-0 whitespace-pre text-dim">- </span>
                  <span className={wrap}>{entry.text}</span>
                </div>
              );
            case 'message':
              return (
                <div key={i} className="mt-1.5 px-4">
                  <span className="text-dim">● </span>
                  {entry.text}
                </div>
              );
          }
        })}
      </div>
    </figure>
  );
}

/*
 * Key/value rows under a section's text: the key on one line at the left, the value at the right, wrapping.
 * The keys are in the secondary ink with the values' code in the ink, or (`monoKeys`) mono in the ink over values in the
 * secondary ink.
 */
function FactRows({ rows, monoKeys = false }: { rows: [string, ReactNode][]; monoKeys?: boolean }) {
  return (
    <dl className="mt-6 divide-y divide-line border-y border-line text-[14px]">
      {rows.map(([key, value]) => (
        <div key={key} className="flex items-baseline justify-between gap-4 py-2.5">
          <dt className={`shrink-0 whitespace-nowrap ${monoKeys ? 'font-mono text-code' : 'text-dim'}`}>{key}</dt>
          <dd className={`text-right ${monoKeys ? 'text-dim' : codeInk}`}>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/* A list of links as the dashboard's rows: one line each on the panel, the name, its description, an arrow. */
function LinkRows({ rows, mono = false, wide = false }: { rows: [string, string, string][]; mono?: boolean; wide?: boolean }) {
  return (
    <ul className="overflow-hidden rounded-xl border border-line bg-panel shadow-panel">
      {rows.map(([name, description, href]) => (
        <li key={href} className="border-b border-rule last:border-b-0">
          <Link
            href={href}
            className="group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-hover focus-visible:-outline-offset-2 md:px-5"
          >
            <span className="flex min-w-0 flex-1 flex-col gap-0.5 sm:flex-row sm:items-baseline sm:gap-4">
              <span className={`shrink-0 ${wide ? 'sm:w-52' : 'sm:w-44'} ${mono ? 'font-mono text-code' : 'text-ui font-medium'}`}>{name}</span>
              <span className={`text-pretty text-[14px] text-dim ${prose}`}>{inlineCode(description)}</span>
            </span>
            <ArrowRight
              aria-hidden="true"
              className="size-4 shrink-0 text-dim transition-transform group-hover:translate-x-0.5 group-hover:text-ink"
            />
          </Link>
        </li>
      ))}
    </ul>
  );
}

export default function HomePage() {
  return (
    <div className="flex flex-1 flex-col">
      {/* Everything on the centre line from 768px, the demo across the column below */}
      <section aria-labelledby="hero" className={`${column} pt-12 md:pt-20`}>
        <div className="mx-auto flex max-w-[54rem] flex-col md:items-center md:text-center">
          <h1 id="hero" className="text-pretty text-display-sm font-semibold tracking-display md:text-balance md:text-display">
            A Claude Code plugin for predictable runs and failure&nbsp;handling
          </h1>
          <p className={`mt-5 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
            Claude Code writes code fast, but it follows a process only when you drive it. In every session you ask
            for the spec, then the review, then the CI fix, and a step you forget does not happen. With theway, you
            write that process as a workflow and Claude Code follows it. Every run goes through the same steps in the
            same order, and a failed step is handled the way you decided.
          </p>
          <InstallPill commands={installCommands} className="mt-8 w-full text-left" />
          <div className="mt-6 grid w-full gap-2.5 sm:flex sm:w-auto sm:gap-3">
            <Link href="/docs/" className={`${button} bg-action text-white hover:bg-action/90`}>
              Read the docs
            </Link>
            <Link href="/docs/concepts/workflows/" className={`${button} border border-line bg-panel hover:bg-hover`}>
              Write a workflow
            </Link>
          </div>
        </div>
        <figure className="mt-12 md:mt-14">
          <WorkflowDemo />
        </figure>
      </section>

      <section aria-labelledby="workflows" className={`${column} pt-24 md:pt-36`}>
        <h2 id="workflows" className={h2}>
          Workflows
        </h2>
        <p className={`mt-3 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
          A workflow is your development process, for Claude Code to follow. It decides which steps there are and in
          what order, who does each step, what happens when a step fails, and when the run stops and comes back to
          you.
        </p>
        <div className="mt-12 grid gap-8 md:mt-16 lg:grid-cols-12 lg:gap-12">
          <div className={`flex flex-col ${textMeasure} lg:col-span-5 lg:pt-2`}>
            <p className={`text-pretty text-ui text-dim ${prose}`}>
              This is <code>agents</code>, one of the workflows that ship with theway.
            </p>
            <FactRows rows={stepKeys} monoKeys />
          </div>
          <div className="min-w-0 lg:col-span-7">
            <FileCrop crop={{ kind: 'file', path: '~/.theway/workflows/agents.yaml', language: 'YAML', lines: agentsWorkflow }} />
          </div>
        </div>
      </section>

      <section aria-labelledby="predictable" className={`${column} pt-24 md:pt-36`}>
        <h2 id="predictable" className={h2}>
          Predictable runs
        </h2>
        <p className={`mt-3 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
          Without a workflow, the process lives in the conversation. Claude decides at each moment what comes next, so
          it can skip a step, change the order or call the work done early. In a workflow, the order of the steps and
          what follows each result are fixed. They are not left to Claude’s judgment during the run.
        </p>
        <div className="mt-12 grid gap-8 md:mt-16 lg:grid-cols-12 lg:gap-12">
          <div className={`flex flex-col ${textMeasure} lg:col-span-5 lg:pt-2`}>
            <p className={`text-pretty text-ui text-dim ${prose}`}>
              This is a run of <code>agents</code>, started with <code>/theway:workflow</code>. It goes through the six
              steps of the workflow above, in their order.
            </p>
            <p className={`mt-4 text-pretty text-ui text-dim ${prose}`}>
              Each step is one narrow job that ends with one of three results, and each result has one consequence. For
              the steps done by agents, a script goes through them and decides what comes next, and the model does the
              work inside a step. A step in your session is done by Claude, which follows the same rules without the
              script.
            </p>
            <FactRows rows={results} monoKeys />
            <p className={`mt-6 text-pretty text-ui text-dim ${prose}`}>
              Before the first step, theway checks the workflow and every prompt it uses. A workflow with a mistake
              does not start.
            </p>
          </div>
          <div className="min-w-0 lg:col-span-7">
            <SessionCrop entries={run} />
          </div>
        </div>
      </section>

      <section aria-labelledby="loop" className={`${column} pt-24 md:pt-36`}>
        <h2 id="loop" className={h2}>
          Failure handling
        </h2>
        <p className={`mt-3 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
          Without a workflow, a failure in the middle of the process comes back to you. You read the output, ask for a
          fix, then ask for the step again. In a workflow, you name a fix and a number of tries for a step, and the run
          does that loop itself.
        </p>
        <p className={`mt-4 ${leadMeasure} text-pretty text-ui text-dim ${prose}`}>
          In <code>agents</code>, <code>triage</code> names <code>fix-review</code> as its fix, with one try. When the
          tries run out, the run ends as failed and tells you which step and why. Below are the review, the triage
          and its fix from the run above.
        </p>
        <ol className="mt-12 md:mt-16">
          {loop.map((step, i) => (
            <li key={i} className="relative grid grid-cols-[0.75rem_minmax(0,1fr)] gap-x-5 pb-14 last:pb-0 md:gap-x-8">
              {i < loop.length - 1 ? (
                <span aria-hidden="true" className="absolute bottom-0 left-[calc(0.375rem-0.5px)] top-5 w-px bg-line" />
              ) : null}
              <span
                aria-hidden="true"
                className="mt-1.5 size-3 rounded-full border-2 border-dim bg-ground"
              />
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                  <span className={`font-mono text-code font-medium ${wrap}`}>{step.who}</span>
                  {step.repeat ? (
                    <span className="inline-flex items-center gap-1.5 rounded-md border border-line px-2 py-0.5 text-[14px] text-dim">
                      <RotateCcw aria-hidden="true" className="size-4" />
                      {step.repeat}
                    </span>
                  ) : null}
                </div>
                <p className={`mt-2 ${textMeasure} text-pretty text-ui text-dim ${prose}`}>{inlineCode(step.text)}</p>
                <div className="mt-5 max-w-[48rem]">
                  {step.crop.kind === 'file' ? <FileCrop crop={step.crop} /> : <SessionCrop entries={step.crop.entries} />}
                </div>
              </div>
            </li>
          ))}
        </ol>
      </section>

      <section aria-labelledby="more" className={`${column} pt-24 md:pt-36`}>
        <h2 id="more" className={h2}>
          Also in a workflow
        </h2>
        <div className="mt-8">
          <LinkRows rows={more} />
        </div>
      </section>

      <section aria-labelledby="dashboard" className={`${column} pt-24 md:pt-36`}>
        <h2 id="dashboard" className={h2}>
          Workflow editor
        </h2>
        <p className={`mt-3 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
          Use the workflow editor to read and change a workflow as a picture of its steps. You add, remove or reorder
          steps, choose who does each one and attach a fix to a step. The editor checks the workflow while you edit, so
          a mistake is caught before any run. Run <code>theway dashboard</code> and open the URL it prints.
        </p>
        <DashboardShot
          shot="workflow"
          alt="The agents workflow in the workflow editor, with its steps as cards and the fix of the triage step beside it."
          className={`mt-12 md:mt-16 ${window}`}
        />
        <Link
          href="/docs/dashboard/"
          className="mt-6 inline-flex min-h-6 items-center gap-1.5 text-ui font-medium text-[color-mix(in_oklab,var(--link)_85%,var(--foreground))] hover:underline"
        >
          The workflow editor in the docs
          <ArrowRight aria-hidden="true" className="size-4" />
        </Link>
      </section>

      <section aria-labelledby="how" className={`${column} pt-24 md:pt-36`}>
        <h2 id="how" className={h2}>
          Shipped workflows
        </h2>
        <p className={`mt-3 ${leadMeasure} text-pretty text-lead text-dim ${prose}`}>
          theway ships four opinionated workflows. They follow one way of working, which is a spec before the code,
          reviewed, then implemented and reviewed against that spec. They are ordinary workflows, so you can use them
          as they are, edit them, or not use them at all.
        </p>
        <div className="mt-8">
          <LinkRows rows={shipped} mono />
        </div>
      </section>

      <section aria-label="Examples and docs" className={`${column} grid gap-12 pt-24 md:pt-36 lg:grid-cols-2 lg:gap-8`}>
        <div>
          <h2 className={h2}>Examples</h2>
          <div className="mt-8">
            <LinkRows rows={examples} wide />
          </div>
        </div>
        <div>
          <h2 className={h2}>Docs</h2>
          <div className="mt-8">
            <LinkRows rows={docs} />
          </div>
        </div>
      </section>

      <section aria-labelledby="install" className={`${column} pb-20 pt-24 md:pb-28 md:pt-36`}>
        <div className="flex flex-col gap-6 rounded-xl border border-line bg-panel p-6 shadow-panel md:p-8 min-[1360px]:flex-row min-[1360px]:items-center min-[1360px]:gap-8">
          <div className="min-[1360px]:w-[18rem] min-[1360px]:shrink-0">
            <h2 id="install" className="text-[1.375rem] font-semibold leading-7 tracking-[-0.015em]">
              Install theway
            </h2>
            <p className={`mt-2 ${textMeasure} text-pretty text-ui text-dim ${prose}`}>
              The script installs the <code>theway</code> CLI in <code>~/.local/bin</code> and the Claude Code plugin.
              Then start a new Claude Code session or run <code>/reload-plugins</code>.
            </p>
          </div>
          <InstallPill commands={installCommands} className="w-full max-w-[54rem] min-[1360px]:max-w-none min-[1360px]:flex-1" />
        </div>
      </section>

      <footer className="border-t border-line">
        <div className={`${column} flex flex-wrap items-center gap-x-6 gap-y-2 py-6 text-[14px] text-dim`}>
          <span>MIT License</span>
          <a href={githubUrl} className="inline-flex min-h-6 items-center gap-1.5 transition-colors hover:text-ink">
            <span aria-hidden="true" className="flex size-4 [&_svg]:size-4">
              {githubMark}
            </span>
            GitHub
          </a>
          <Link href="/docs/" className="inline-flex min-h-6 items-center transition-colors hover:text-ink">
            Docs
          </Link>
        </div>
      </footer>
    </div>
  );
}
