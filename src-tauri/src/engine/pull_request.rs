//! A pull request as what a run works on, instead of a Jira ticket: LeafDiff starts its reviews so. It lives on github.com,
//! a GitHub Enterprise host or a GitLab (where it is a merge request). The run's folder is a checkout of the pull
//! request's head, made by LeafDiff: someone else's code, so its agents load the user's settings only
//! (`AgentSpec::user_settings_only`).

use serde::{Deserialize, Serialize};

/// Where a pull request lives: GitHub (github.com or Enterprise) or GitLab
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Forge {
    #[default]
    Github,
    Gitlab,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PullRequestRef {
    /// `owner/name`, or `group/sub/project` on GitLab
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    /// The commit the checkout is at
    pub head_sha: String,
    /// The branch it merges into, fetched as `origin/<baseRef>` in the checkout
    pub base_ref: String,
    /// The host, with its port when it has one (`git.acme.net`, `gitlab.acme.net:8443`); none for github.com, as
    /// before other hosts were taken
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// GitHub when none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Forge>,
}

const MAX_TITLE: usize = 500;

/// A part of a repository's path, or of a host's path prefix
fn name_ok(s: &str) -> bool {
    !s.is_empty() && !s.starts_with(['.', '-']) && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// `git.acme.net`, `gitlab.acme.net:8443` or a name alone (`gitlab`, a company network's), in lower case
fn host_ok(host: &str) -> bool {
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    let labels_ok = name
        .split('.')
        .all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c)));
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()));
    labels_ok && port_ok
}

impl PullRequestRef {
    pub fn forge(&self) -> Forge {
        self.kind.unwrap_or_default()
    }

    /// The host, `github.com` when none is given
    pub fn host(&self) -> &str {
        self.host.as_deref().unwrap_or("github.com")
    }

    fn on_github_com(&self) -> bool {
        self.forge() == Forge::Github && self.host() == "github.com"
    }

    /// How a pull request's runs are found, in lower case as these hosts don't tell cases apart: `owner/name#412` on
    /// github.com (as it always was), `<host>/<path>#412` elsewhere, so the same path on two hosts stays apart.
    pub fn key(&self) -> String {
        if self.on_github_com() {
            format!("{}#{}", self.repo.to_ascii_lowercase(), self.number)
        } else {
            format!("{}/{}#{}", self.host(), self.repo.to_ascii_lowercase(), self.number)
        }
    }

