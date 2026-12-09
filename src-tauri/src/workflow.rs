//! Workflows are YAML files in `<data dir>/workflows`. See workflows/fix-a-bug.yaml for the format.
//! Their steps use shared agent types (`<data dir>/agents`) or ones the file defines itself.
//! A file that can't be read is reported with why, and the others still load.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

pub use crate::agent::AskPolicy;
use crate::agent::{self, AgentType, FileAgent, Problem};
use crate::expr;

/// The example copied into an empty workflows folder.
pub const EXAMPLE: (&str, &str) = ("fix-a-bug.yaml", include_str!("../../workflows/fix-a-bug.yaml"));
/// The workflow Tracket's "Ask an agent" uses, also written into an empty folder.
pub const ASK_EXAMPLE: (&str, &str) = ("ask-an-agent.yaml", include_str!("../../workflows/ask-an-agent.yaml"));
/// More examples for an empty folder, built on the shared example agents.
const MORE_EXAMPLES: [(&str, &str); 9] = [
    ("build-a-feature.yaml", include_str!("../../workflows/build-a-feature.yaml")),
    ("review-a-change.yaml", include_str!("../../workflows/review-a-change.yaml")),
    ("review-a-pull-request.yaml", include_str!("../../workflows/review-a-pull-request.yaml")),
    ("fix-a-pull-request.yaml", include_str!("../../workflows/fix-a-pull-request.yaml")),
    ("design-a-feature.yaml", include_str!("../../workflows/design-a-feature.yaml")),
    ("run-an-ops-task.yaml", include_str!("../../workflows/run-an-ops-task.yaml")),
    ("investigate-infrastructure.yaml", include_str!("../../workflows/investigate-infrastructure.yaml")),
    ("open-a-pull-request.yaml", include_str!("../../workflows/open-a-pull-request.yaml")),
    ("refine-a-ticket.yaml", include_str!("../../workflows/refine-a-ticket.yaml")),
];

// ---- The file as written ----

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileWorkflow {
    pub name: String,
    /// How many times it was saved in Sprocket, from 1; left out until it is saved again
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub offer_in_tracket: bool,
    /// Offered in LeafDiff: it can run on a GitHub pull request, whose steps read it as `{{ pr.number }}` and so on
    #[serde(default, skip_serializing_if = "is_no")]
    pub offer_for_pull_requests: bool,
    /// Runs what someone asks in words (Tracket's "Ask an agent"): its steps read it as `{{ request }}`
    #[serde(default, skip_serializing_if = "is_no")]
    pub for_requests: bool,
    #[serde(default = "one")]
    pub max_parallel_runs: u32,
    /// A board the run's agents and people share; on when left out
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub board: bool,
    /// Agent types of this workflow only; the shared ones are in `<data dir>/agents`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub agents: BTreeMap<String, FileAgent>,
    pub steps: Vec<FileStep>,
    /// Asking other agent types (`ask_agent`): who may be asked, and how often per step
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colleagues: Option<FileColleagues>,
    /// The most a team step may use; a team step can only ask for less
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_limits: Option<FileTeamLimits>,
    /// Where the editor shows the nodes someone placed by hand, by step (and `$trigger`, `$end`).
    /// Only the editor reads it; the others are laid out automatically
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<String, Point>,
    /// What else starts it, besides Tracket and Run now in Sprocket
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Trigger>,
}

/// After another workflow's run: which ends start this one.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum AfterWhen {
    /// It passed
    #[default]
    Passed,
    /// It failed (a cancelled or interrupted run doesn't count)
    Failed,
    /// It passed or failed
    Ended,
}

/// Something that starts the workflow by itself. Exactly one of `schedule`, `after` and `webhook`; the same in the
/// file and once checked.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Trigger {
    /// When: five cron fields (minute hour day month weekday), in this computer's time
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<String>,
    /// Another workflow (its id): a run of it that ends as `when` says starts this one, on the same ticket and folder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<AfterWhen>,
    /// Started by a POST to `/v1/workflows/<id>/start` on the local API, with the API token
    #[serde(default, skip_serializing_if = "is_no")]
    pub webhook: bool,
    /// The repository the run works in (a schedule or a webhook): it has no Jira ticket
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What the run is asked (`{{ request }}`); after another workflow, that run's request when left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    /// Turned off: kept as it is, but it starts nothing until it is turned on again
    #[serde(default, skip_serializing_if = "is_no")]
    pub off: bool,
}

/// A schedule's cron expression, read.
pub fn cron(expression: &str) -> Result<croner::Cron, String> {
    if expression.split_whitespace().count() != 5 {
        return Err(format!("The schedule \"{expression}\" needs five fields: minute hour day month weekday"));
    }
    croner::Cron::new(expression).parse().map_err(|e| format!("The schedule \"{expression}\" can't be read: {e}"))
}

/// Checks a trigger and tidies it (trimmed, empty text left out).
fn check_trigger(workflow: &str, for_requests: bool, t: &Trigger) -> Result<Trigger, String> {
    let text = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let t = Trigger {
        schedule: text(&t.schedule),
        after: text(&t.after),
        when: t.when,
        webhook: t.webhook,
        folder: text(&t.folder),
        request: text(&t.request),
        off: t.off,
    };
    let kinds = [t.schedule.is_some(), t.after.is_some(), t.webhook].iter().filter(|k| **k).count();
    if kinds != 1 {
        return Err("A trigger has one of `schedule`, `after` or `webhook`".into());
    }
    if let Some(expression) = &t.schedule {
        cron(expression)?;
    }
    if let Some(after) = &t.after {
        if !agent::valid_id(after) {
            return Err(format!("`after: {after}` isn't a workflow id"));
        }
        if after == workflow {
            return Err("A workflow can't start after itself".into());
        }
        if t.folder.is_some() {
            return Err("After another workflow, the run works in that run's folder: leave out `folder`".into());
        }
    } else {
        if t.when.is_some() {
            return Err("`when` goes with `after`".into());
        }
        match &t.folder {
            None => return Err("A schedule or a webhook needs the `folder` its runs work in".into()),
            Some(f) if !Path::new(f).is_absolute() => return Err(format!("The folder \"{f}\" must be a full path")),
            _ => {}
        }
    }
    if for_requests && t.schedule.is_some() && t.request.is_none() {
        return Err("This workflow runs what it is asked: give its schedule a `request`".into());
    }
    Ok(t)
}

/// A team step as written.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileTeam {
    /// Agent types working together, two or more
    pub members: Vec<String>,
    /// The member that ends the step, with `finish`
    pub lead: String,
    /// The one member that may change files; none: nobody does
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
    pub goal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileTeamLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
}

/// A team member's stop rules: turns of its session, its budget, and the team's time.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TeamLimits {
    /// Turns of each member's session
    pub max_turns: u32,
    /// Dollars each member may spend
    pub budget_usd: f64,
    /// Minutes each member may work (time waiting for a person doesn't count)
    pub minutes: u32,
}

