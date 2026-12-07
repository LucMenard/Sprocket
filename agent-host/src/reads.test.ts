import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fromFolder, readsOnly, readsOnlyCall, runsGh, simpleCommands } from './reads.ts'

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
    `cd src/k8s && grep -n "services\\|domain" a.tf | head -30; sed -n '/variable "services"/,/^}/p' variables.tf; grep -rn "tpl\\|\\.Values.services" charts/ | head`,
    "sed -n '/^resource/,+12p' a.tf",
    "sed -n '/TODO/Ip' a.cs",
    "sed -n '/a\\/b/,$p' a.cs",
    "sed -n '/\\/api\\/v1/p' a.cs",
    "sed -n '12,/^}/p' a.cs",
    'cat -n src/a.cs | sed -n 10,20p',
    'git --no-pager log -5 --format="%h %s"',
    'git show HEAD:src/a.ts 2>/dev/null || echo missing',
    'ls src\nwc -l src/a.cs',
    'git status --short',
    'find . -name "*.yaml" | head',
    'find src -type f -name "*.cs" -newer a.txt | wc -l',
    'grep -rnE "foo$|bar$" src',
    'grep -rn "/api/v1" src --include=*.{yaml,yml}',
    'grep -rn foo src || true',
    'git -C src log --oneline -5',
    'git branch --show-current',
    'git branch -a',
    'git remote -v',
    'git ls-tree -r HEAD',
    'git cat-file -p HEAD:a.ts',
    'git rev-list --count HEAD',
    'git grep -n foo -- src',
    'diff a.txt b.txt',
    'test -f a.txt && cat a.txt',
    'cat a{b,c}',
    'cd src/k8s/shared-apps/StandaloneInferenceServer && grep -rn -i "NetworkPolicy\\|AuthorizationPolicy\\|kind: Service" --include=*.yaml --include=*.gotmpl --include=*.tpl . | head -50',
  ]) {
    assert.ok(readsOnly(command), command)
  }
})

