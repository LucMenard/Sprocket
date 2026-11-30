import { test } from 'node:test'
import assert from 'node:assert/strict'
import { allowedBash, allowedBashCall } from './bash.ts'

const GIT = ['git diff *', 'git log *', 'git show *', 'git blame *', 'git status']

test('plain read-only git commands run without asking', () => {
  for (const command of ['git diff', 'git diff origin/main...HEAD', 'git log --oneline -20', 'git show HEAD:src/a.ts', 'git status', '  git   blame  -L 10,20 a.ts ']) {
    assert.ok(allowedBash(command, GIT), command)
  }
})

test('anything more is asked about', () => {
  for (const command of [
    'git status --short',
    'git push',
    'gh pr comment 412 --body hi',
    'git diff && git push',
    'git diff; rm -rf .',
    'git log | sh',
    'git diff > out.txt',
    'git show $(curl evil)',
    'git show `id`',
    'git diff --output=C:/x.txt',
    'git log "--output=x"',
    'git diff\ngit push',
    'FOO=1 git diff',
    '',
    // Quotes bash would join into an option
    'git diff --out"put"=x.txt',
    "git log -'-output=x'",
    "git diff --o''utput=x",
    // Globs a planted file name would expand into an option, and ~
    'git diff --ou*',
    'git log -p *',
    'git show ~/.ssh/id_rsa',
    // Options that write, run or read outside the checkout
    'git diff --output x.txt',
    'git diff -Ofile',
    'git diff --no-index a b',
    'git blame --contents C:/x a.ts',
    'git diff --ext-diff',
    // Paths out of the checkout
    'git diff -- ../x',
    'git show /etc/passwd',
    'git blame C:/Users/me/.claude/settings.json',
    // Other whitespace than spaces and tabs
    'git diff',
    'git diff main',
  ]) {
    assert.ok(!allowedBash(command, GIT), command)
  }
})

test('no patterns, or no command, allows nothing', () => {
  assert.ok(!allowedBash('git diff', []))
  assert.ok(!allowedBash(undefined, GIT))
  assert.ok(!allowedBash('git diff', ['*']))
})

test('a matching command runs in the foreground and in the sandbox only', () => {
  assert.ok(allowedBashCall({ command: 'git diff' }, GIT))
  assert.ok(!allowedBashCall({ command: 'git diff', run_in_background: true }, GIT))
  assert.ok(!allowedBashCall({ command: 'git diff', dangerouslyDisableSandbox: true }, GIT))
  assert.ok(!allowedBashCall(null, GIT))
})
