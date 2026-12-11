# Sprocket

[![Latest release](https://img.shields.io/github/v/release/lmenard-chaps/Sprocket)](https://github.com/lmenard-chaps/Sprocket/releases/latest)
[![CI](https://github.com/lmenard-chaps/Sprocket/actions/workflows/ci.yml/badge.svg)](https://github.com/lmenard-chaps/Sprocket/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Sprocket runs Claude agent workflows on your Jira tickets, from your own computer.**

You describe a workflow in a YAML file: plan, get approval, fix, open a pull request, review, fix what blocks. Sprocket
runs it on a ticket. Agents work in the ticket's git worktree, you approve what matters, and everything they do is
recorded.

Website: <https://lmenard-chaps.github.io/Sprocket/> · Windows only for now.

![Sprocket's Overview: what waits on you, what runs now, the latest events](site/img/overview-light.png)

<table>
  <tr>
    <td><img src="site/img/runs-light.png" alt="A run waiting for approval"><br><sub>A run stopped at an approval step</sub></td>
    <td><img src="site/img/workflows-light.png" alt="The workflow graph editor"><br><sub>The workflow editor</sub></td>
  </tr>
  <tr>
    <td><img src="site/img/agents-light.png" alt="Agent types"><br><sub>Agent types</sub></td>
    <td><img src="site/img/connect-light.png" alt="Connect"><br><sub>Connect: Tracket, MCP servers, triggers, local API</sub></td>
  </tr>
</table>

<sub>Screenshots with made-up tickets.</sub>

## Install

1. Install [Claude Code](https://claude.com/claude-code) and sign in (`claude --version` should work).
2. Download the **Sprocket_<version>_x64-setup.exe** installer from the [latest release](https://github.com/lmenard-chaps/Sprocket/releases/latest) and run it.
3. Open Sprocket. It keeps running in the tray when you close the window.

Installed apps update themselves: a band under the header offers each new version.

## How it works

- **Workflows are files.** They live in `%APPDATA%\com.sprocket.app\workflows\*.yaml`, readable and easy to keep in git.
  Several examples ship in [workflows/](workflows) (fix a bug, build a feature, review a pull request…).
- **Agent types are shared roles.** A planner, a builder, a reviewer: each has a model, tools, instructions and a
  policy for when it must ask you. They live in [agents/](agents).
- **A run takes one ticket through a workflow.** Steps can be an agent, a condition, a switch, a script, a loop,
  parallel branches, an approval, an action in another tool, or another workflow. Agents can work as a team on one
  step, and can ask each other questions.
- **You stay in control.** Approval steps wait for you for as long as it takes. Tool calls follow each agent's
  policy, and a rejection sends the run back to an earlier step with your reason.
- **Everything is recorded.** Runs, steps, agent conversations, approvals and an activity log are in a local SQLite
  database.

A taste of a workflow:

```yaml
name: Fix a bug
steps:
- id: plan
  agent: planner
  instructions: Read the ticket and the code it concerns, then write a short plan. Do not change any file.
- id: approve
  approval:
    summary: steps.plan.output
  onReject: plan
- id: fix
  agent: fixer
  input: steps.plan.output
  instructions: Fix the bug as planned, add a test that fails without the fix, and run the tests.
```

## Starts from

- **Sprocket itself**: Run now, a schedule, another workflow ending, or a webhook.
- **Tracket**, the Jira client: start work on a ticket and follow the run from it.
- **LeafDiff**, the pull request app: review, explain or fix a pull request with a workflow.

Both apps talk to Sprocket through a token-protected API on `127.0.0.1:47821`. See [docs/openapi.yaml](docs/openapi.yaml).

## Screens

| Screen | What it is for |
| --- | --- |
| Overview | What waits on you, what runs now, the latest events |
| Runs | A board of runs; each opens as a graph of steps with output, log and the agent's session |
| Workflows | A graph editor: drag to link, add steps, set each in the inspector |
| Agents | The agent types, what went wrong for each, and reviewed proposals to improve their instructions |
| Connect | Tracket, the agents' MCP servers, triggers and the local API |

`Ctrl K` opens a command palette.

## Safety

- Agents run on your computer, with your Claude Code sign-in and your MCP servers.
- On a pull request, the code is someone else's: its `.claude/` settings, hooks and `CLAUDE.md` are not loaded, every
  file change waits for your approval, and a shell command that does more than read is judged against
  `permissions.yaml`.
- Findings and suggested changes from agents are untrusted text and are never applied by themselves.
- Script steps receive run values only through `env` and stdin, never spliced into the command.

## Documentation

- [Reference](docs/REFERENCE.md): every step, trigger, screen and API call
- [Architecture](docs/ARCHITECTURE.md) and its [decisions](docs/adr)
- [Developing and releasing](docs/DEVELOPING.md): build, test, changesets, signing
- [Changelog](CHANGELOG.md)

## Build from source

Needs Node 22, Rust 1.90+ with the MSVC toolchain, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run host:install
npm run host:build
npm run tauri dev
```

## License

MIT, see [LICENSE](LICENSE). Some UI code is adapted from Tracket, MIT, Copyright (c) 2026 Hydhen.
