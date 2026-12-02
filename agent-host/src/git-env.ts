// Git without the repository's hooks, for a session on a pull request's checkout. Git runs hooks even for commands
// that only read: `git status` and `git diff` rewrite a stale index, which fires `post-index-change`. Where the
// user's clone says `core.hooksPath` is a folder of the repository (`.husky`, `.hooks`), git looks for it in the
// checkout, so the script that runs is the pull request author's. The session's environment tells every git it
// starts, Claude Code's own and the Bash tool's, to look for hooks in an empty folder and to start no file watcher:
// no hook at all runs there, the user's own included.
import { mkdirSync, mkdtempSync, readdirSync, rmdirSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { isAbsolute, join } from 'node:path'

export type Env = Record<string, string | undefined>

/** How many `GIT_CONFIG_KEY_<n>` pairs `env` already carries; git refuses to run on a count that isn't a number */
function pairs(env: Env): number {
  const count = env.GIT_CONFIG_COUNT?.trim() ?? ''
  return /^\d+$/.test(count) ? Number(count) : 0
}

/**
 * `env`, with git told to find its hooks in `noHooks` (an empty folder) and to run no `core.fsmonitor` program.
 * The settings come after any the environment already carries, so they win over those and over every configuration
 * file. Nothing else changes: the SDK's `env` option replaces the session's environment, it doesn't add to it.
 */
export function withoutGitHooks(env: Env, noHooks: string): Env {
  if (!isAbsolute(noHooks)) throw new Error(`${noHooks} must be an absolute path: git would look for it in the checkout`)
  const first = pairs(env)
  const settings = [
    ['core.hooksPath', noHooks],
    ['core.fsmonitor', 'false'],
  ]
  const added: Env = { GIT_CONFIG_COUNT: String(first + settings.length) }
  settings.forEach(([key, value], i) => {
    added[`GIT_CONFIG_KEY_${first + i}`] = key
    added[`GIT_CONFIG_VALUE_${first + i}`] = value
  })
  return { ...env, ...added }
}

/** Makes sure `dir` is there and empty: a folder with a file in it is no place to find no hooks. */
export function emptyFolder(dir: string): string {
  mkdirSync(dir, { recursive: true })
  if (readdirSync(dir).length > 0) {
    throw new Error(`${dir} should be empty (git is told to find its hooks there, so that none runs): empty it`)
  }
  return dir
}

let folder: string | null = null

/** This host's folder without hooks, made on first use under a name nobody can guess, checked each time it is used. */
export function noHooksFolder(): string {
  if (folder === null) {
    const made = mkdtempSync(join(tmpdir(), 'sprocket-no-git-hooks-'))
    folder = made
    // Taken away with the host; a folder something was put in stays, for whoever wonders
    process.once('exit', () => {
      try {
        rmdirSync(made)
      } catch {
        // Not empty or already gone
      }
    })
  }
  return emptyFolder(folder)
}
