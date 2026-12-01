// Keeping a job's reading inside its folder (a question about a pull request: the code under review may tell the agent
// to read the user's keys). Read, Grep and Glob name paths in different fields; any of them outside the folder refuses
// the call.
import { isAbsolute, relative, resolve } from 'node:path'

/** The fields of a reading tool's input that name a path or a pattern starting with one */
const PATH_FIELDS: Record<string, string[]> = {
  Read: ['file_path'],
  Grep: ['path', 'glob'],
  Glob: ['path', 'pattern'],
  LS: ['path'],
}

/** Whether `path`, read from `cwd`, is outside it (or climbs out of it) */
function outside(cwd: string, path: string): boolean {
  const from = resolve(cwd)
  const rel = relative(from, resolve(from, path.replace(/^~(?=$|[\\/])/, '/~')))
  return rel === '..' || rel.startsWith('..\\') || rel.startsWith('../') || isAbsolute(rel)
}

/** Why a reading tool call is refused for leaving `cwd`, or null when it stays inside (or isn't a reading tool) */
export function outsideFolder(toolName: string, input: unknown, cwd: string): string | null {
  const fields = PATH_FIELDS[toolName]
  if (!fields || typeof input !== 'object' || input === null) return null
  for (const field of fields) {
    const value = (input as Record<string, unknown>)[field]
    if (typeof value !== 'string' || value === '') continue
    // A glob's fixed part: what comes before its first wildcard
    const fixed = value.split(/[*?[{]/)[0]
    if (value.startsWith('~') || outside(cwd, fixed || '.')) return `Only files in ${cwd} can be read here`
  }
  return null
}