impl Default for TeamLimits {
    fn default() -> Self {
        Self { max_turns: 40, budget_usd: 5.0, minutes: 60 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub members: Vec<String>,
    pub lead: String,
    pub writer: Option<String>,
    pub goal: String,
    pub limits: TeamLimits,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileColleagues {
    /// The agent types a step may ask; when left out, those the steps use. Empty: no asking
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_ask: Option<Vec<String>>,
    /// Asks a step may make; 3 when left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_asks: Option<u32>,
}

/// Asking other agent types, checked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Colleagues {
    pub can_ask: Vec<String>,
    pub max_asks: u32,
}

pub const DEFAULT_ASKS: u32 = 3;
pub const MAX_ASKS: u32 = 20;

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

fn one() -> u32 {
    1
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

fn is_no(b: &bool) -> bool {
    !*b
}

/// A step as written. Which fields it has says what it is:
/// - `agent` (and nothing below): an agent does the work; `output` asks it for a JSON result
/// - `approval`: waits for someone to approve; `onReject` sends the run back to an earlier step
/// - `action` (with the `agent` that does it): one thing done in another tool, such as a Jira comment
/// - `if` with `then` and `else`: takes one branch or the other
/// - `forEach` with `steps`: does those steps for each item of a list, `parallel` at a time
/// - `branches`: lists of steps that run at the same time; the next step waits for all of them
/// - `team`: several agent types working on the step together over the board; the lead finishes it
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileStep {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<FileApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, rename = "if", skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Vec<FileStep>>,
    #[serde(default, rename = "else", skip_serializing_if = "Option::is_none")]
    pub otherwise: Option<Vec<FileStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_each: Option<String>,
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_item_failure: Option<ItemFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<FileStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<Vec<Vec<FileStep>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<FileTeam>,
    /// A switch: the expression whose value picks one of `cases` (by its name), else `default`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cases: Option<Vec<FileCase>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Vec<FileStep>>,
    /// Another workflow to run on the same ticket, by its file name; `input` becomes its request
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<String>,
    /// For a launch step: the ticket that run works on (`SIS-301`, or `SIS-301 Its title`); the run's own when left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// A command or script run on this computer, in the run's folder; `input` goes to its stdin
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<Script>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<BTreeMap<String, OutputType>>,
    /// An agent step that reports each problem it finds with `report_finding` (a review)
    #[serde(default, skip_serializing_if = "is_no")]
    pub findings: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_reject: Option<String>,
}

#[derive(Deserialize, Serialize, Default, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct FileApproval {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// One case of a switch: the value it matches, as text, and its steps.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct FileCase {
    pub case: String,
    pub steps: Vec<FileStep>,
}

/// The type of one field of an agent's JSON output.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
pub enum OutputType {
    #[serde(rename = "text")]
    Text,
    #[serde(rename = "number")]
    Number,
    #[serde(rename = "yes/no")]
    YesNo,
    #[serde(rename = "list")]
    List,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// A comment on the run's Jira ticket
    #[default]
    Comment,
    /// Moves the ticket to the status `to`
    Status,
    /// A message to the Slack channel `to`
    Slack,
    /// Anything else, said in `text`
    Other,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Action {
    #[serde(rename = "do")]
    pub kind: ActionKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// What runs a script step's text.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    /// Git Bash on Windows: one command, or a whole script
    #[default]
    Bash,
    Python,
}

/// A script step: its text runs as written. Values from the run never go into the text, where a ticket or a
/// webhook's request could turn into commands: they reach the script as environment variables (`env`) or on stdin.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Script {
    #[serde(default)]
    pub shell: Shell,
    pub run: String,
    /// Stopped and failed after this long; 10 when left out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// Environment variables, each a template: `BRANCH: "{{ steps.plan.output.branch }}"`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

pub const SCRIPT_MINUTES: u32 = 10;
pub const MAX_SCRIPT_MINUTES: u32 = 240;
/// What a script step gives the steps after it: `steps.<id>.output.exit_code` and so on.
pub const SCRIPT_OUTPUT: [&str; 3] = ["exit_code", "stdout", "stderr"];

/// A script's text with a `{{ steps.… }}` (or `request`, `pr`, a loop's item) in it: someone expected it filled in.
/// Other `{{` are the script's own, such as a Python f-string's.
fn looks_like_template(text: &str, items: &[String]) -> bool {
    text.split("{{").skip(1).any(|part| {
        let inner = part.split("}}").next().unwrap_or_default().trim();
        let head = inner.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).next().unwrap_or_default();
        ["steps", "request", "pr"].contains(&head) || items.iter().any(|i| i == head)
    })
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What a loop does when one item fails.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ItemFailure {
    /// Starts no other item, and fails once the running ones end
    #[default]
    Stop,
    /// Goes on with the other items
    Continue,
}

/// Loops are capped: each item can mean an agent session.
pub const MAX_ITEMS: usize = 50;
pub const MAX_PARALLEL: u32 = 10;

// ---- What the rest of the app uses ----

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum StepKind {
    Agent,
    Approval,
    Action,
    Condition,
    ForEach,
    /// Branches that run at the same time
    Parallel,
    /// Agent types working on one step together
    Team,
    /// Another workflow, run on the same ticket; the step ends when that run does
    Launch,
    /// One branch out of several, picked by a value
    Switch,
    /// A command or script run on this computer; gives its exit code and output
    Script,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OutputField {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: OutputType,
}

/// A step, checked. Also what the editor sends back, and what a run keeps of its workflow (older runs
/// have only the first fields, hence the defaults).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    /// For agent steps, what the agent gets (`steps.plan.output`); for approvals, the summary shown
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub on_reject: Option<String>,
    /// The fields of an agent step's JSON output; none for a text answer
    #[serde(default)]
    pub output: Vec<OutputField>,
    /// An agent step that reports each problem it finds with `report_finding`
    #[serde(default)]
    pub findings: bool,
    #[serde(default)]
    pub action: Option<Action>,
    #[serde(default, rename = "if")]
    pub condition: Option<String>,
    #[serde(default)]
    pub then: Vec<Step>,
    #[serde(default, rename = "else")]
    pub otherwise: Vec<Step>,
    #[serde(default)]
    pub for_each: Option<String>,
    #[serde(default, rename = "as")]
    pub item: Option<String>,
    #[serde(default = "one")]
    pub parallel: u32,
    #[serde(default)]
    pub on_item_failure: ItemFailure,
    /// A loop's steps
    #[serde(default)]
    pub steps: Vec<Step>,
    /// A parallel group's branches
    #[serde(default)]
    pub branches: Vec<Vec<Step>>,
    /// A team step's members, lead, writer, goal and limits
    #[serde(default)]
    pub team: Option<Team>,
    /// A launch step's workflow, by its id
    #[serde(default)]
    pub launch: Option<String>,
    /// A launch step's ticket, a template: `{{ subtask }}`; none: the run's own ticket
    #[serde(default)]
    pub ticket: Option<String>,
    /// A switch's expression; its cases are `cases` (the values) with `branches` (their steps), its default `else`
    #[serde(default)]
    pub switch: Option<String>,
    #[serde(default)]
    pub cases: Vec<String>,
    /// A script step's shell, text, time limit and environment
    #[serde(default)]
    pub script: Option<Script>,
}

impl Step {
    /// The steps inside this one: both branches of a condition, a loop's steps.
    pub fn children(&self) -> impl Iterator<Item = &Step> {
        self.then.iter().chain(&self.otherwise).chain(&self.steps).chain(self.branches.iter().flatten())
    }

    /// The JSON schema an agent step's output must follow.
    pub fn output_schema(&self) -> Option<serde_json::Value> {
        if self.output.is_empty() {
            return None;
        }
        let properties: serde_json::Map<String, serde_json::Value> = self
            .output
            .iter()
            .map(|f| {
                let schema = match f.kind {
                    OutputType::Text => serde_json::json!({ "type": "string" }),
                    OutputType::Number => serde_json::json!({ "type": "number" }),
                    OutputType::YesNo => serde_json::json!({ "type": "boolean" }),
                    OutputType::List => serde_json::json!({ "type": "array", "items": { "type": "string" } }),
                };
                (f.name.clone(), schema)
            })
            .collect();
        let required: Vec<&str> = self.output.iter().map(|f| f.name.as_str()).collect();
        Some(serde_json::json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false }))
    }

    /// Back to the file's form.
    pub fn to_file(&self) -> FileStep {
        let text = |t: &Option<String>| t.as_ref().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let steps = |list: &[Step]| Some(list.iter().map(Step::to_file).collect::<Vec<_>>());
        let mut f = FileStep { id: self.id.trim().to_string(), ..Default::default() };
        match self.kind {
            StepKind::Agent => {
                f.agent = self.agent.clone();
                f.instructions = text(&self.instructions);
                f.input = text(&self.input);
                if !self.output.is_empty() {
                    f.output = Some(self.output.iter().map(|o| (o.name.trim().to_string(), o.kind)).collect());
                }
                f.findings = self.findings;
            }
            StepKind::Approval => {
                f.approval = Some(FileApproval { summary: text(&self.input) });
                f.on_reject = text(&self.on_reject);
            }
            StepKind::Action => {
                f.agent = self.agent.clone();
                let a = self.action.clone().unwrap_or_default();
                f.action = Some(Action { kind: a.kind, text: a.text.trim().to_string(), to: text(&a.to) });
            }
            StepKind::Condition => {
                f.condition = text(&self.condition);
                f.then = steps(&self.then);
                f.otherwise = steps(&self.otherwise);
            }
            StepKind::ForEach => {
                f.for_each = text(&self.for_each);
                f.item = text(&self.item).filter(|i| i != "item");
                f.parallel = Some(self.parallel).filter(|&p| p > 1);
                f.on_item_failure = Some(self.on_item_failure).filter(|&p| p != ItemFailure::Stop);
                f.steps = steps(&self.steps);
            }
            StepKind::Parallel => {
                f.branches = Some(self.branches.iter().map(|b| b.iter().map(Step::to_file).collect()).collect());
            }
            StepKind::Team => {
                let t = self.team.clone().unwrap_or_else(|| Team { members: vec![], lead: String::new(), writer: None, goal: String::new(), limits: TeamLimits::default() });
                f.team = Some(FileTeam {
                    members: t.members,
                    lead: t.lead,
                    writer: t.writer.filter(|w| !w.is_empty()),
                    goal: t.goal.trim().to_string(),
                    max_turns: Some(t.limits.max_turns),
                    budget_usd: Some(t.limits.budget_usd),
                    minutes: Some(t.limits.minutes),
                });
            }
            StepKind::Switch => {
                f.switch = text(&self.switch);
                f.cases = Some(
                    self.cases
                        .iter()
                        .zip(&self.branches)
                        .map(|(case, b)| FileCase { case: case.trim().to_string(), steps: b.iter().map(Step::to_file).collect() })
                        .collect(),
                );
                f.default = Some(self.otherwise.iter().map(Step::to_file).collect()).filter(|d: &Vec<FileStep>| !d.is_empty());
            }
            StepKind::Launch => {
                f.launch = text(&self.launch);
                f.ticket = text(&self.ticket);
                f.input = text(&self.input);
            }
            StepKind::Script => {
                let s = self.script.clone().unwrap_or_default();
                f.script = Some(Script {
                    shell: s.shell,
                    // Kept as written but for trailing blank lines: indentation matters in Python
                    run: s.run.trim_end().to_string(),
                    minutes: s.minutes.filter(|&m| m != SCRIPT_MINUTES),
                    env: s.env.into_iter().map(|(k, v)| (k.trim().to_string(), v)).filter(|(k, _)| !k.is_empty()).collect(),
                });
                f.input = text(&self.input);
            }
        }
        f
    }
}

/// Where a step is in its workflow.
pub struct Place<'a> {
    pub step: &'a Step,
    /// The steps of its block (its branch, its loop, or the workflow's), and where it is in them
    pub block: &'a [Step],
    pub index: usize,
    /// The loops around it, outermost first
    pub loops: Vec<&'a Step>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    /// The file name without `.yaml`
    pub id: String,
    pub name: String,
    /// How many times it was saved in Sprocket, from 1 (older runs' snapshots: 1)
    #[serde(default = "one")]
    pub version: u32,
    pub description: String,
    pub offer_in_tracket: bool,
    /// Offered in LeafDiff, on a pull request
    #[serde(default)]
    pub offer_for_pull_requests: bool,
    /// Runs what someone asks in words
    #[serde(default)]
    pub for_requests: bool,
    pub max_parallel_runs: u32,
    /// Runs have a board (older runs' snapshots: yes)
    #[serde(default = "yes")]
    pub board: bool,
    pub file: String,
    /// The agent types its steps use, resolved: its own first, then the shared ones
    pub agents: Vec<AgentType>,
    pub steps: Vec<Step>,
    /// Nodes placed by hand in the editor
    #[serde(default)]
    pub layout: BTreeMap<String, Point>,
    /// Who the steps may ask, and how often (older runs: nobody)
    #[serde(default)]
    pub colleagues: Colleagues,
    /// The most a team step may use
    #[serde(default)]
    pub team_limits: TeamLimits,
    /// What else starts it (older runs' snapshots: none)
    #[serde(default)]
    pub triggers: Vec<Trigger>,
}

