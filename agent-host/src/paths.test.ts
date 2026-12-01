import { test } from 'node:test'
import assert from 'node:assert/strict'
import { outsideFolder } from './paths.ts'

const CWD = process.platform === 'win32' ? 'C:\\work\\shop' : '/work/shop'

test('reading inside the folder is fine', () => {
  for (const [tool, input] of [
    ['Read', { file_path: 'src/app.ts' }],
    ['Read', { file_path: `${CWD}/src/app.ts` }],
    ['Grep', { pattern: 'TODO', path: 'src', glob: '*.ts' }],
    ['Grep', { pattern: 'TODO' }],
    ['Glob', { pattern: '**/*.yaml' }],
    ['Bash', { command: 'cat /etc/passwd' }],
  ] as const) {
    assert.equal(outsideFolder(tool, input, CWD), null, `${tool} ${JSON.stringify(input)}`)
  }
})

test('reading outside it is refused', () => {
  for (const [tool, input] of [
    ['Read', { file_path: '../other/secret' }],
    ['Read', { file_path: '/etc/passwd' }],
    ['Read', { file_path: 'C:/Users/me/.ssh/id_rsa' }],
    ['Read', { file_path: '~/.claude/.credentials.json' }],
    ['Grep', { pattern: 'key', path: '..' }],
    ['Glob', { pattern: '../../**/*.pem' }],
    ['Glob', { pattern: '/home/**/id_rsa' }],
    ['Grep', { pattern: 'x', glob: '../**' }],
  ] as const) {
    assert.notEqual(outsideFolder(tool, input, CWD), null, `${tool} ${JSON.stringify(input)}`)
  }
})
