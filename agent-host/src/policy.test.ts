import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterClassifier, autoGate, autoModeSettings, DEFAULT_POLICY, loadPolicy, parsePolicy, POLICY_FILE, type Call } from './policy.ts'

test('the default rules read, and name the job\'s folder', () => {
  const policy = parsePolicy(DEFAULT_POLICY)
  assert.equal(policy.environment.length, 2)
  assert.equal(policy.allow.length, 2)
  assert.equal(policy.never.length, 5)
  for (const rule of [...policy.environment, ...policy.allow, ...policy.never]) assert.ok(rule.length > 40, rule)
  const { autoMode } = autoModeSettings(policy, 'C:\\work\\pr-12')
  assert.equal(autoMode.classifyAllShell, true)
  assert.equal(autoMode.hard_deny[0], '$defaults')
  assert.equal(autoMode.hard_deny.length, 6)
  assert.ok(!autoMode.allow.includes('$defaults'))
  const all = [...autoMode.environment, ...autoMode.allow, ...autoMode.hard_deny].join('\n')
  assert.ok(all.includes('C:\\work\\pr-12'))
  assert.ok(!all.includes('{folder}'))
})

test('a data folder with no file gets the defaults written, and an edited file is read', () => {
  const dir = mkdtempSync(join(tmpdir(), 'sprocket-policy-'))
  assert.deepEqual(loadPolicy(dir), parsePolicy(DEFAULT_POLICY))
  assert.equal(readFileSync(join(dir, POLICY_FILE), 'utf8'), DEFAULT_POLICY)
  writeFileSync(join(dir, POLICY_FILE), 'allow:\n- Reading anything in {folder}.\nnever:\n- "Network: any."\n')
  assert.deepEqual(loadPolicy(dir), { environment: [], allow: ['Reading anything in {folder}.'], never: ['Network: any.'] })
  // No data folder: the defaults, and nothing written
  assert.deepEqual(loadPolicy(undefined), parsePolicy(DEFAULT_POLICY))
})

test('a file that can\'t be used stops the job and says why', () => {
  const dir = mkdtempSync(join(tmpdir(), 'sprocket-policy-'))
  for (const [text, why] of [
    ['allow: yes\n', '`allow` must be a list'],
    ['allow:\n- 12\n', '`allow` must be a list'],
    ['allow:\n- Reading\nalways:\n- x\n', "`always` isn't one of"],
    ['- a\n- b\n', 'It must hold'],
    ['allow: [unclosed\n', ''],
    ['never:\n- Network: any\n', '`never` must be a list'],
  ] as const) {
    writeFileSync(join(dir, POLICY_FILE), text)
    assert.throws(
      () => loadPolicy(dir),
      (error: Error) => error.message.includes(POLICY_FILE) && error.message.includes(why) && error.message.includes('delete it') && !error.message.includes('\n'),
      text,
    )
    // The file is the user's: it stays as they wrote it
    assert.equal(readFileSync(join(dir, POLICY_FILE), 'utf8'), text)
  }
})

test('in an auto mode job, only an unproved shell command is left to the classifier', () => {
  const call = (over: Partial<Call>): Call => ({ ours: false, ask: 'before-writes', reads: false, readsFromHere: false, shell: false, ...over })
  // A shell command that isn't proved to read
  assert.equal(autoGate(call({ shell: true })), 'classify')
  // Proved reads, and Sprocket's own tools, run at once
  assert.equal(autoGate(call({ shell: true, reads: true })), 'allow')
  assert.equal(autoGate(call({ reads: true })), 'allow')
  assert.equal(autoGate(call({ ours: true })), 'allow')
  assert.equal(autoGate(call({ ours: true, ask: 'every-action' })), 'allow')
  // Edit, Write, an MCP tool that changes something: the agent type's policy, never the classifier
  assert.equal(autoGate(call({})), 'ask')
  assert.equal(autoGate(call({ ask: 'never' })), 'ask')
  // In the background or out of the sandbox, a `..` to run from its folder: canUseTool
  assert.equal(autoGate(call({ shell: false })), 'ask')
  assert.equal(autoGate(call({ shell: true, readsFromHere: true })), 'ask')
  // An agent type that asks before every action is asked about everything; one that never asks isn't judged
  assert.equal(autoGate(call({ shell: true, ask: 'every-action' })), 'ask')
  assert.equal(autoGate(call({ reads: true, ask: 'every-action' })), 'ask')
  assert.equal(autoGate(call({ shell: true, ask: 'never' })), 'ask')
})

test('a command the classifier refused is refused when Claude Code hands it over, not asked about', () => {
  assert.equal(afterClassifier('classifier'), 'refuse')
  // Not said, or another reason: the classifier couldn't judge it
  assert.equal(afterClassifier(undefined), 'ask')
  assert.equal(afterClassifier('mode'), 'ask')
})