impl Workflow {
    /// Whether Tracket lists it: a workflow offered there, or one that runs what someone asks (its "Ask an agent").
    /// One that runs what is asked on a pull request is LeafDiff's (its Fix), and not Tracket's unless offered there too.
    pub fn offered_in_tracket(&self) -> bool {
        self.offer_in_tracket || (self.for_requests && !self.offer_for_pull_requests)
    }

    /// Every step, nested ones included, in the order they are written.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn all_steps(&self) -> Vec<&Step> {
        fn walk<'a>(steps: &'a [Step], out: &mut Vec<&'a Step>) {
            for s in steps {
                out.push(s);
                walk(&s.then, out);
                walk(&s.otherwise, out);
                walk(&s.steps, out);
                for b in &s.branches {
                    walk(b, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.steps, &mut out);
        out
    }

    pub fn find(&self, id: &str) -> Option<Place<'_>> {
        fn search<'a>(block: &'a [Step], id: &str, loops: &mut Vec<&'a Step>) -> Option<Place<'a>> {
            for (index, step) in block.iter().enumerate() {
                if step.id == id {
                    return Some(Place { step, block, index, loops: loops.clone() });
                }
                for branch in [&step.then, &step.otherwise].into_iter().chain(&step.branches) {
                    if let Some(found) = search(branch, id, loops) {
                        return Some(found);
                    }
                }
                loops.push(step);
                let found = search(&step.steps, id, loops);
                loops.pop();
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        search(&self.steps, id, &mut Vec::new())
    }
}

#[derive(Serialize, Default, Debug)]
pub struct WorkflowList {
    pub workflows: Vec<Workflow>,
    pub problems: Vec<Problem>,
}

/// An `input` or approval `summary` is a template; a bare `steps.plan.output` reads as `{{ steps.plan.output }}`.
pub fn as_template(text: &str) -> std::borrow::Cow<'_, str> {
    let t = text.trim();
    if !t.contains("{{") && t.starts_with("steps.") && !t.contains(char::is_whitespace) {
        return format!("{{{{ {t} }}}}").into();
    }
    text.into()
}

/// What a step can read at its place: earlier steps (with the fields of their JSON output), and the
/// items of the loops around it.
#[derive(Clone, Default)]
struct Visible {
    /// None: the step gives text (or, for a loop, a list); only `steps.<id>.output` as a whole
    steps: BTreeMap<String, Option<Vec<String>>>,
    items: Vec<String>,
}

impl Visible {
    fn check(&self, text: &str, what: &str) -> Result<(), String> {
        let e = expr::parse(text).map_err(|e| format!("{what}: {e}"))?;
        self.paths(&e, what)
    }

    fn check_template(&self, text: &str, what: &str) -> Result<(), String> {
        for (_, e) in expr::template_parts(&as_template(text)).map_err(|e| format!("{what}: {e}"))? {
            self.paths(&e, what)?;
        }
        Ok(())
    }

    fn paths(&self, e: &expr::Expr, what: &str) -> Result<(), String> {
        for path in e.paths() {
            let name = &path[0];
            // What someone asked for, on a run started from a request; the pull request a run works on (null otherwise)
            if name == "request" || name == "pr" {
                continue;
            }
            if name != "steps" {
                if !self.items.contains(name) {
                    return Err(format!(
                        "{what}: `{name}` is unknown. Read a step with steps.<step>.output, or the item of a loop around it"
                    ));
                }
                continue;
            }
            let (Some(step), Some("output")) = (path.get(1), path.get(2).map(String::as_str)) else {
                return Err(format!("{what}: write steps.<step>.output"));
            };
            let Some(fields) = self.steps.get(step) else {
                return Err(format!(
                    "{what}: no earlier step `{step}` to read here (steps inside a loop or another branch can't be read from outside)"
                ));
            };
            if let Some(field) = path.get(3) {
                match fields {
                    Some(fields) if fields.contains(field) => {}
                    Some(_) => return Err(format!("{what}: the output of `{step}` has no field `{field}`")),
                    None => return Err(format!("{what}: `{step}` gives text, not JSON fields like `{field}`")),
                }
            }
        }
        Ok(())
    }
}

struct Checker<'a> {
    /// The workflow's own id: it can't launch itself
    workflow: &'a str,
    own: &'a BTreeMap<String, FileAgent>,
    shared: &'a BTreeMap<String, AgentType>,
    seen: HashSet<String>,
    used: Vec<AgentType>,
    /// The workflow has a board (teams need it)
    board: bool,
    team_limits: TeamLimits,
}

