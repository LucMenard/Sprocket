// Shell commands that only read, whatever the agent type lists: "before-writes" and a team's readers run them
// without asking. Agents chain reads (`git diff main...HEAD --stat && git log --oneline`, `grep -rn x src | head`,
// `sed -n 20,45p a.cs`), which `allowBash`'s one plain command never matches. A pull request's checkout is someone
// else's code, so this stays an allowlist: a few programs that can't write or run anything, joined by `&&`, `||`,
// `;`, `|` or new lines, with quoted words. Anything the shell would rewrite or run (`$(…)`, backticks, `~`,
// subshells, redirections other than `2>/dev/null`, background) is asked about as usual. So is a variable, but one
// the command sets itself to a plain word (`f=src/a.cs; grep -n x $f`), and a glob, but one that can only become
// paths under what it starts with (`git diff -- src/*/Handlers`).
import { posix, win32 } from 'node:path'

/** Options that write a file, run another program, or read a file outside the checkout (see bash.ts) */
const GIT_UNSAFE = ['--output', '--orderfile', '--no-index', '--contents', '--ext-diff', '--textconv', '--exec', '--open-files-in-pager', '--filters']
/**
 * An unsafe git option, or a short form of one: some git commands take `--cont` for `--contents`. Short options
 * can come together (`-pOfile`), so any with an `O` in them
 */
const gitUnsafe = (word: string) => {
  const name = word.split('=')[0]
  return /^-[a-zA-Z]*O/.test(word) || GIT_UNSAFE.some((u) => name.startsWith(u) || (name.length > 3 && u.startsWith(name)))
}
const GIT_READS = new Set([
  'diff', 'log', 'show', 'blame', 'status', 'ls-files', 'rev-parse', 'merge-base',
  'ls-tree', 'cat-file', 'rev-list', 'describe', 'shortlog', 'show-ref', 'for-each-ref', 'grep', 'diff-tree', 'name-rev',
  'check-ignore',
])
/** `git branch` and `git remote` list with these and nothing else: any other word creates, renames or deletes */
const GIT_LISTS: Record<string, Set<string>> = {
  branch: new Set(['-a', '-r', '-v', '-vv', '--all', '--remotes', '--verbose', '--list', '--show-current']),
  remote: new Set(['-v', '--verbose']),
}
/** Programs that only print what they read: none of their options writes or runs anything */
const PRINTS = new Set([
  'cat', 'head', 'tail', 'wc', 'ls', 'grep', 'cut', 'tr', 'echo', 'pwd',
  'diff', 'stat', 'du', 'basename', 'dirname', 'realpath', 'which', 'true', 'false', 'test',
])
/** `find` options that run a program or write a file */
const FIND_UNSAFE = /^-(exec|execdir|ok|okdir|delete|fprint|fprint0|fprintf|fls)$/
/** A `{a,b}` list with plain, non-empty items: it can't make `..`, a `/` or an option out of what is around it */
const BRACES = /^[A-Za-z0-9_*-]+(,[A-Za-z0-9_*-]+)+$/
/**
 * `sed -n 20,45p`, `sed -n '/^variable "a"/,/^}/p'`: the lines at a number or a pattern, or from one to another,
 * and nothing else (sed's `w` and `e` write and run). A pattern is all there is between its two `/`
 */
const SED_AT = String.raw`(?:\d+|\$|/(?:[^/\\\n]|\\[^\n])+/I?)`
const SED_LINES = new RegExp(`^${SED_AT}(?:,(?:${SED_AT}|\\+\\d+))?p$`)
/** Redirections that drop output: nothing is written */
const DROP = /^(2>\/dev\/null|2>&1|>\/dev\/null)(?=$|[ \t\n;|&])/

/** Where a job's shell runs: `root`, the job's folder; `at`, the folder the shell is in now, when that is known */
export interface Where {
  root: string
  at?: string
}

/** An absolute path (`/x`, `C:/x`, `C:\x`), or one on a drive (`C:x`) */
const ABSOLUTE = /^(\/|\\|[A-Za-z]:)/
/** A path that climbs: `../x`, `a/../b` */
const climbs = (word: string) => word.split(/[/\\]/).includes('..')

/**
 * Whether `word`, read from the folder `from`, stays in `root`. On Windows the shell is Git Bash, which also
 * writes `C:\dev` as `/c/dev`; what names no drive's folder (`/etc`, `\\server\x`, `C:x`) is never in it.
 */
