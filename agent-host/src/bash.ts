// Shell commands an agent type runs without asking (`allowBash: ["git diff *"]`), whatever its policy. It is an
// allowlist: only one plain command of plain words can match, so nothing the shell would rewrite (quotes, globs,
// `~`, variables, substitutions, joins, pipes, redirections) ever gets through. Anything else is asked about as usual.

/** A plain word: what bash passes on as it is. No quotes, globs, `~`, `$`, `%`, escapes, spaces or control characters */
const PLAIN_WORD = /^[A-Za-z0-9_.\/:@^,+=-]+$/

/**
 * Options that write a file, run another program, or read a file outside the checkout, even in a command that
 * otherwise only reads: `git diff --output=<file>`, `git grep -O<pager>`, `git diff -O<orderfile>`,
 * `git diff --no-index <any> <file>`, `git blame --contents <file>`, external diff and textconv drivers.
 */
const UNSAFE_OPTION = /^(--output|--open-files-in-pager|-O|--orderfile|--no-index|--contents|--ext-diff|--textconv|--exec)/

/** A path out of the checkout: absolute (`/x`, `C:/x`) or climbing (`../x`, `a/../b`) */
const outside = (word: string) => /^(\/|[A-Za-z]:)/.test(word) || word.split('/').includes('..')

const words = (text: string) => text.split(/[ \t]+/).filter(Boolean)

/**
 * Whether `command` matches one of `patterns`. Each word of a pattern matches the same word of the command, and a
 * last word `*` matches any plain words after (none too): `git diff *` allows `git diff` and `git diff main...HEAD`.
 */
export function allowedBash(command: unknown, patterns: string[]): boolean {
  if (typeof command !== 'string' || !patterns.length) return false
  const given = words(command)
  if (!given.length || !given.every((w) => PLAIN_WORD.test(w) && !UNSAFE_OPTION.test(w) && !outside(w))) return false
  return patterns.some((pattern) => {
    const wanted = words(pattern)
    const rest = wanted.at(-1) === '*'
    const fixed = rest ? wanted.slice(0, -1) : wanted
    if (!fixed.length || given.length < fixed.length || (!rest && given.length !== fixed.length)) return false
    return fixed.every((w, i) => w === given[i])
  })
}

/** The Bash tool's input, allowed as it is: a matching command, in the foreground and in the sandbox */
export function allowedBashCall(input: unknown, patterns: string[]): boolean {
  if (typeof input !== 'object' || input === null) return false
  const call = input as { command?: unknown; run_in_background?: unknown; dangerouslyDisableSandbox?: unknown }
  return !call.run_in_background && !call.dangerouslyDisableSandbox && allowedBash(call.command, patterns)
}