impl Checker<'_> {
    fn agent(&mut self, step: &str, name: &str) -> Result<(), String> {
        let found = match self.own.get(name) {
            Some(own) => AgentType::from_file(name, own.clone(), false),
            None => self
                .shared
                .get(name)
                .cloned()
                .ok_or_else(|| format!("Step `{step}` uses the agent type `{name}`, which doesn't exist"))?,
        };
        if !self.used.iter().any(|a| a.id == found.id) {
            self.used.push(found);
        }
        Ok(())
    }

    fn block(&mut self, steps: Vec<FileStep>, vis: &mut Visible) -> Result<Vec<Step>, String> {
        let mut out: Vec<Step> = Vec::with_capacity(steps.len());
        for s in steps {
            let step = self.step(s, vis, &out)?;
            out.push(step);
        }
        Ok(out)
    }

    fn step(&mut self, s: FileStep, vis: &mut Visible, before: &[Step]) -> Result<Step, String> {
        let id = s.id.clone();
        if !agent::valid_id(&id) {
            return Err(format!("Step `{id}`: a step name is lowercase letters, digits, - or _"));
        }
        if !self.seen.insert(id.clone()) {
            return Err(format!("Two steps are called `{id}`"));
        }
        let at = |field: &str| format!("Step `{id}`, {field}");
        let kinds = [
            s.approval.is_some(),
            s.action.is_some(),
            s.condition.is_some(),
            s.for_each.is_some(),
            s.branches.is_some(),
            s.team.is_some(),
            s.launch.is_some(),
            s.switch.is_some(),
            s.script.is_some(),
        ];
        let kind = match kinds.iter().filter(|k| **k).count() {
            0 if s.agent.is_some() => StepKind::Agent,
            0 => {
                return Err(format!(
                    "Step `{id}` needs one of `agent`, `approval`, `action`, `if`, `forEach`, `branches`, `team`, `launch`, `switch` or `script`"
                ))
            }
            1 => [
                StepKind::Approval,
                StepKind::Action,
                StepKind::Condition,
                StepKind::ForEach,
                StepKind::Parallel,
                StepKind::Team,
                StepKind::Launch,
                StepKind::Switch,
                StepKind::Script,
            ][kinds.iter().position(|k| *k).unwrap_or_default()],
            _ => {
                return Err(format!(
                    "Step `{id}` can be only one of an approval, an action, an `if`, a `forEach`, `branches`, a `team`, a `launch`, a `switch` or a `script`"
                ))
            }
        };
        // Fields that belong to another kind of step are a mistake, not something to ignore
        let stray = [
            ("agent", s.agent.is_some() && !matches!(kind, StepKind::Agent | StepKind::Action)),
            ("instructions", s.instructions.is_some() && kind != StepKind::Agent),
            ("input", s.input.is_some() && !matches!(kind, StepKind::Agent | StepKind::Launch | StepKind::Script)),
            ("output", s.output.is_some() && kind != StepKind::Agent),
            ("findings", s.findings && kind != StepKind::Agent),
            ("onReject", s.on_reject.is_some() && kind != StepKind::Approval),
            ("then", s.then.is_some() && kind != StepKind::Condition),
            ("else", s.otherwise.is_some() && kind != StepKind::Condition),
            ("steps", s.steps.is_some() && kind != StepKind::ForEach),
            ("as", s.item.is_some() && kind != StepKind::ForEach),
            ("parallel", s.parallel.is_some() && kind != StepKind::ForEach),
            ("onItemFailure", s.on_item_failure.is_some() && kind != StepKind::ForEach),
            ("branches", s.branches.is_some() && kind != StepKind::Parallel),
            ("team", s.team.is_some() && kind != StepKind::Team),
            ("launch", s.launch.is_some() && kind != StepKind::Launch),
            ("ticket", s.ticket.is_some() && kind != StepKind::Launch),
            ("cases", s.cases.is_some() && kind != StepKind::Switch),
            ("default", s.default.is_some() && kind != StepKind::Switch),
        ];
        if let Some((field, _)) = stray.iter().find(|(_, bad)| *bad) {
            return Err(format!("Step `{id}`: `{field}` doesn't belong on this kind of step"));
        }

        let mut step = Step {
            id: id.clone(),
            kind,
            agent: s.agent.clone(),
            instructions: s.instructions.clone(),
            input: s.input.clone(),
            on_reject: s.on_reject.clone(),
            output: Vec::new(),
            findings: s.findings,
            action: None,
            condition: s.condition.clone(),
            then: Vec::new(),
            otherwise: Vec::new(),
            for_each: s.for_each.clone(),
            item: None,
            parallel: 1,
            on_item_failure: ItemFailure::Stop,
            steps: Vec::new(),
            branches: Vec::new(),
            team: None,
            launch: None,
            ticket: None,
            switch: None,
            cases: Vec::new(),
            script: None,
        };
        let mut gives: Option<Vec<String>> = None;
        match kind {
            StepKind::Agent => {
                self.agent(&id, s.agent.as_deref().unwrap_or_default())?;
                if let Some(t) = &s.instructions {
                    vis.check_template(t, &at("instructions"))?;
                }
                if let Some(t) = &s.input {
                    vis.check_template(t, &at("input"))?;
                }
                for (name, kind) in s.output.unwrap_or_default() {
                    if !agent::valid_id(&name) {
                        return Err(format!("Step `{id}`: the output field `{name}` isn't lowercase letters, digits, - or _"));
                    }
                    step.output.push(OutputField { name, kind });
                }
                if !step.output.is_empty() {
                    gives = Some(step.output.iter().map(|f| f.name.clone()).collect());
                }
            }
            StepKind::Approval => {
                let summary = s.approval.and_then(|a| a.summary);
                if let Some(t) = &summary {
                    vis.check_template(t, &at("summary"))?;
                }
                step.input = summary;
                if let Some(target) = &s.on_reject {
                    // Only back, and only in the same block: a rejection redoes the steps from there
                    if !before.iter().any(|b| &b.id == target) {
                        return Err(format!("Step `{id}`: `onReject` must name an earlier step next to it"));
                    }
                }
            }
            StepKind::Action => {
                let Some(name) = s.agent.as_deref() else {
                    return Err(format!("Step `{id}`: an action needs the `agent` that does it"));
                };
                self.agent(&id, name)?;
                let action = s.action.unwrap_or_default();
                let needs_to = matches!(action.kind, ActionKind::Status | ActionKind::Slack);
                if needs_to && action.to.as_deref().is_none_or(|t| t.trim().is_empty()) {
                    return Err(format!("Step `{id}`: say where in `to` (the status, or the Slack channel)"));
                }
                if action.kind != ActionKind::Status && action.text.trim().is_empty() {
                    return Err(format!("Step `{id}`: the action's `text` is empty"));
                }
                vis.check_template(&action.text, &at("text"))?;
                if let Some(to) = &action.to {
                    vis.check_template(to, &at("to"))?;
                }
                step.action = Some(action);
            }
            StepKind::Condition => {
                vis.check(s.condition.as_deref().unwrap_or_default(), &at("if"))?;
                let mut then_vis = vis.clone();
                let mut else_vis = vis.clone();
                step.then = self.block(s.then.unwrap_or_default(), &mut then_vis)?;
                step.otherwise = self.block(s.otherwise.unwrap_or_default(), &mut else_vis)?;
                if step.then.is_empty() && step.otherwise.is_empty() {
                    return Err(format!("Step `{id}`: put steps in `then` or `else`"));
                }
                // After the condition, the steps of either branch can be read (null when not taken)
                vis.steps.extend(then_vis.steps);
                vis.steps.extend(else_vis.steps);
                return Ok(step);
            }
            StepKind::Team => {
                let t = s.team.clone().unwrap_or_default();
                if !self.board {
                    return Err(format!("Step `{id}`: a team talks on the run's board: turn the board on"));
                }
                if t.members.len() < 2 {
                    return Err(format!("Step `{id}`: a team has two members or more"));
                }
                for (i, m) in t.members.iter().enumerate() {
                    if t.members[..i].contains(m) {
                        return Err(format!("Step `{id}`: `{m}` is in the team twice"));
                    }
                    self.agent(&id, m)?;
                    if self.used.iter().find(|a| &a.id == m).is_some_and(|a| !a.board) {
                        return Err(format!("Step `{id}`: `{m}` may not post to the board, so it can't work in a team"));
                    }
                }
                if !t.members.contains(&t.lead) {
                    return Err(format!("Step `{id}`: the lead, `{}`, isn't a member", t.lead));
                }
                if let Some(w) = t.writer.as_ref().filter(|w| !t.members.contains(w)) {
                    return Err(format!("Step `{id}`: the writer, `{w}`, isn't a member"));
                }
                if t.goal.trim().is_empty() {
                    return Err(format!("Step `{id}`: say the team's goal"));
                }
                vis.check_template(&t.goal, &at("goal"))?;
                // A step can ask for less than the workflow's limits, not more
                let most = self.team_limits;
                let limits = TeamLimits {
                    max_turns: t.max_turns.unwrap_or(most.max_turns),
                    budget_usd: t.budget_usd.unwrap_or(most.budget_usd),
                    minutes: t.minutes.unwrap_or(most.minutes),
                };
                if limits.max_turns == 0 || limits.max_turns > most.max_turns {
                    return Err(format!("Step `{id}`: `maxTurns` is from 1 to {}, the workflow's limit", most.max_turns));
                }
                if !(limits.budget_usd > 0.0 && limits.budget_usd <= most.budget_usd) {
                    return Err(format!("Step `{id}`: `budgetUsd` is more than 0 and at most {}, the workflow's limit", most.budget_usd));
                }
                if limits.minutes == 0 || limits.minutes > most.minutes {
                    return Err(format!("Step `{id}`: `minutes` is from 1 to {}, the workflow's limit", most.minutes));
                }
                step.team = Some(Team { members: t.members, lead: t.lead, writer: t.writer.filter(|w| !w.is_empty()), goal: t.goal, limits });
            }
            StepKind::Parallel => {
                let lanes = s.branches.unwrap_or_default();
                if lanes.len() < 2 || lanes.iter().any(Vec::is_empty) {
                    return Err(format!("Step `{id}`: `branches` needs two or more lists of steps, none empty"));
                }
                // The branches run at the same time: one can't read another; the steps after read them all
                let mut after = vis.clone();
                for lane in lanes {
                    let mut lane_vis = vis.clone();
                    step.branches.push(self.block(lane, &mut lane_vis)?);
                    after.steps.extend(lane_vis.steps);
                }
                *vis = after;
                return Ok(step);
            }
            StepKind::Switch => {
                vis.check(s.switch.as_deref().unwrap_or_default(), &at("switch"))?;
                let cases = s.cases.unwrap_or_default();
                if cases.is_empty() {
                    return Err(format!("Step `{id}`: a switch needs `cases`"));
                }
                // Each branch reads what came before; the steps after read all of them (null when not taken)
                let mut after = vis.clone();
                for (i, c) in cases.into_iter().enumerate() {
                    let name = c.case.trim().to_string();
                    if name.is_empty() {
                        return Err(format!("Step `{id}`: case {} has no value to match", i + 1));
                    }
                    // Values are matched ignoring case, so `Bug` after `bug` could never be taken
                    if name.eq_ignore_ascii_case("default") {
                        return Err(format!("Step `{id}`: a case can't be called `default`: put those steps under `default`"));
                    }
                    if step.cases.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                        return Err(format!("Step `{id}`: the case `{name}` is there twice (cases are matched ignoring case)"));
                    }
                    let mut lane_vis = vis.clone();
                    step.branches.push(self.block(c.steps, &mut lane_vis)?);
                    step.cases.push(name);
                    after.steps.extend(lane_vis.steps);
                }
                let mut default_vis = vis.clone();
                step.otherwise = self.block(s.default.unwrap_or_default(), &mut default_vis)?;
                after.steps.extend(default_vis.steps);
                step.switch = s.switch.clone();
                *vis = after;
                return Ok(step);
            }
            StepKind::Launch => {
                let target = s.launch.as_deref().unwrap_or_default().trim();
                if !agent::valid_id(target) {
                    return Err(format!("Step `{id}`: `launch` names a workflow by its file name (lowercase letters, digits, - or _)"));
                }
                // A chain through other workflows is refused when it runs
                if target == self.workflow {
                    return Err(format!("Step `{id}`: a workflow can't launch itself"));
                }
                if let Some(t) = &s.input {
                    vis.check_template(t, &at("input"))?;
                }
                if let Some(t) = &s.ticket {
                    vis.check_template(t, &at("ticket"))?;
                }
                step.launch = Some(target.to_string());
                step.ticket = s.ticket.clone().filter(|t| !t.trim().is_empty());
            }
            StepKind::Script => {
                let script = s.script.clone().unwrap_or_default();
                if script.run.trim().is_empty() {
                    return Err(format!("Step `{id}`: the script's `run` is empty"));
                }
                // Templates go in `env` and `input`, never in the text itself (see `Script`)
                if looks_like_template(&script.run, &vis.items) {
                    return Err(format!(
                        "Step `{id}`: `run` can't hold `{{{{ … }}}}`: pass the value in `env` and read it as a variable, or in `input` on stdin"
                    ));
                }
                let minutes = script.minutes.unwrap_or(SCRIPT_MINUTES);
                if minutes == 0 || minutes > MAX_SCRIPT_MINUTES {
                    return Err(format!("Step `{id}`: `minutes` is from 1 to {MAX_SCRIPT_MINUTES}"));
                }
                for (name, value) in &script.env {
                    if !valid_env_name(name) {
                        return Err(format!("Step `{id}`: `{name}` isn't a variable name (letters, digits and _, not first a digit)"));
                    }
                    vis.check_template(value, &at(&format!("env {name}")))?;
                }
                if let Some(t) = &s.input {
                    vis.check_template(t, &at("input"))?;
                }
                step.script = Some(script);
                gives = Some(SCRIPT_OUTPUT.iter().map(|f| f.to_string()).collect());
            }
            StepKind::ForEach => {
                vis.check(s.for_each.as_deref().unwrap_or_default(), &at("forEach"))?;
                let item = s.item.unwrap_or_else(|| "item".into());
                let reserved = ["steps", "request", "pr", "and", "or", "not", "contains", "true", "false", "null"];
                if !agent::valid_id(&item) || reserved.contains(&item.as_str()) {
                    return Err(format!("Step `{id}`: `as` is a name of lowercase letters, digits, - or _"));
                }
                step.parallel = s.parallel.unwrap_or(1);
                if !(1..=MAX_PARALLEL).contains(&step.parallel) {
                    return Err(format!("Step `{id}`: `parallel` is from 1 to {MAX_PARALLEL}"));
                }
                step.on_item_failure = s.on_item_failure.unwrap_or_default();
                let mut inner = vis.clone();
                inner.items.push(item.clone());
                step.steps = self.block(s.steps.unwrap_or_default(), &mut inner)?;
                if step.steps.is_empty() {
                    return Err(format!("Step `{id}`: a loop needs steps"));
                }
                step.item = Some(item);
            }
        }
        vis.steps.insert(id, gives);
        Ok(step)
    }
}

