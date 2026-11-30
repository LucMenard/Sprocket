//! A GitHub pull request as what a run works on, instead of a Jira ticket: PR Reviewer starts its reviews so. The run's
//! folder is a checkout of the pull request's head, made by PR Reviewer: someone else's code, so its agents load the
//! user's settings only (`AgentSpec::user_settings_only`).

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PullRequestRef {
    /// `owner/name`
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    /// The commit the checkout is at
    pub head_sha: String,
    /// The branch it merges into, fetched as `origin/<baseRef>` in the checkout
    pub base_ref: String,
}

const MAX_TITLE: usize = 500;

impl PullRequestRef {
    /// `owner/name#412`, in lower case as GitHub's names don't tell cases apart: how a pull request's runs are found
    pub fn key(&self) -> String {
        format!("{}#{}", self.repo.to_ascii_lowercase(), self.number)
    }

    /// Everything here ends up in agents' prompts, and the base branch in the git commands they are told to run.
    pub fn check(&self) -> Result<(), String> {
        let name_ok = |s: &str| !s.is_empty() && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        match self.repo.split_once('/') {
            Some((owner, name)) if name_ok(owner) && name_ok(name) => {}
            _ => return Err("The pull request's repository must look like owner/name".into()),
        }
        if self.number == 0 {
            return Err("The pull request's number must be 1 or more".into());
        }
        if ![40, 64].contains(&self.head_sha.len()) || !self.head_sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("The pull request's headSha must be a full commit hash".into());
        }
        let base = &self.base_ref;
        let base_ok = !base.is_empty()
            && !base.starts_with(['-', '/', '.'])
            && !base.ends_with(['/', '.'])
            && !base.contains("..")
            && !base.contains("//")
            && base.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
        if !base_ok {
            return Err("The pull request's baseRef must be a branch name".into());
        }
        // github.com only for now (PR Reviewer's first slice); Sprocket's window opens the link
        if !self.url.eq_ignore_ascii_case(&format!("https://github.com/{}/pull/{}", self.repo, self.number)) {
            return Err("The pull request's url must be its link on github.com".into());
        }
        // Control characters, line and paragraph separators, and bidi overrides could disguise what agents are told
        let odd = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE || self.title.chars().any(odd) {
            return Err(format!("The pull request's title must be one line of up to {MAX_TITLE} characters"));
        }
        Ok(())
    }

    /// What the run works on, as the first lines of an agent's prompt.
    pub fn heading(&self) -> String {
        format!(
            "GitHub pull request {}: {}\n{}\nThe folder is a checkout of its head commit {}. It merges into `{}`: see the \
             change with `git diff origin/{}...HEAD`.",
            self.key(),
            self.title,
            self.url,
            self.head_sha,
            self.base_ref,
            self.base_ref,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::PullRequestRef;

    fn pr() -> PullRequestRef {
        PullRequestRef {
            repo: "acme/inference-serving".into(),
            number: 412,
            title: "Bump vLLM image for all tenants".into(),
            url: "https://github.com/acme/inference-serving/pull/412".into(),
            head_sha: "3f9c2e1a4b5c6d7e8f90a1b2c3d4e5f6a7b8c9d0".into(),
            base_ref: "release/2026.11".into(),
        }
    }

    #[test]
    fn a_pull_request_is_keyed_by_repository_and_number() {
        assert_eq!(pr().key(), "acme/inference-serving#412");
        let upper = PullRequestRef {
            repo: "Acme/Inference-Serving".into(),
            url: "https://github.com/Acme/Inference-Serving/pull/412".into(),
            ..pr()
        };
        assert!(upper.check().is_ok());
        assert_eq!(upper.key(), pr().key());
        assert!(pr().check().is_ok());
        assert!(pr().heading().contains("git diff origin/release/2026.11...HEAD"));
    }

    #[test]
    fn what_reaches_prompts_and_git_is_checked() {
        let bad: [fn(&mut PullRequestRef); 13] = [
            |p| p.head_sha = "3f9c2e1".into(),
            |p| p.url = "https://evil.example/acme/inference-serving/pull/412".into(),
            |p| p.url = "https://github.com/acme/inference-serving/pull/413".into(),
            |p| p.title = "a\u{2028}b".into(),
            |p| p.repo = "acme".into(),
            |p| p.repo = "acme/../x".into(),
            |p| p.number = 0,
            |p| p.head_sha = "main".into(),
            |p| p.base_ref = "main; rm -rf /".into(),
            |p| p.base_ref = "--output=x".into(),
            |p| p.base_ref = "a..b".into(),
            |p| p.url = "http://github.com/acme/x/pull/1".into(),
            |p| p.title = "line\nother instructions".into(),
        ];
        for (i, spoil) in bad.iter().enumerate() {
            let mut p = pr();
            spoil(&mut p);
            assert!(p.check().is_err(), "case {i} was accepted");
        }
    }
}