    /// Everything here ends up in agents' prompts, and the base branch in the git commands they are told to run.
    pub fn check(&self) -> Result<(), String> {
        if !host_ok(self.host()) {
            return Err("The pull request's host must be a host name, like git.example.com".into());
        }
        let parts: Vec<&str> = self.repo.split('/').collect();
        let repo_ok = match self.forge() {
            Forge::Github => parts.len() == 2,
            Forge::Gitlab => (2..=20).contains(&parts.len()),
        } && parts.iter().all(|p| name_ok(p));
        if !repo_ok {
            return Err(match self.forge() {
                Forge::Github => "The pull request's repository must look like owner/name".into(),
                Forge::Gitlab => "The merge request's project must look like group/name or group/sub/name".into(),
            });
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
        // Its link on its host (Sprocket's window opens it): https, the host, an optional path prefix (a GitLab served
        // under /gitlab), then the repository and the number
        let tail = match self.forge() {
            Forge::Github => format!("/{}/pull/{}", self.repo, self.number),
            Forge::Gitlab => format!("/{}/-/merge_requests/{}", self.repo, self.number),
        };
        let url = self.url.to_ascii_lowercase();
        let url_ok = url
            .strip_prefix(&format!("https://{}", self.host()))
            .and_then(|rest| rest.strip_suffix(&tail.to_ascii_lowercase()))
            .is_some_and(|prefix| {
                // Only a self-hosted GitLab is served under a path of its own
                prefix.is_empty() || (self.forge() == Forge::Gitlab && prefix.starts_with('/') && prefix[1..].split('/').all(name_ok))
            });
        if !url_ok {
            return Err(format!("The pull request's url must be its link on {}", self.host()));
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
        let what = match self.forge() {
            Forge::Github if self.on_github_com() => "GitHub pull request".to_string(),
            Forge::Github => format!("GitHub Enterprise pull request (on {})", self.host()),
            Forge::Gitlab => format!("GitLab merge request (on {})", self.host()),
        };
        format!(
            "{what} {}: {}\n{}\nThe folder is a checkout of its head commit {}. It merges into `{}`: see the change with \
             `git diff origin/{}...HEAD`.",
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
    use super::{Forge, PullRequestRef};

    fn pr() -> PullRequestRef {
        PullRequestRef {
            repo: "acme/inference-serving".into(),
            number: 412,
            title: "Bump vLLM image for all tenants".into(),
            url: "https://github.com/acme/inference-serving/pull/412".into(),
            head_sha: "3f9c2e1a4b5c6d7e8f90a1b2c3d4e5f6a7b8c9d0".into(),
            base_ref: "release/2026.11".into(),
            host: None,
            kind: None,
        }
    }

    fn mr() -> PullRequestRef {
        PullRequestRef {
            repo: "Platform/Charts/inference".into(),
            number: 57,
            url: "https://gitlab.acme.net:8443/gitlab/Platform/Charts/inference/-/merge_requests/57".into(),
            host: Some("gitlab.acme.net:8443".into()),
            kind: Some(Forge::Gitlab),
            ..pr()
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
        assert!(pr().heading().starts_with("GitHub pull request acme/inference-serving#412"));
        assert!(pr().heading().contains("git diff origin/release/2026.11...HEAD"));
    }

    #[test]
    fn a_pull_request_on_another_host_is_keyed_with_it() {
        let enterprise = PullRequestRef {
            url: "https://git.acme.net/acme/inference-serving/pull/412".into(),
            host: Some("git.acme.net".into()),
            kind: Some(Forge::Github),
            ..pr()
        };
        assert_eq!(enterprise.check(), Ok(()));
        assert_eq!(enterprise.key(), "git.acme.net/acme/inference-serving#412");
        assert!(enterprise.heading().starts_with("GitHub Enterprise pull request (on git.acme.net)"));

        assert_eq!(mr().check(), Ok(()));
        let single = PullRequestRef { host: Some("gitlab".into()), url: "https://gitlab/platform/charts/inference/-/merge_requests/57".into(), ..mr() };
        assert_eq!(single.check(), Ok(()));
        assert_eq!(mr().key(), "gitlab.acme.net:8443/platform/charts/inference#57");
        assert!(mr().heading().starts_with("GitLab merge request (on gitlab.acme.net:8443)"));
        // Read from a run saved before hosts were taken: github.com
        let old: PullRequestRef = serde_json::from_str(
            r#"{"repo":"acme/x","number":1,"title":"t","url":"https://github.com/acme/x/pull/1","headSha":"3f9c2e1a4b5c6d7e8f90a1b2c3d4e5f6a7b8c9d0","baseRef":"main"}"#,
        )
        .unwrap();
        assert_eq!((old.host(), old.forge()), ("github.com", Forge::Github));
        assert!(!serde_json::to_string(&pr()).unwrap().contains("host"));
    }

    #[test]
    fn what_reaches_prompts_and_git_is_checked() {
        let bad: [fn(&mut PullRequestRef); 14] = [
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
            |p| p.url = "https://github.com/x/acme/inference-serving/pull/412".into(),
        ];
        for (i, spoil) in bad.iter().enumerate() {
            let mut p = pr();
            spoil(&mut p);
            assert!(p.check().is_err(), "case {i} was accepted");
        }
        let bad_hosted: [fn(&mut PullRequestRef); 9] = [
            |p| p.host = Some("evil.example".into()),
            |p| p.host = Some("Git.Acme.Net:8443".into()),
            |p| p.host = Some("gitlab..net".into()),
            |p| p.host = Some("gitlab.acme.net:84a3".into()),
            |p| p.host = Some("gitlab.acme.net/x".into()),
            |p| p.url = "https://gitlab.acme.net:8443/../platform/charts/inference/-/merge_requests/57".into(),
            |p| p.url = "https://gitlab.acme.net:8443/gitlab/platform/charts/inference/pull/57".into(),
            |p| p.kind = Some(Forge::Github),
            |p| p.repo = "platform/../inference".into(),
        ];
        for (i, spoil) in bad_hosted.iter().enumerate() {
            let mut p = mr();
            spoil(&mut p);
            assert!(p.check().is_err(), "hosted case {i} was accepted");
        }
    }
}