function within(root: string, from: string, word: string): boolean {
  // Windows also writes a resolved `C:\dev` as `\\?\C:\dev`
  const plain = (folder: string) => folder.replace(/^\\\\\?\\(?=[A-Za-z]:\\)/, '')
  root = plain(root)
  from = plain(from)
  const windows = /^[A-Za-z]:[\\/]/.test(root)
  const path = windows ? win32 : posix
  const native = (text: string) => {
    if (!ABSOLUTE.test(text)) return text
    if (!windows) return text.startsWith('/') ? text : null
    if (/^[A-Za-z]:[\\/]/.test(text)) return text
    const drive = /^\/([A-Za-z])(\/.*)?$/.exec(text)
    return drive ? `${drive[1]}:${drive[2] ?? '/'}` : null
  }
  const start = native(from)
  const target = native(word)
  if (start === null || target === null) return false
  const rel = path.relative(path.resolve(root), path.resolve(start, target))
  return !(rel === '..' || rel.startsWith('..\\') || rel.startsWith('../') || path.isAbsolute(rel))
}

/**
 * A path out of the checkout. An absolute one, unless it is in the job's folder (`cd C:/work/pr-12/src`, which
 * agents write to be sure of where they are). A climbing one, unless `parents` lets it climb, or the shell's folder
 * is known and it stays in the job's folder from there.
 */
function outside(word: string, parents: boolean, where?: Where): boolean {
  if (ABSOLUTE.test(word)) return !where || !within(where.root, where.root, word)
  if (!climbs(word) || parents) return false
  return !where?.at || !within(where.root, where.at, word)
}

/** A word with its quotes taken off; `glob`: it has an unquoted `*`, `?` or `[`, which bash may expand */
export interface Word {
  text: string
  glob: boolean
}

/**
 * A glob that can only become paths under what it starts with (`src/[a-c]*`, `a*.cs`): never an option, as
 * `*` or `-*` could with a planted file name, nor `.` or `..`, as `src/.*` could
 */
