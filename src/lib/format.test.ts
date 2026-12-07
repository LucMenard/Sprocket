import { test } from 'node:test'
import assert from 'node:assert/strict'
import { startedFrom } from './format.ts'

const from = (startedBy: string, parentRun: string | null = null) => startedFrom({ startedBy, parentRun })

test('a run started by LeafDiff says so, under its older names too', () => {
  for (const by of ['LeafDiff: Luc', 'LeafDiff', 'Difflet: Luc', 'Difflet', 'PR Reviewer: Luc', 'PR Reviewer']) {
    assert.equal(from(by), 'Started from LeafDiff', by)
  }
})

test('a name it does not know is Tracket, which sends who started the run', () => {
  for (const by of ['Luc', 'Tracket: Luc', 'leafdiff: Luc']) {
    assert.equal(from(by), 'Started from Tracket', by)
  }
})

test('the other ways a run starts keep their own words', () => {
  assert.equal(from('Schedule'), 'Started on its schedule')
  assert.equal(from('Webhook'), 'Started by its webhook')
  assert.equal(from('After Ping #2'), 'Started after Ping #2')
  assert.equal(from('You, in Sprocket'), 'Started in Sprocket')
  assert.equal(from('Sprocket'), 'Started in Sprocket')
  // A launched run says what launched it, whatever started the first one
  assert.equal(from('Outer #1', 'run-1'), 'Launched by Outer #1')
})
