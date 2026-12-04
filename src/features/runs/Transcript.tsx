import { useQuery } from '@tanstack/react-query'
import { ChevronRight } from 'lucide-react'
import { useState } from 'react'
import { api } from '@/lib/api'
import { Loading } from '@/components/Logo'
import { cn } from '@/lib/utils'

interface Block {
  type: string
  text?: string
  name?: string
  input?: Record<string, unknown>
  content?: unknown
  is_error?: boolean
  id?: string
  tool_use_id?: string
}

interface SdkMessage {
  type: string
  /** 'you': what the person wrote to the agent */
  sprocket?: string
  subtype?: string
  message?: { content?: Block[] | string }
  result?: string
  model?: string
}

function short(input: Record<string, unknown> | undefined): string {
  if (!input) return ''
  for (const key of ['command', 'file_path', 'pattern', 'url', 'query', 'description']) {
    if (typeof input[key] === 'string') return input[key] as string
  }
  return JSON.stringify(input).slice(0, 160)
}

function resultText(content: unknown): string {
  if (typeof content === 'string') return content
  if (Array.isArray(content)) return content.map((c) => (typeof c?.text === 'string' ? c.text : '')).join('\n')
  return ''
}

/** The agent session, simplified: what it said, the tools it used and what they returned. */
export function Transcript({ jobId, live }: { jobId: string; live: boolean }) {
  // Messages aren't announced one by one: a running job's transcript polls for them
  const { data, isPending } = useQuery({
    queryKey: ['job-messages', jobId],
    queryFn: () => api.jobMessages(jobId),
    refetchInterval: live ? 2000 : false,
  })
  if (isPending) return <Loading size={40} label="Loading the session" />
  const messages = (data ?? []) as SdkMessage[]
  if (messages.length === 0) return <p className="self-center text-[13px] text-[var(--mfg)]">Nothing yet.</p>

  const rows: { key: string; kind: 'text' | 'tool' | 'result' | 'meta' | 'you'; text: string; error?: boolean; id?: string; of?: string }[] = []
  messages.forEach((m, i) => {
    if (m.sprocket === 'you') {
      const c = m.message?.content
      rows.push({ key: `${i}`, kind: 'you', text: typeof c === 'string' ? c : (c ?? []).map((b) => b.text ?? '').join(' ') })
      return
    }
    if (m.type === 'system' && m.subtype === 'init') rows.push({ key: `${i}`, kind: 'meta', text: `Session started · ${m.model ?? ''}` })
    const content = Array.isArray(m.message?.content) ? m.message.content : []
    content.forEach((b, j) => {
      const key = `${i}.${j}`
      if (m.type === 'assistant' && b.type === 'text' && b.text?.trim()) rows.push({ key, kind: 'text', text: b.text })
      if (m.type === 'assistant' && b.type === 'tool_use') rows.push({ key, kind: 'tool', text: `${b.name}  ${short(b.input)}`, id: b.id })
      if (m.type === 'user' && b.type === 'tool_result') {
        const text = resultText(b.content).trim()
        // Shown under the tool call it answers, when there is one
        const call = rows.find((r) => r.kind === 'tool' && r.id && r.id === b.tool_use_id)
        if (text) rows.push({ key, kind: 'result', text: text.length > 2000 ? `${text.slice(0, 2000)}…` : text, error: b.is_error, of: call?.key })
      }
    })
    if (m.type === 'result') rows.push({ key: `${i}`, kind: 'meta', text: `Finished: ${m.subtype}` })
  })

  return (
    <ol className="flex flex-col gap-2.5 text-[13px] leading-normal">
      {rows.map((r) => (
        <li key={r.key} className="flex flex-col">
          {r.kind === 'text' && <p className="max-w-[86%] self-start rounded-[14px] bg-[var(--raise)] px-3.5 py-2.5 whitespace-pre-wrap [overflow-wrap:anywhere]">{r.text}</p>}
          {r.kind === 'tool' && <ToolCall text={r.text} result={rows.find((x) => x.kind === 'result' && x.of === r.key)} />}
          {r.kind === 'meta' && <p className="self-center text-xs text-[var(--mfg)]">{r.text}</p>}
          {r.kind === 'you' && (
            <p className="max-w-[86%] self-end rounded-[14px] bg-[var(--btn)] px-3.5 py-2.5 whitespace-pre-wrap text-[var(--btn-fg)] [overflow-wrap:anywhere]">{r.text}</p>
          )}
          {r.kind === 'result' && !r.of && <ResultBlock text={r.text} error={r.error} />}
        </li>
      ))}
    </ol>
  )
}

/** A tool the agent used, as a small card; what it returned folds under it */
function ToolCall({ text, result }: { text: string; result?: { text: string; error?: boolean } }) {
  const [open, setOpen] = useState(false)
  const [name, ...rest] = text.split('  ')
  return (
    <div className="flex max-w-[92%] flex-col self-start rounded-[10px] bg-[var(--raise)] text-xs shadow-[inset_0_0_0_1px_var(--line)] ct-mono">
      <button
        type="button"
        className="flex min-w-0 items-center gap-2 px-3 py-2 text-left disabled:cursor-default"
        disabled={!result}
        aria-expanded={result ? open : undefined}
        onClick={() => setOpen(!open)}
        title={result ? (open ? 'Hide what it returned' : 'Show what it returned') : undefined}
      >
        {result ? <ChevronRight className={cn('size-3.5 flex-none text-[var(--mfg)] transition-transform', open && 'rotate-90')} /> : <span className="w-3.5" />}
        <span className="flex-none font-semibold text-[var(--t-r)]">{name}</span>
        <span className="min-w-0 truncate text-[var(--mfg)]">{rest.join('  ')}</span>
        {result?.error && <span className="ml-auto flex-none text-[var(--t-f)]">error</span>}
      </button>
      {result && open && <ResultBlock text={result.text} error={result.error} />}
    </div>
  )
}

function ResultBlock({ text, error }: { text: string; error?: boolean }) {
  return (
    <pre className={cn('max-h-60 overflow-auto border-t border-[var(--line)] px-3 py-2 text-xs whitespace-pre-wrap [overflow-wrap:anywhere] ct-mono', error ? 'text-[var(--t-f)]' : 'text-[var(--mfg)]')}>
      {text}
    </pre>
  )
}