const anchored = (word: string) => !/^[-*?[{]/.test(word) && !/(^|[/\\])\.[^/\\]*[*?[{]/.test(word)

/**
 * `f=src/a.cs`: a variable the command sets, to one plain word. Only a few lowercase names: none that a shell or
 * a program reads (`PATH`, `GIT_DIR`, `https_proxy`, zsh's `path`)
 */
const SETS = /^([a-z]|file|dir|base|root|src)=([A-Za-z0-9_./:@%+,-]+)$/
/** `$f` or `${f}`, and nothing done to it (`${f%.*}`, `${f:-x}`) */
const USES = /^\$(?:\{([A-Za-z_][A-Za-z0-9_]*)\}|([A-Za-z_][A-Za-z0-9_]*))/

/**
 * The command's simple commands, each as its words; null when it holds anything but plain words, quoted text and
 * the joins above. A variable the command sets is written out where it is used, and setting it isn't one of the
 * commands: it has to be set once, on its own (`f=a.cs; …`, never `x && f=a.cs` nor `f=a.cs cat`), so that it
 * holds that word wherever it is used.
 */
export function simpleCommands(command: string): Word[][] | null {
  const commands: Word[][] = []
  const set = new Map<string, string>()
  let words: Word[] = []
  let word = ''
  let inWord = false
  let glob = false
  // Whether the word's start is as typed, with no quote: `'f=x'` is a program's name, not a variable set
  let typed = true
  let firstTyped = true
  // What joined the command being read to the one before it
  let before = ''
  let twice = false
  const endWord = () => {
    if (inWord) {
      if (!words.length) firstTyped = typed
      words.push({ text: word, glob })
    }
    word = ''
    inWord = false
    glob = false
    typed = true
  }
  const endCommand = (join: string) => {
    endWord()
    if (!words.length) return false
    const sets = words.length === 1 && firstTyped && !words[0].glob ? SETS.exec(words[0].text) : null
    if (sets && [';', '\n', ''].includes(before) && [';', '\n', ''].includes(join)) {
      if (set.has(sets[1])) twice = true
      set.set(sets[1], sets[2])
    } else commands.push(words)
    words = []
    before = join
    return true
  }
  /** The variable used at the start of `text`: its value, and how long `$f` or `${f}` is; null when it isn't set here */
  const used = (text: string) => {
    const match = USES.exec(text)
    const value = match && set.get(match[1] ?? match[2])
    return match && value !== undefined ? { value, length: match[0].length } : null
  }
  for (let i = 0; i < command.length; i++) {
    const c = command[i]
    if (c === "'") {
      const close = command.indexOf("'", i + 1)
      if (close < 0) return null
      if (!word.includes('=')) typed = false
      word += command.slice(i + 1, close)
      inWord = true
      i = close
    } else if (c === '"') {
      // Plain text between double quotes: `\` only escapes what bash lets it, and nothing expands but a variable
      // the command set
      if (!word.includes('=')) typed = false
      let j = i + 1
      for (; j < command.length && command[j] !== '"'; j++) {
        const d = command[j]
        // A `\` before a new line joins the lines: `"--out\⏎put=x"` is `--output=x`
        // A `$` before a quote, `|`, `)`, `.`, `\`, `,`, `:`, `;` or a space stays as it is (`"foo$"`, `"a$|b$"`)
        const literalDollar = d === '$' && j + 1 < command.length && '"|).\\,:; '.includes(command[j + 1])
        if (d === '$' && !literalDollar) {
          const variable = used(command.slice(j))
          if (!variable) return null
          word += variable.value
          j += variable.length - 1
          continue
        }
        if (d === '`' || (d === '\\' && command[j + 1] === '\n')) return null
        if (d === '\\' && '"\\$`'.includes(command[j + 1] ?? '')) j++
        word += command[j]
      }
      if (j >= command.length) return null
      inWord = true
      i = j
    } else if (c === ' ' || c === '\t') {
      endWord()
    } else if (c === '\n' || c === ';') {
      if (!endCommand(c) && commands.length === 0 && set.size === 0 && c === ';') return null
    } else if (c === '|' || c === '&') {
      const two = command[i + 1] === c
      // `&` alone sends to the background, `|&` pipes stderr too: neither is a join of reads
      if (c === '&' && !two) return null
      if (command[i + 1] === '&' && c === '|') return null
      if (!endCommand(two ? c + c : c)) return null
      if (two) i++
    } else if (!inWord && (c === '2' || c === '>') && DROP.test(command.slice(i))) {
      i += DROP.exec(command.slice(i))![0].length - 1
    } else if (c === '{') {
      // `--include=*.{yaml,yml}`: expands to words of the same kind, so it counts as a glob
      const close = command.indexOf('}', i + 1)
      if (close < 0 || !BRACES.test(command.slice(i + 1, close))) return null
      if (!word.includes('=')) typed = false
      word += command.slice(i, close + 1)
      inWord = true
      glob = true
      i = close
    } else if (c === '$') {
      // `$f`: the word the command set it to, which has no space or glob in it
      const variable = used(command.slice(i))
      if (!variable) return null
      if (!word.includes('=')) typed = false
      word += variable.value
      inWord = true
      i += variable.length - 1
    } else if ('`<>()}\\'.includes(c) || (!inWord && '~#!'.includes(c))) {
      return null
    } else {
      if ('*?[]'.includes(c)) glob = true
      word += c
      inWord = true
    }
  }
  if (!endCommand('') && /(\|\||&&|\|)\s*$/.test(command)) return null
  return commands.length && !twice ? commands : null
}

/**
 * Where grep's pattern is: its first word that isn't an option, unless `-e` or `-f` (or `--regexp`, `--file`, in any
 * short form) is there, since then that word is a file. -1 when it can't be told.
 */
function grepPattern(args: Word[]): number {
  if (args.some((w) => /^-[^-]*[ef]/.test(w.text) || /^--(f|re)/.test(w.text))) return -1
  return args.findIndex((w) => !w.text.startsWith('-'))
}

/** Whether one simple command only reads, in the checkout */
function reads([first, ...rest]: Word[], parents: boolean, where?: Where): boolean {
  // grep's pattern is text, not a path: `grep -rn "/api/v1" src`. So is sed's script, after its `-n`: `/^a/,/^}/p`
  const pattern = first.text === 'grep' ? grepPattern(rest) : first.text === 'sed' ? 1 : -1
  // `--file=/etc/passwd`: a path after `=` is checked as well
  const value = (text: string) => text.replace(/^--?[^=]*=/, '')
  const out = (text: string) => outside(text, parents, where) || outside(value(text), parents, where)
  if (first.glob || rest.some((w, i) => i !== pattern && out(w.text))) return false
  const program = first.text
  const args = rest.map((w) => w.text)
  // `cd src/app && grep …`: one folder inside the checkout. The words already passed `outside`: none leaves it
  if (program === 'cd') return args.length === 1 && !rest[0].glob && !args[0].startsWith('-')
  // What a glob expands to, a planted file name, only ever reaches programs none of whose options writes or runs
  if (PRINTS.has(program) && program !== 'tail') return true
  if (rest.some((w) => w.glob && !anchored(w.text))) return false
  if (program === 'find') return !args.some((w) => FIND_UNSAFE.test(w))
  // The folder `git -C` names is one folder, not what a glob finds
  if (rest.some((w, i) => w.glob && rest[i - 1]?.text === '-C')) return false
  if (program === 'git') {
    let rest = args[0] === '--no-pager' ? args.slice(1) : args
    // `git -C src log`: one folder inside the checkout, like `cd`. git then reads from that folder, so another
    // word's `..` would climb from there, not from the shell's folder
    if (rest[0] === '-C') {
      if (!parents && rest.slice(2).some((w) => climbs(w) || climbs(value(w)))) return false
      rest = rest[1] && !rest[1].startsWith('-') ? rest.slice(2) : ['']
    }
    const lists = GIT_LISTS[rest[0] ?? '']
    if (lists) return rest.slice(1).every((w) => lists.has(w))
    return GIT_READS.has(rest[0] ?? '') && !rest.some(gitUnsafe)
  }
  // `tail -f` never ends
  if (program === 'tail') return !args.some((w) => /^(-[a-zA-Z0-9]*[fF]|--follow)/.test(w))
  if (program === 'sed') {
    // `sed -n 1,30p [file…]`; GNU sed takes options anywhere, so no other word starts with `-`. The script is
    // text, not a path, like grep's pattern
    const [quiet, script, ...files] = args
    return quiet === '-n' && SED_LINES.test(script ?? '') && !rest[1].glob && files.every((w) => !w.startsWith('-'))
  }
  // Not `sort` (`--out=x`, any start of a long option, writes) nor `uniq` (`uniq - out` writes `out`). Nor `gh`:
  // agents read a pull request with the GitHub MCP server their type lists
  return false
}

/**
 * Whether a shell command only reads: every one of its simple commands does. `parents`: it may climb out of the
 * checkout with `..` (`grep -r x ../../`), for an agent working in the user's own repositories; a pull request's
 * checkout never gets this. `where`: the job's folder, in which an absolute path is as good as a relative one (one
 * outside it still asks), and the shell's folder, from which a `..` that stays in the job's folder is too.
 */
export function readsOnly(command: unknown, parents = false, where?: Where): boolean {
  if (typeof command !== 'string') return false
  const commands = simpleCommands(command)
  if (!commands) return false
  let here = where
  for (const words of commands) {
    if (!reads(words, parents, here)) return false
    // After a `cd` (which may have failed), the shell's folder is no longer known
    if (words[0].text === 'cd' && here) here = { ...here, at: undefined }
  }
  return true
}

/**
 * Whether a Bash call runs `gh` (`gh pr view 12`, `cd x && GH_HOST=h gh api …`). An agent type that lists the GitHub
 * MCP server reads a pull request with it: its `gh` is refused, not asked about.
 */
export function runsGh(input: unknown): boolean {
  const command = typeof input === 'object' && input !== null ? (input as { command?: unknown }).command : undefined
  if (typeof command !== 'string') return false
  const commands = simpleCommands(command)
  // What a program runs with: `GH_HOST=h gh …`
  if (commands) return commands.some((words) => /^gh(\.exe)?$/.test(words.find((w) => !/^[A-Za-z_]\w*=/.test(w.text))?.text ?? ''))
  // A command this file can't read: `gh` where a command starts
  return /(^|[;&|\n(`{]|\$\(|\b(do|then|else)\s)\s*([A-Za-z_]\w*=\S*\s+)*gh(\.exe)?(\s|$)/.test(command)
}

/**
 * The Bash call that runs the same command from the folder `at`, or nothing when it can't get there; null when
 * `at` can't be written in quotes. A `..` is judged from the folder the shell was in when the call was made, and
 * another call may have moved the shell before this one runs.
 */
export function fromFolder(input: Record<string, unknown>, at: string): Record<string, unknown> | null {
  if (typeof input.command !== 'string' || /['\n\r\0]/.test(at)) return null
  return { ...input, command: `cd '${at}' || exit 1\n${input.command}` }
}

/** The Bash tool's input, run as it is: a command that only reads, in the foreground and in the sandbox */
export function readsOnlyCall(input: unknown, parents = false, where?: Where): boolean {
  if (typeof input !== 'object' || input === null) return false
  const call = input as { command?: unknown; run_in_background?: unknown; dangerouslyDisableSandbox?: unknown }
  return !call.run_in_background && !call.dangerouslyDisableSandbox && readsOnly(call.command, parents, where)
}
