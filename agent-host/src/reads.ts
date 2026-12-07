// Shell commands that only read, whatever the agent type lists: "before-writes" and a team's readers run them
// without asking. Agents chain reads (`git diff main...HEAD --stat && git log --oneline`, `grep -rn x src | head`,
// `sed -n 20,45p a.cs`), which `allowBash`'s one plain command never matches. A pull request's checkout is someone
// else's code, so this stays an allowlist: a few programs that can't write or run anything, joined by `&&`, `||`,
// `;`, `|` or new lines, with quoted words. Anything the shell would rewrite or run (variables, `$(…)`, backticks,
// globs, `~`, braces, subshells, redirections other than `2>/dev/null`, background) is asked about as usual.

/** Options that write a file, run another program, or read a file outside the checkout (see bash.ts) */
const GIT_UNSAFE = ['--output', '--orderfile', '--no-index', '--contents', '--ext-diff', '--textconv', '--exec']
/**
 * An unsafe git option, or a short form of one: some git commands take `--cont` for `--contents`. Short options
 * can come together (`-pOfile`), so any with an `O` in them
 */
const gitUnsafe = (word: string) => {
  const name = word.split('=')[0]
  return /^-[a-zA-Z]*O/.test(word) || GIT_UNSAFE.some((u) => name.startsWith(u) || (name.length > 3 && u.startsWith(name)))
}
const GIT_READS = new Set(['diff', 'log', 'show', 'blame', 'status', 'ls-files', 'rev-parse', 'merge-base'])
/** Programs that only print what they read: none of their options writes or runs anything */
const PRINTS = new Set(['cat', 'head', 'tail', 'wc', 'ls', 'grep', 'cut', 'tr', 'echo', 'pwd'])
/** `sed -n 20,45p`: lines by number, nothing else (sed's `w` and `e` write and run) */
const SED_LINES = /^(\d+|\$)(,(\d+|\$))?p$/
/** Redirections that drop output: nothing is written */
const DROP = /^(2>\/dev\/null|2>&1|>\/dev\/null)(?=$|[ \t\n;|&])/

/** A path out of the checkout: absolute (`/x`, `C:/x`, `C:\x`) or climbing (`../x`, `a/../b`) */
const outside = (word: string) => /^(\/|\\|[A-Za-z]:)/.test(word) || word.split(/[/\\]/).includes('..')

/** A word with its quotes taken off; `glob`: it has an unquoted `*`, `?` or `[`, which bash may expand */
export interface Word {
  text: string
  glob: boolean
}

/**
 * The command's simple commands, each as its words; null when it holds anything but plain words, quoted text and
 * the joins above.
 */
export function simpleCommands(command: string): Word[][] | null {
  const commands: Word[][] = []
  let words: Word[] = []
  let word = ''
  let inWord = false
  let glob = false
  const endWord = () => {
    if (inWord) words.push({ text: word, glob })
    word = ''
    inWord = false
    glob = false
  }
  const endCommand = () => {
    endWord()
    if (!words.length) return false
    commands.push(words)
    words = []
    return true
  }
  for (let i = 0; i < command.length; i++) {
    const c = command[i]
    if (c === "'") {
      const close = command.indexOf("'", i + 1)
      if (close < 0) return null
      word += command.slice(i + 1, close)
      inWord = true
      i = close
    } else if (c === '"') {
      // Plain text between double quotes: `\` only escapes what bash lets it, and nothing expands
      let j = i + 1
      for (; j < command.length && command[j] !== '"'; j++) {
        const d = command[j]
        // A `\` before a new line joins the lines: `"--out\⏎put=x"` is `--output=x`
        if (d === '$' || d === '`' || (d === '\\' && command[j + 1] === '\n')) return null
        if (d === '\\' && '"\\'.includes(command[j + 1] ?? '')) j++
        word += command[j]
      }
      if (j >= command.length) return null
      inWord = true
      i = j
    } else if (c === ' ' || c === '\t') {
      endWord()
    } else if (c === '\n' || c === ';') {
      if (!endCommand() && commands.length === 0 && c === ';') return null
    } else if (c === '|' || c === '&') {
      const two = command[i + 1] === c
      // `&` alone sends to the background, `|&` pipes stderr too: neither is a join of reads
      if (c === '&' && !two) return null
      if (command[i + 1] === '&' && c === '|') return null
      if (!endCommand()) return null
      if (two) i++
    } else if (!inWord && (c === '2' || c === '>') && DROP.test(command.slice(i))) {
      i += DROP.exec(command.slice(i))![0].length - 1
    } else if ('$`<>(){}\\'.includes(c) || (!inWord && '~#!'.includes(c))) {
      return null
    } else {
      if ('*?[]'.includes(c)) glob = true
      word += c
      inWord = true
    }
  }
  endWord()
  if (words.length) commands.push(words)
  else if (/(\|\||&&|\|)\s*$/.test(command)) return null
  return commands.length ? commands : null
}

/** Whether one simple command only reads, in the checkout */
function reads([first, ...rest]: Word[]): boolean {
  if (first.glob || rest.some((w) => outside(w.text))) return false
  const program = first.text
  const args = rest.map((w) => w.text)
  // What a glob expands to, a planted file name, only ever reaches programs none of whose options writes or runs
  if (PRINTS.has(program) && program !== 'tail') return true
  if (rest.some((w) => w.glob)) return false
  if (program === 'git') {
    const rest = args[0] === '--no-pager' ? args.slice(1) : args
    return GIT_READS.has(rest[0] ?? '') && !rest.some(gitUnsafe)
  }
  // `tail -f` never ends
  if (program === 'tail') return !args.some((w) => /^(-[a-zA-Z0-9]*[fF]|--follow)/.test(w))
  if (program === 'sed') {
    // `sed -n 1,30p [file…]`; GNU sed takes options anywhere, so no other word starts with `-`
    const [quiet, script, ...files] = args
    return quiet === '-n' && SED_LINES.test(script ?? '') && files.every((w) => !w.startsWith('-'))
  }
  // Not `sort` (`--out=x`, any start of a long option, writes) nor `uniq` (`uniq - out` writes `out`)
  return false
}

/** Whether a shell command only reads: every one of its simple commands does */
export function readsOnly(command: unknown): boolean {
  if (typeof command !== 'string') return false
  const commands = simpleCommands(command)
  return !!commands && commands.every(reads)
}

/** The Bash tool's input, run as it is: a command that only reads, in the foreground and in the sandbox */
export function readsOnlyCall(input: unknown): boolean {
  if (typeof input !== 'object' || input === null) return false
  const call = input as { command?: unknown; run_in_background?: unknown; dangerouslyDisableSandbox?: unknown }
  return !call.run_in_background && !call.dangerouslyDisableSandbox && readsOnly(call.command)
}