fn checker_seen(steps: &[Step], id: &str) -> bool {
    steps.iter().any(|s| s.id == id || checker_seen(&s.children().cloned().collect::<Vec<_>>(), id))
}

/// Checks a workflow file and resolves its agents against the shared ones.
pub fn resolve(id: &str, file: &str, w: FileWorkflow, shared: &BTreeMap<String, AgentType>) -> Result<Workflow, String> {
    if w.name.trim().is_empty() {
        return Err("`name` is empty".into());
    }
    if w.steps.is_empty() {
        return Err("A workflow needs at least one step".into());
    }
    let team_limits = {
        let file = w.team_limits.clone().unwrap_or_default();
        let base = TeamLimits::default();
        TeamLimits {
            max_turns: file.max_turns.unwrap_or(base.max_turns),
            budget_usd: file.budget_usd.unwrap_or(base.budget_usd),
            minutes: file.minutes.unwrap_or(base.minutes),
        }
    };
    if team_limits.max_turns == 0 || team_limits.budget_usd <= 0.0 || team_limits.minutes == 0 {
        return Err("`teamLimits` are more than 0".into());
    }
    let mut checker = Checker { workflow: id, own: &w.agents, shared, seen: HashSet::new(), used: Vec::new(), board: w.board, team_limits };
    let steps = checker.block(w.steps.clone(), &mut Visible::default())?;
    let file_colleagues = w.colleagues.clone().unwrap_or_default();
    let can_ask = match file_colleagues.can_ask {
        Some(names) => {
            for name in &names {
                checker.agent("colleagues", name).map_err(|_| format!("`colleagues.canAsk` names `{name}`, which isn't an agent type"))?;
            }
            names
        }
        None => checker.used.iter().map(|a| a.id.clone()).collect(),
    };
    let max_asks = file_colleagues.max_asks.unwrap_or(DEFAULT_ASKS);
    if !(1..=MAX_ASKS).contains(&max_asks) {
        return Err(format!("`colleagues.maxAsks` is from 1 to {MAX_ASKS}"));
    }
    let triggers = w.triggers.iter().map(|t| check_trigger(id, w.for_requests, t)).collect::<Result<Vec<_>, _>>()?;
    let used = checker.used;
    Ok(Workflow {
        id: id.to_string(),
        name: w.name,
        version: w.version.max(1),
        description: w.description,
        offer_in_tracket: w.offer_in_tracket,
        offer_for_pull_requests: w.offer_for_pull_requests,
        for_requests: w.for_requests,
        max_parallel_runs: w.max_parallel_runs.max(1),
        board: w.board,
        file: file.to_string(),
        agents: used,
        // Positions of steps that no longer exist are dropped
        colleagues: Colleagues { can_ask, max_asks },
        team_limits,
        triggers,
        layout: w.layout.into_iter().filter(|(k, _)| k == "$trigger" || k == "$end" || checker_seen(&steps, k)).collect(),
        steps,
    })
}

