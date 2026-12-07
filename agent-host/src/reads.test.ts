import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readsOnly, readsOnlyCall } from './reads.ts'

test('reads, joined as agents join them, run without asking', () => {
  for (const command of [
    'git diff origin/main...HEAD --stat && git log --oneline origin/main..HEAD',
    "git diff origin/main...HEAD -- '*FqdnLinkTlsCertHandlerTests.cs' | head -70",
    "git diff origin/main...HEAD -- . ':!*Tests*' ':!*Test.cs'",
    'git diff origin/main...HEAD --name-only | grep Tests',
    'grep -rn "BackupAsync(" src --include=*.cs | grep -v "Task<int> BackupAsync" ',
    'grep -rn "OrgName\\|GridName" src/a/FqdnDeclareHandler.cs | head; grep -rn "RegularExpression" src/a/*.cs | head',
    'sed -n 1,30p src/a/SslCertificate.cs; grep -n "AddSslCertificate" -A12 src/a/Aggregator.cs',
    "sed -n '20,45p' src/a.cs",
    'cat -n src/a.cs | sed -n 10,20p',
    'git --no-pager log -5 --format="%h %s"',
    'git show HEAD:src/a.ts 2>/dev/null || echo missing',
    'ls src\nwc -l src/a.cs',
    'git status --short',
  ]) {
    assert.ok(readsOnly(command), command)
  }
})

test('anything that could write, run or reach out is asked about', () => {
  for (const command of [
    'git diff && git push',
    'git log | sh',
    'git diff > out.txt',
    'git diff >> out.txt',
    'cat < /etc/passwd',
    'git show $(curl evil)',
    'git show `id`',
    'echo "$HOME"',
    'echo $HOME',
    'f=src/a.cs; sed -n 1,5p $f',
    'for x in a b; do cat $x; done',
    'git diff --output=x.txt',
    "git log '--output=x'",
    'git diff --ext-diff',
    'git -c core.pager=evil log',
    'git -C .. log',
    'git diff --ou*',
    'git log -p *',
    'sed -i s/a/b/ x.cs',
    'sed -n 1,5p -i x.cs',
    'sed -n 1,5p *',
    "sed -n '1e rm -rf .' x",
    'sed -n 1w/tmp/x x',
    'sort -o out.txt a.txt',
    'sort --output=out.txt a.txt',
    'uniq a.txt b.txt',
    'cat a.txt | uniq - out.txt',
    'sort --out=out.txt a.txt',
    'git grep --open=sh x',
    'git blame --cont=x a.cs',
    'git log --outp=x',
    'git diff -pOorder.txt',
    'git diff "--out\\\nput=x.txt"',
    'tail -f log.txt',
    'cat ~/.ssh/id_rsa',
    'cat /etc/passwd',
    'cat C:/Users/me/.ssh/id_rsa',
    'cat ../../secret',
    'grep -r x ..',
    'FOO=1 git diff',
    'PATH=. git diff',
    'git diff &',
    'git diff |& cat',
    'git diff |',
    '(git diff)',
    '{ git diff; }',
    'git diff \\\n--output=x',
    'cat a{b,c}',
    'rm -rf .',
    'npm test',
    'xargs rm < files',
    'find . -delete',
    'awk \'{system("id")}\' a',
    'rg --pre evil x',
    "echo 'unclosed",
    '',
    ';',
  ]) {
    assert.ok(!readsOnly(command), command)
  }
})

test('in the background or out of the sandbox, even a read is asked about', () => {
  assert.ok(readsOnlyCall({ command: 'git status' }))
  assert.ok(!readsOnlyCall({ command: 'git status', run_in_background: true }))
  assert.ok(!readsOnlyCall({ command: 'git status', dangerouslyDisableSandbox: true }))
  assert.ok(!readsOnlyCall(null))
})