test('anything that could write, run or reach out is asked about', () => {
  for (const command of [
    'find . -exec rm {} ;',
    'find . -name x -delete',
    'find . -fprint out.txt',
    'find . -execdir sh -c x ;',
    'find /etc -name x',
    'find *.yaml',
    'grep -e foo /etc/passwd',
    'grep -rn foo /etc/passwd',
    'grep -rnf /etc/passwd src',
    'grep --file=/etc/passwd src',
    'grep -1e foo /etc/passwd',
    'grep "$HOME" a',
    'grep "$(id)" a',
    'grep "$1" a',
    'echo "${x}"',
    'ls {a,b}/../x',
    'ls .{,}.',
    'ls {/etc,b}',
    'ls {a..z}',
    'ls {a}',
    'ls {',
    'git -C ../x log',
    'git -C /x log',
    'git -C src',
    'git branch newbranch',
    'git branch -D main',
    'git branch --list x',
    'git remote add x y',
    'git remote remove origin',
    'git grep -O less foo',
    'git grep --open-files-in-pager=sh foo',
    'git cat-file --filters HEAD:a.ts',
    'cd',
    'cd ..',
    'cd ../x && ls',
    'cd /etc && ls',
    'cd C:/x && ls',
    'cd - && ls',
    'cd a b && ls',
    'cd src/* && ls',
    'cd "$HOME" && ls',
    'git diff && git push',
    'git log | sh',
    'git diff > out.txt',
    'git diff >> out.txt',
    'cat < /etc/passwd',
    'git show $(curl evil)',
    'git show `id`',
    'echo "$HOME"',
    'echo $HOME',
    'sed -n 1,5p $f',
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
    "sed -n '/x/w out.txt' a.cs",
    "sed -n '/x/e' a.cs",
    "sed -n '/x/,/y/p;w out.txt' a.cs",
    "sed -n '/x/{p;w out.txt}' a.cs",
    "sed -n '/x/p\nw out.txt' a.cs",
    "sed -n '/x/r /etc/passwd' a.cs",
    "sed -n '/x/,/y/!d' a.cs",
    "sed -n '//p' a.cs",
    "sed -n '/x/pw out.txt' a.cs",
    "sed '/x/,/y/p' a.cs",
    "sed -n '/x/p' /etc/passwd",
    "sed -n '/x/p' ../a.cs",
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
    'cat a{b,/etc/passwd}',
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

test('climbing with .. is a read only for agents in the user\'s own repositories', () => {
  const up = 'grep -n "a\\|b" -r ../../ --include=*.md 2>/dev/null | grep -v node_modules | head'
  assert.ok(!readsOnly(up))
  assert.ok(readsOnly(up, true))
  assert.ok(readsOnly('cd .. && ls ../x', true))
  assert.ok(readsOnlyCall({ command: up }, true))
  for (const command of ['cat /etc/passwd', 'ls C:/x', 'cd /etc && ls', 'grep -rn x ../../ > out.txt', 'rm -rf ..', 'cat --file=/etc/passwd']) {
    assert.ok(!readsOnly(command, true), command)
  }
})

test('in the job\'s folder, an absolute path reads like a relative one', () => {
  const pr = { root: 'C:\\work\\repo\\.claude\\worktrees\\pr-12' }
  for (const command of [
    'cd C:/work/repo/.claude/worktrees/pr-12 && git diff origin/main...HEAD --stat',
    'cd /c/work/repo/.claude/worktrees/pr-12/src/k8s && ls charts; cat apps/otel.yaml 2>/dev/null',
    'cd "c:\\work\\repo\\.claude\\worktrees\\pr-12"',
    'cd "C:/work/repo/.claude/worktrees/pr-12/src" && git diff origin/main...HEAD -- . \':!*.lock.hcl\'',
    'cat C:/work/repo/.claude/worktrees/pr-12/a.txt',
    'cat C:/work/repo/.claude/worktrees/pr-12/src/../a.txt',
    'git -C /c/work/repo/.claude/worktrees/pr-12 log --oneline',
    'grep -rn x --file=C:/work/repo/.claude/worktrees/pr-12/patterns.txt src',
  ]) {
    assert.ok(readsOnly(command, false, pr), command)
    assert.ok(!readsOnly(command), command)
  }
  for (const command of [
    'cd C:/work/repo/.claude/worktrees/pr-123 && ls',
    'cd C:/work/repo/.claude/worktrees && ls',
    'cd C:/work/repo/.claude/worktrees/pr-12/.. && ls',
    'cat C:/work/repo/.claude/worktrees/pr-12/../../../secrets.txt',
    'cat /c/Users/me/.ssh/id_rsa',
    'cat D:/work/repo/.claude/worktrees/pr-12/a.txt',
    'cat C:a.txt',
    'cat /etc/passwd',
    'cat /work/repo/.claude/worktrees/pr-12/a.txt',
    'cat //server/share/a.txt',
    'cat \\\\server\\share\\a.txt',
    'cd C:/work/repo/.claude/worktrees/pr-12 && cat ../a.txt',
    'cd C:/work/repo/.claude/worktrees/pr-12 && rm a.txt',
  ]) {
    assert.ok(!readsOnly(command, false, pr), command)
    assert.ok(!readsOnly(command, true, pr) || command.includes('cat ../a.txt'), command)
  }
  // The job's folder as the core may write it: resolved, or with `/`
  for (const root of ['\\\\?\\C:\\work\\pr-12', 'C:/work/pr-12', 'c:\\Work\\PR-12\\']) {
    assert.ok(readsOnly('cd C:/work/pr-12/src && ls', false, { root }), root)
    assert.ok(readsOnly('cat ../a.txt', false, { root, at: '\\\\?\\C:\\work\\pr-12\\src' }), root)
    assert.ok(!readsOnly('cd C:/work/pr-123 && ls', false, { root }), root)
    assert.ok(!readsOnly('cat ../../a.txt', false, { root, at: 'C:\\work\\pr-12\\src' }), root)
  }
  assert.ok(!readsOnly('cd C:/work/pr-12 && ls', false, { root: '\\\\?\\UNC\\server\\share\\pr-12' }))
  const unix = { root: '/work/pr-12' }
  assert.ok(readsOnly('cd /work/pr-12/src && ls', false, unix))
  assert.ok(!readsOnly('cd /work/pr-123 && ls', false, unix))
  assert.ok(!readsOnly('cat /c/work/pr-12/a.txt', false, unix))
  assert.ok(readsOnlyCall({ command: 'cd C:/work/repo/.claude/worktrees/pr-12 && git status' }, false, pr))
})

test('on a pull request, .. reads when the shell\'s folder is known and it stays in the job\'s folder', () => {
  const root = 'C:\\work\\pr-12'
  const deep = { root, at: 'C:\\work\\pr-12\\src\\k8s\\cloudPrem' }
  for (const command of [
    'grep -rn x catalog | head; git -C ../../.. log --oneline origin/main --grep=9065 | head',
    'cat ../../README.md',
    'ls ..',
    'cd ../.. && ls',
    'grep -rn x --include=*.tf ../modules',
  ]) {
    assert.ok(readsOnly(command, false, deep), command)
    assert.ok(!readsOnly(command, false, { root }), command)
    assert.ok(!readsOnly(command, false, { root, at: root }), command)
  }
  for (const command of [
    'cat ../../../../secrets.txt',
    'git -C ../../../.. log',
    // git reads from the folder `-C` names: the next `..` climbs from there
    'git -C ../../.. diff -- ../x',
    'git -C ../../.. log --format=../x',
    // After a `cd`, the shell is elsewhere
    'cd ../.. && cat ../x',
    'cd src; cat ../x',
    'cat ../a.txt > ../b.txt',
  ]) {
    assert.ok(!readsOnly(command, false, deep), command)
  }
  // A folder the hook reports in a form that isn't the job's: nothing is known
  assert.ok(!readsOnly('ls ..', false, { root, at: 'src/k8s' }))
  // Such a command runs from the folder it was judged from, or not at all
  assert.deepEqual(fromFolder({ command: 'ls ..; cat ../a.txt', timeout: 5 }, deep.at), {
    command: "cd 'C:\\work\\pr-12\\src\\k8s\\cloudPrem' || exit 1\nls ..; cat ../a.txt",
    timeout: 5,
  })
  assert.equal(fromFolder({ command: 'ls ..' }, "C:\\work\\it's"), null)
  assert.equal(fromFolder({}, deep.at), null)
})

test('gh is asked about: agents read a pull request with the GitHub MCP server', () => {
  for (const command of [
    'gh pr view 3735 --json title,body,isDraft,comments,reviews 2>&1 | head -100',
    'gh pr view',
    'gh pr diff 12 --name-only',
    'gh pr checks 12',
    'gh pr list --state open',
    'gh pr view 12 --repo owner/name',
    'GH_HOST=github.example.com gh pr view 12 --repo owner/name --json title',
    "gh api repos/owner/name/pulls/12/comments --jq '.[] | {path, line, body}'",
    'gh api repos/owner/name/pulls/12/comments --hostname github.example.com',
    'gh repo view',
    'gh auth token',
  ]) {
    assert.ok(!readsOnly(command), command)
    assert.ok(!readsOnly(command, true, { root: 'C:\\work\\pr-12' }), command)
  }
  assert.ok(readsOnly('git check-ignore -v a/generated.yaml b/overrides.yaml'))
  // An agent type with the GitHub MCP server is refused its `gh`: where a command runs it, not where it is text
  for (const command of [
    'gh pr view 12',
    'cd C:/work/pr-12 && GH_HOST=github.example.com gh pr view 12 --repo o/n 2>&1 | head; git status',
    'git status; gh.exe api repos/o/n/pulls/1/comments',
    'gh',
    'x=$(gh pr view 12 --json body)',
    'for n in 1 2; do gh pr view $n; done',
    'echo `gh pr view 12`',
  ]) {
    assert.ok(runsGh({ command }), command)
  }
  for (const command of ['grep -rn "gh pr view" docs', 'git log --grep=gh', 'cat gh.md', 'ls .github', 'echo "use gh; or not"', "grep -n 'x' a | head"]) {
    assert.ok(!runsGh({ command }), command)
  }
  assert.ok(!runsGh(null))
  assert.ok(!runsGh({}))
})

test('a variable the command sets to a plain word reads as that word', () => {
  for (const command of [
    'f=src/Stacks/GridPublishResources.cs; grep -n "denied\\|pathRuleName\\|RewriteRuleSet\\b" $f | head -80',
    'f=src/a.cs; sed -n 1,20p $f; wc -l "$f"',
    'f=src/a.cs\ngrep -c x ${f}',
    'd=src/app; ls $d/handlers && cat "$d/a.cs" | head',
    'dir=src; f=a.cs; cat $dir/$f',
    'f="src/a.cs"; cat $f',
    "f='src/a.cs'; cat $f",
    'git status; f=a.cs; git log --oneline -- $f',
    'p=TODO; grep -rn "$p: " src',
  ]) {
    assert.ok(readsOnly(command), command)
  }
  for (const command of [
    // Not set here, or not as one plain word
    'cat $f',
    'cat $HOME/.ssh/id_rsa',
    'f=src/a.cs; cat $g',
    'f=src/a.cs; cat $file',
    'f=src/a.cs; cat ${f%.cs}.txt',
    'f=src/a.cs; cat ${f:-/etc/passwd}',
    'f="a b"; cat $f',
    'f=*; cat $f',
    'f=$(cat x); cat $f',
    'f=~; cat $f/.ssh/id_rsa',
    'f=; cd $f && cat .ssh/id_rsa',
    // Names a shell or a program reads
    'PATH=.; ls',
    'path=.; ls',
    'IFS=/; cat a',
    'GIT_DIR=x; git log',
    'https_proxy=x; git log',
    // Set twice, or not for sure: the word in it can't be told
    'f=a.cs; f=b.cs; cat $f',
    'true && f=a.cs; cat $f',
    'f=a.cs && cat $f',
    'false || d=src; cd $d && cat .ssh/id_rsa',
    'f=a.cs | cat; cat $f',
    // Not a variable set: a program's name, or its environment
    "'d=src'; cd $d && cat .ssh/id_rsa",
    '"d=src"; cd $d',
    "d'='src; cd $d",
    'd=src cat a',
    'd=src; e=$d cat a',
    // What it holds is checked where it is used
    'f=/etc/passwd; cat $f',
    'f=../a.txt; cat $f',
    'd=..; cat $d/a.txt',
    'f=a.txt; rm $f',
    'f=-delete; find . $f',
    'f=--output=x; git diff $f',
    'f=1e; sed -n "${f} rm -rf ." x',
    'f=a.cs; cat $f > b.cs',
    'f=a.cs; cat `echo $f`',
    'f=a.cs;',
  ]) {
    assert.ok(!readsOnly(command), command)
  }
  // An escaped `$` is text, not a variable
  assert.deepEqual(simpleCommands('f=a.cs; grep "\\$f" $f')?.map((c) => c.map((w) => w.text)), [['grep', '$f', 'a.cs']])
  assert.deepEqual(simpleCommands("f=a.cs; grep '$f' x")?.map((c) => c.map((w) => w.text)), [['grep', '$f', 'x']])
  // In the job's folder, an absolute word is as good in a variable
  assert.ok(readsOnly('d=C:/work/pr-12/src; ls $d', false, { root: 'C:\\work\\pr-12' }))
  assert.ok(!readsOnly('d=C:/work/pr-123/src; ls $d', false, { root: 'C:\\work\\pr-12' }))
})

test('a glob that stays under what it starts with reads for git, find, sed and tail too', () => {
  for (const command of [
    'git diff origin/main...HEAD -- src/Scloud.Application src/*/CommandHandlers src/*/Abstractions; git diff origin/main...HEAD --name-only',
    'git log --oneline -- src/*.cs',
    'git diff HEAD~1 -- src/{a,b}/x.cs',
    'find src/*/Handlers -name "*.cs"',
    'sed -n 1,20p src/*/a.cs',
    'tail -n 5 logs/*.log',
    'git diff -- a*.cs',
  ]) {
    assert.ok(readsOnly(command), command)
  }
  for (const command of [
    // A planted file name could be an option
    'git diff *',
    'git diff -- *.cs',
    'git diff -*',
    'git log ?x',
    'git diff [a-z]*',
    'git diff {a,b}*',
    'find * -name x',
    'sed -n 1,5p *',
    // `.*` is also `.` and `..`
    'git diff -- src/.*',
    'find src/.* -name x',
    'git log -- .[a-z]*',
    // Still not a glob for a script, a folder to go to, or out of the checkout
    'sed -n /x*/p a.cs',
    'cd src/*',
    'git -C src/* log',
    'git diff -- ../*',
    'git diff -- /etc/*',
    'tail -f logs/*.log',
    'git diff --output=x* -- src/*',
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