pub fn parse(id: &str, file: &str, text: &str, shared: &BTreeMap<String, AgentType>) -> Result<Workflow, String> {
    let w: FileWorkflow = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
    resolve(id, file, w, shared)
}

/// The workflow files in `dir`, sorted by name.
pub fn files(dir: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "yaml" || x == "yml"))
        .collect();
    paths.sort();
    Ok(paths)
}

/// Reads every workflow in `dir`, with the shared agent types next to it. The folders are made, with the
/// examples in them, when missing.
pub fn load_all(dir: &Path) -> std::io::Result<WorkflowList> {
    let shared = agent::load_all(&agent::dir_next_to(dir))?.by_id();
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(EXAMPLE.0), EXAMPLE.1)?;
        std::fs::write(dir.join(ASK_EXAMPLE.0), ASK_EXAMPLE.1)?;
        for (name, text) in MORE_EXAMPLES {
            std::fs::write(dir.join(name), text)?;
        }
    }
    let mut list = WorkflowList::default();
    for path in files(dir)? {
        let file = path.display().to_string();
        let id = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| parse(&id, &file, &text, &shared));
        match parsed {
            Ok(w) => list.workflows.push(w),
            Err(message) => list.problems.push(Problem { file, message }),
        }
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> BTreeMap<String, AgentType> {
        let dir = tempfile::tempdir().unwrap();
        agent::load_all(&dir.path().join("agents")).unwrap().by_id()
    }

    #[test]
    fn the_example_parses_with_the_shared_agents() {
        let w = parse("fix-a-bug", "x", EXAMPLE.1, &shared()).unwrap();
        assert_eq!(w.name, "Fix a bug");
        assert!(w.offer_in_tracket);
        let kinds: Vec<_> = w.steps.iter().map(|s| (s.id.as_str(), s.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("plan", StepKind::Agent),
                ("approve", StepKind::Approval),
                ("fix", StepKind::Agent),
                ("pr", StepKind::Agent),
                ("review", StepKind::Agent),
                ("blocked", StepKind::Condition)
            ]
        );
        assert_eq!(w.steps[1].on_reject.as_deref(), Some("plan"));
        let fixer = w.agents.iter().find(|a| a.id == "fixer").unwrap();
        assert_eq!((fixer.ask, fixer.shared), (AskPolicy::BeforeWrites, true));
        assert_eq!(w.agents.iter().find(|a| a.id == "planner").unwrap().mcp, ["Atlassian2"]);
    }

    #[test]
    fn every_example_parses_with_the_shared_agents() {
        let shared = shared();
        for (name, text) in [EXAMPLE, ASK_EXAMPLE].into_iter().chain(MORE_EXAMPLES) {
            let id = name.trim_end_matches(".yaml");
            parse(id, name, text, &shared).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let tempdir = tempfile::tempdir().unwrap();
        let list = load_all(&tempdir.path().join("workflows")).unwrap();
        assert!(list.problems.is_empty(), "{:?}", list.problems.iter().map(|p| &p.message).collect::<Vec<_>>());
        assert_eq!(list.workflows.len(), 11);
    }

    #[test]
    fn a_workflows_own_agent_wins_over_a_shared_one() {
        let yaml = "name: x\nagents:\n  planner:\n    model: own\n    ask: never\nsteps:\n- id: a\n  agent: planner\n";
        let w = parse("t", "t.yaml", yaml, &shared()).unwrap();
        assert_eq!((w.agents[0].model.as_str(), w.agents[0].shared), ("own", false));
    }

    fn err(yaml: &str) -> String {
        parse("t", "t.yaml", yaml, &shared()).unwrap_err()
    }

    #[test]
    fn a_script_step_is_checked_and_written_back_as_it_was() {
        let yaml = "name: x\nsteps:\n- id: a\n  agent: planner\n  output: { branch: text }\n- id: check\n  script:\n    shell: python\n    run: |\n      import os\n      print(f\"{{{os.environ['B']}}}\")\n    minutes: 3\n    env: { B: '{{ steps.a.output.branch }}' }\n  input: steps.a.output\n- id: after\n  agent: planner\n  input: '{{ steps.check.output.exit_code }} {{ steps.check.output.stderr }}'\n";
        let w = parse("t", "t.yaml", yaml, &shared()).unwrap();
        let s = &w.steps[1];
        assert_eq!(s.kind, StepKind::Script);
        let script = s.script.clone().unwrap();
        assert_eq!((script.shell, script.minutes, script.env["B"].as_str()), (Shell::Python, Some(3), "{{ steps.a.output.branch }}"));
        let back = s.to_file();
        assert_eq!(back.script, Some(Script { run: script.run.trim_end().to_string(), ..script }));
        assert_eq!(back.input.as_deref(), Some("steps.a.output"));

        let step = |script: &str| format!("name: x\nsteps:\n- id: a\n  agent: planner\n- id: s\n  script: {script}\n");
        assert!(err(&step("{ run: 'echo {{ steps.a.output }}' }")).contains("pass the value in `env`"));
        assert!(err(&step("{ run: '' }")).contains("`run` is empty"));
        assert!(err(&step("{ run: ls, minutes: 0 }")).contains("`minutes` is from 1"));
        assert!(err(&step("{ run: ls, env: { 1X: a } }")).contains("isn't a variable name"));
        assert!(err(&step("{ run: ls, env: { X: '{{ steps.ghost.output }}' } }")).contains("no earlier step `ghost`"));
        assert!(err(&step("{ run: ls, shell: ruby }")).contains("unknown variant"));
        assert!(err(&format!("{}  instructions: hi\n", step("{ run: ls }"))).contains("`instructions` doesn't belong"));
        assert!(err("name: x\nsteps:\n- id: s\n  script: { run: ls }\n- id: b\n  agent: planner\n  input: '{{ steps.s.output.code }}'\n").contains("no field `code`"));
    }

    #[test]
    fn rejects_broken_workflows() {
        assert!(err("name: x\nsteps: []").contains("at least one step"));
        assert!(err("name: x\nsteps:\n  - id: a\n    agent: ghost").contains("doesn't exist"));
        assert!(err("name: x\nsteps:\n  - id: a").contains("needs one of"));
        assert!(err("name: x\nsteps:\n  - id: a\n    approval: {}\n  - id: a\n    approval: {}").contains("Two steps"));
        assert!(err("name: x\nsteps:\n  - id: a\n    approval: {}\n    onReject: b\n  - id: b\n    approval: {}").contains("earlier step"));
        assert!(err("name: x\nsteps:\n  - id: a\n    approval: {}\n    onReject: a").contains("earlier step"));
        assert!(err("name: x\nsteps:\n  - id: A b\n    approval: {}").contains("lowercase"));
        assert!(err("name: x\nsteps:\n  - id: a\n    approval:\n      summary: steps.z.output").contains("no earlier step `z`"));
        assert!(err("name: x\nsurprise: 1\nsteps:\n  - id: a\n    approval: {}").contains("unknown field"));
    }

    const RICH: &str = r#"
name: Triage
steps:
- id: triage
  agent: planner
  output: { severity: text, files: list, risky: yes/no }
- id: route
  if: steps.triage.output.risky and steps.triage.output.severity == "high"
  then:
  - id: check
    approval: { summary: "Risky: {{ steps.triage.output.files }}" }
  else:
  - id: note
    agent: planner
    action: { do: comment, text: "Low risk ({{ steps.triage.output.severity }})" }
- id: each
  forEach: steps.triage.output.files
  as: file
  parallel: 2
  onItemFailure: continue
  steps:
  - id: fix
    agent: builder
    instructions: Fix {{ file }}
  - id: review
    approval: { summary: steps.fix.output }
    onReject: fix
- id: report
  agent: planner
  input: steps.each.output
"#;

    #[test]
    fn reads_conditions_loops_actions_and_json_outputs() {
        let w = parse("t", "t.yaml", RICH, &shared()).unwrap();
        let kinds: Vec<_> = w.all_steps().iter().map(|s| (s.id.as_str(), s.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("triage", StepKind::Agent),
                ("route", StepKind::Condition),
                ("check", StepKind::Approval),
                ("note", StepKind::Action),
                ("each", StepKind::ForEach),
                ("fix", StepKind::Agent),
                ("review", StepKind::Approval),
                ("report", StepKind::Agent),
            ]
        );
        let each = w.find("review").unwrap();
        assert_eq!((each.index, each.loops.len(), each.loops[0].id.as_str()), (1, 1, "each"));
        let schema = w.steps[0].output_schema().unwrap();
        assert_eq!(schema["properties"]["risky"]["type"], "boolean");
        assert_eq!(w.steps[2].parallel, 2);
        // Writing it back gives the same workflow
        let file = FileWorkflow {
            name: w.name.clone(),
            version: 1,
            description: String::new(),
            offer_in_tracket: false,
            offer_for_pull_requests: false,
            for_requests: false,
            max_parallel_runs: 1,
            board: true,
            agents: BTreeMap::new(),
            steps: w.steps.iter().map(Step::to_file).collect(),
            layout: BTreeMap::new(),
            colleagues: None,
            team_limits: None,
            triggers: Vec::new(),
        };
        let again = parse("t", "t.yaml", &serde_yaml::to_string(&file).unwrap(), &shared()).unwrap();
        assert_eq!(serde_json::to_value(&again.steps).unwrap(), serde_json::to_value(&w.steps).unwrap());
    }

    #[test]
    fn checks_what_each_place_can_read() {
        let bad = |from: &str, to: &str| err(&RICH.replacen(from, to, 1));
        assert!(bad("steps.triage.output.severity == \"high\"", "nope == 1").contains("`nope` is unknown"));
        assert!(bad("output.risky and", "output.colour and").contains("has no field `colour`"));
        assert!(bad("input: steps.each.output", "input: steps.fix.output").contains("can't be read from outside"));
        assert!(bad("Fix {{ file }}", "Fix {{ steps.report.output }}").contains("no earlier step `report`"));
        assert!(bad("{ do: comment, text: \"Low", "{ do: slack, text: \"Low").contains("`to`"));
        assert!(bad("    agent: planner\n    action", "    action").contains("needs the `agent`"));
        assert!(bad("  parallel: 2", "  parallel: 50").contains("from 1 to"));
        assert!(bad("  onReject: fix", "  onReject: triage").contains("earlier step next to it"));
        assert!(bad("- id: triage\n  agent: planner\n", "- id: triage\n  agent: planner\n  then: []\n").contains("`then` doesn't belong"));
        assert!(bad("  as: file", "  as: file\n  if: x").contains("only one of"));
        assert!(bad("  as: file", "  as: not").contains("`as` is a name"));
    }

    const TOGETHER: &str = "name: T\nsteps:\n- id: plan\n  agent: planner\n- id: both\n  branches:\n  - - id: code\n      agent: builder\n  - - id: docs\n      agent: planner\n    - id: check\n      approval: { summary: steps.docs.output }\n- id: merge\n  agent: builder\n  input: '{{ steps.code.output }} {{ steps.check.output }}'\n";

    #[test]
    fn reads_parallel_branches() {
        let w = parse("t", "t.yaml", TOGETHER, &shared()).unwrap();
        assert_eq!(w.steps[1].kind, StepKind::Parallel);
        assert_eq!(w.steps[1].branches.len(), 2);
        let check = w.find("check").unwrap();
        assert_eq!((check.index, check.block.len()), (1, 2));
        assert_eq!(w.all_steps().len(), 6);
        // One branch can't read the other: they run at the same time
        assert!(err(&TOGETHER.replace("summary: steps.docs.output", "summary: steps.code.output")).contains("no earlier step `code`"));
        assert!(err("name: x\nsteps:\n- id: g\n  branches:\n  - - id: a\n      agent: planner\n").contains("two or more"));
    }

    #[test]
    fn keeps_hand_placed_positions_of_existing_steps_only() {
        let yaml = "name: x
steps:
- id: a
  agent: planner
layout:
  a: { x: 300, y: 120 }
  gone: { x: 1, y: 2 }
  $end: { x: 300, y: 400 }
";
        let w = parse("t", "t.yaml", yaml, &shared()).unwrap();
        assert_eq!(w.layout.keys().map(String::as_str).collect::<Vec<_>>(), ["$end", "a"]);
        assert_eq!(w.layout["a"], Point { x: 300, y: 120 });
    }

    const TEAM: &str = "name: T
teamLimits: { maxTurns: 30, budgetUsd: 4, minutes: 45 }
steps:
- id: design
  team:
    members: [planner, builder]
    lead: planner
    writer: builder
    goal: Agree on the change and make it
    maxTurns: 20
- id: after
  agent: planner
  input: steps.design.output
";

    #[test]
    fn reads_a_switch_and_writes_it_back() {
        let yaml = "name: S
steps:
- id: triage
  agent: planner
  output: { kind: text }
- id: route
  switch: steps.triage.output.kind
  cases:
  - case: bug
    steps:
    - id: fix
      agent: builder
  - case: feature
    steps:
    - id: build
      agent: builder
  default:
  - id: ask
    agent: planner
- id: after
  agent: planner
  input: steps.fix.output
";
        let w = parse("s", "s.yaml", yaml, &shared()).unwrap();
        let s = &w.steps[1];
        assert_eq!((s.kind, s.cases.clone(), s.branches.len(), s.otherwise.len()), (StepKind::Switch, vec!["bug".into(), "feature".into()], 2, 1));
        assert_eq!(w.find("build").unwrap().step.id, "build");
        let again = serde_yaml::to_string(&FileWorkflow { steps: w.steps.iter().map(Step::to_file).collect(), ..serde_yaml::from_str(yaml).unwrap() }).unwrap();
        assert_eq!(parse("s", "s.yaml", &again, &shared()).unwrap().steps[1].cases, ["bug", "feature"]);

        let err = |from: &str, to: &str| parse("s", "s.yaml", &yaml.replacen(from, to, 1), &shared()).unwrap_err();
        assert!(err("case: feature", "case: Bug").contains("there twice"));
        assert!(err("case: feature", "case: default").contains("`default`"));
        assert!(err("switch: steps.triage.output.kind", "switch: steps.nope.output").contains("no earlier step `nope`"));
        assert!(err("  default:\n", "  then:\n").contains("`then` doesn't belong"));
    }

    #[test]
    fn reads_a_launch_step_and_writes_it_back() {
        let yaml = "name: L\nsteps:\n- id: plan\n  agent: planner\n- id: go\n  launch: review-a-change\n  input: 'Check {{ steps.plan.output }}'\n";
        let w = parse("l", "l.yaml", yaml, &shared()).unwrap();
        assert_eq!((w.steps[1].kind, w.steps[1].launch.as_deref()), (StepKind::Launch, Some("review-a-change")));
        let again = serde_yaml::to_string(&w.steps[1].to_file()).unwrap();
        assert!(again.contains("launch: review-a-change") && again.contains("input: Check {{ steps.plan.output }}"));

        let err = |text: &str| parse("l", "l.yaml", text, &shared()).unwrap_err();
        assert!(err("name: L\nsteps:\n- id: go\n  launch: Not A Name\n").contains("file name"));
        assert!(err("name: L\nsteps:\n- id: go\n  launch: x\n  agent: planner\n").contains("`agent` doesn't belong"));
        assert!(err("name: L\nsteps:\n- id: go\n  launch: x\n  input: '{{ steps.nope.output }}'\n").contains("no earlier step `nope`"));
    }

    #[test]
    fn reads_a_team_step_and_its_limits() {
        let w = parse("t", "t.yaml", TEAM, &shared()).unwrap();
        let t = w.steps[0].team.as_ref().unwrap();
        assert_eq!((t.lead.as_str(), t.writer.as_deref()), ("planner", Some("builder")));
        // The step's own limit, the workflow's for the rest
        assert_eq!(t.limits, TeamLimits { max_turns: 20, budget_usd: 4.0, minutes: 45 });
        assert_eq!(w.team_limits.max_turns, 30);
        let bad = |from: &str, to: &str| err(&TEAM.replacen(from, to, 1));
        assert!(bad("maxTurns: 20", "maxTurns: 50").contains("the workflow's limit"));
        assert!(bad("members: [planner, builder]", "members: [planner]").contains("two members"));
        assert!(bad("lead: planner", "lead: nobody").contains("isn't a member"));
        assert!(bad("writer: builder", "writer: nobody").contains("isn't a member"));
        assert!(bad("goal: Agree on the change and make it", "goal: ' '").contains("goal"));
        assert!(bad("name: T", "name: T
board: false").contains("board"));
        assert!(bad("    goal:", "    agent: planner
    goal:").contains("only one of") || bad("    goal:", "    agent: planner
    goal:").contains("unknown field"));
    }

    #[test]
    fn an_empty_folder_gets_the_examples_and_bad_files_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("workflows");
        let first = load_all(&folder).unwrap();
        let ids: Vec<_> = first.workflows.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["ask-an-agent", "build-a-feature", "design-a-feature", "fix-a-bug", "fix-a-pull-request", "investigate-infrastructure", "open-a-pull-request", "refine-a-ticket", "review-a-change", "review-a-pull-request", "run-an-ops-task"]);
        assert!(first.workflows[0].for_requests);
        // What Tracket lists: its own, and "Ask an agent"; not what runs what LeafDiff asks on a pull request
        let in_tracket: Vec<_> = first.workflows.iter().filter(|w| w.offered_in_tracket()).map(|w| w.id.as_str()).collect();
        assert_eq!(in_tracket, ["ask-an-agent", "build-a-feature", "design-a-feature", "fix-a-bug", "investigate-infrastructure", "open-a-pull-request", "refine-a-ticket", "review-a-change", "run-an-ops-task"]);
        let fix = first.workflows.iter().find(|w| w.id == "fix-a-pull-request").unwrap();
        assert!(fix.for_requests && fix.offer_for_pull_requests);
        assert!(dir.path().join("agents").join("planner.yaml").exists());

        std::fs::write(folder.join("broken.yaml"), "name: [").unwrap();
        let second = load_all(&folder).unwrap();
        assert_eq!((second.workflows.len(), second.problems.len()), (11, 1));
        assert!(second.problems[0].file.ends_with("broken.yaml"));
    }

    #[test]
    fn reads_triggers_checks_them_and_writes_them_back() {
        let head = "name: T\nsteps:\n- id: go\n  agent: planner\ntriggers:\n";
        let text = format!(
            "{head}- schedule: ' 0 9 * * 1-5 '\n  folder: C:\\repo\n- after: build\n  when: failed\n  request: Look again\n- webhook: true\n  folder: C:\\repo\n"
        );
        let w = parse("t", "t.yaml", &text, &shared()).unwrap();
        assert_eq!(w.triggers.len(), 3);
        assert_eq!((w.triggers[0].schedule.as_deref(), w.triggers[0].folder.as_deref()), (Some("0 9 * * 1-5"), Some(r"C:\repo")));
        assert_eq!((w.triggers[1].after.as_deref(), w.triggers[1].when), (Some("build"), Some(AfterWhen::Failed)));
        assert!(w.triggers[2].webhook);
        // Written back as read
        let file = FileWorkflow {
            name: w.name.clone(),
            version: 1,
            description: String::new(),
            offer_in_tracket: false,
            offer_for_pull_requests: false,
            for_requests: false,
            max_parallel_runs: 1,
            board: true,
            agents: BTreeMap::new(),
            steps: w.steps.iter().map(Step::to_file).collect(),
            layout: BTreeMap::new(),
            colleagues: None,
            team_limits: None,
            triggers: w.triggers.clone(),
        };
        assert_eq!(parse("t", "t.yaml", &serde_yaml::to_string(&file).unwrap(), &shared()).unwrap().triggers, w.triggers);

        let bad = |trigger: &str| parse("t", "t.yaml", &format!("{head}{trigger}"), &shared()).unwrap_err();
        assert!(bad("- schedule: 0 9 * *\n  folder: C:\\repo\n").contains("five fields"));
        assert!(bad("- schedule: 0 9 * * *\n").contains("needs the `folder`"));
        assert!(bad("- schedule: 0 9 * * *\n  after: x\n  folder: C:\\repo\n").contains("one of"));
        assert!(bad("- after: t\n").contains("after itself"));
        assert!(bad("- after: build\n  folder: C:\\repo\n").contains("leave out `folder`"));
        assert!(bad("- webhook: true\n  folder: repo\n").contains("full path"));
        assert!(bad("- webhook: true\n  folder: C:\\repo\n  when: passed\n").contains("`when` goes with `after`"));
        let asks = "name: T\nforRequests: true\nsteps:\n- id: go\n  agent: planner\ntriggers:\n- schedule: 0 9 * * *\n  folder: C:\\repo\n";
        assert!(parse("t", "t.yaml", asks, &shared()).unwrap_err().contains("give its schedule a `request`"));
    }
}
