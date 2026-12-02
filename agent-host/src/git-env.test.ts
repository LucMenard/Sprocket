import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { emptyFolder, noHooksFolder, withoutGitHooks } from './git-env.ts'

const NO_HOOKS = process.platform === 'win32' ? 'C:\\Temp\\no-hooks' : '/tmp/no-hooks'

test('git is told to find its hooks in the empty folder and to start no file watcher', () => {
  assert.deepEqual(withoutGitHooks({}, NO_HOOKS), {
    GIT_CONFIG_COUNT: '2',
    GIT_CONFIG_KEY_0: 'core.hooksPath',
    GIT_CONFIG_VALUE_0: NO_HOOKS,
    GIT_CONFIG_KEY_1: 'core.fsmonitor',
    GIT_CONFIG_VALUE_1: 'false',
  })
})

test('the rest of the environment is kept, and the one given is left as it was', () => {
  const env = { PATH: '/usr/bin', HOME: '/home/me', ANTHROPIC_API_KEY: 'k', NOT_SET: undefined }
  const made = withoutGitHooks(env, NO_HOOKS)
  assert.equal(made.PATH, '/usr/bin')
  assert.equal(made.HOME, '/home/me')
  assert.equal(made.ANTHROPIC_API_KEY, 'k')
  assert.equal(made.GIT_CONFIG_COUNT, '2')
  assert.deepEqual(env, { PATH: '/usr/bin', HOME: '/home/me', ANTHROPIC_API_KEY: 'k', NOT_SET: undefined })
})

test("settings the environment already carries stay, and ours come after them: git's last word wins", () => {
  const made = withoutGitHooks(
    { GIT_CONFIG_COUNT: '2', GIT_CONFIG_KEY_0: 'core.hooksPath', GIT_CONFIG_VALUE_0: '.husky', GIT_CONFIG_KEY_1: 'core.longpaths', GIT_CONFIG_VALUE_1: 'true' },
    NO_HOOKS,
  )
  assert.deepEqual(made, {
    GIT_CONFIG_COUNT: '4',
    GIT_CONFIG_KEY_0: 'core.hooksPath',
    GIT_CONFIG_VALUE_0: '.husky',
    GIT_CONFIG_KEY_1: 'core.longpaths',
    GIT_CONFIG_VALUE_1: 'true',
    GIT_CONFIG_KEY_2: 'core.hooksPath',
    GIT_CONFIG_VALUE_2: NO_HOOKS,
    GIT_CONFIG_KEY_3: 'core.fsmonitor',
    GIT_CONFIG_VALUE_3: 'false',
  })
})

test('a count that says nothing counts as none', () => {
  for (const count of ['', '0', ' ', 'two', '-1', '1.5']) {
    const made = withoutGitHooks({ GIT_CONFIG_COUNT: count, GIT_CONFIG_KEY_0: 'core.hooksPath', GIT_CONFIG_VALUE_0: '.husky' }, NO_HOOKS)
    assert.equal(made.GIT_CONFIG_COUNT, '2', JSON.stringify(count))
    assert.equal(made.GIT_CONFIG_VALUE_0, NO_HOOKS, JSON.stringify(count))
  }
})

test('a folder git would look for in the checkout is refused', () => {
  for (const dir of ['no-hooks', '.hooks', './no-hooks', '']) assert.throws(() => withoutGitHooks({}, dir), /absolute/, dir)
})

test('the folder must be empty, and is made when missing', () => {
  const root = mkdtempSync(join(tmpdir(), 'sprocket-git-env-test-'))
  try {
    const dir = join(root, 'a', 'no-hooks')
    assert.equal(emptyFolder(dir), dir)
    assert.ok(existsSync(dir))
    assert.equal(emptyFolder(dir), dir)
    writeFileSync(join(dir, 'post-index-change'), '#!/bin/sh\n')
    assert.throws(() => emptyFolder(dir), /should be empty/)
  } finally {
    rmSync(root, { recursive: true, force: true })
  }
})

test("the host's own folder is one and the same, there and empty, until something is put in it", () => {
  const dir = noHooksFolder()
  assert.equal(noHooksFolder(), dir)
  assert.ok(existsSync(dir))
  writeFileSync(join(dir, 'post-checkout'), '#!/bin/sh\n')
  try {
    assert.throws(() => noHooksFolder(), /should be empty/)
  } finally {
    rmSync(join(dir, 'post-checkout'))
  }
  assert.equal(noHooksFolder(), dir)
})
