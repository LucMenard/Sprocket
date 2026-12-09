//! Script steps' processes. The engine queues one in `Out::scripts`; once the change is saved it runs here, on a
//! thread of its own, and its end goes back to the engine (`steps::script_ended`). Its text is written to a file in
//! the temp folder, never in the run's folder, and runs with the run's folder as its working directory.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::workflow::Shell;

/// What is kept of each stream: its end, where the errors are.
pub const MAX_OUTPUT: usize = 64 * 1024;

pub struct ScriptStart {
    pub job_id: String,
    pub run_id: String,
    pub step: String,
    pub cwd: String,
    pub shell: Shell,
    pub text: String,
    /// Given on stdin; none: stdin is closed
    pub input: Option<String>,
    pub env: Vec<(String, String)>,
    pub minutes: u32,
}

#[derive(Debug, Default)]
pub struct ScriptEnd {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    /// It couldn't start, or ran out of time: the step fails
    pub error: Option<String>,
}

/// The scripts running now, by job: what stopping one needs.
#[derive(Default)]
pub struct Runner {
    running: Mutex<HashMap<String, u32>>,
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// The folders of PATH, but the Store's app aliases (a `python.exe` there opens the Store) and System32 (whose
/// `bash.exe` is WSL's).
fn path_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|d| {
            let d = d.to_string_lossy().to_ascii_lowercase();
            !d.contains("windowsapps") && !d.ends_with("system32") && !d.ends_with("system32\\")
        })
        .collect()
}

/// Git Bash: where Git for Windows installs, else next to a `git.exe` on PATH.
#[cfg(windows)]
fn bash() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| std::env::var_os(v))
        .map(|p| PathBuf::from(p).join("Git").join("bin").join("bash.exe"))
        .collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs").join("Git").join("bin").join("bash.exe"));
    }
    for dir in path_dirs() {
        if dir.join("git.exe").is_file() {
            // `Git\cmd\git.exe` or `Git\bin\git.exe`
            if let Some(root) = dir.parent() {
                candidates.push(root.join("bin").join("bash.exe"));
            }
        }
        candidates.push(dir.join("bash.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(not(windows))]
fn bash() -> Option<PathBuf> {
    path_dirs().into_iter().map(|d| d.join("bash")).find(|p| p.is_file())
}

/// Python, and the arguments before the script: `python.exe` on PATH, else the `py` launcher.
fn python() -> Option<(PathBuf, Vec<&'static str>)> {
    let dirs = path_dirs();
    let names: &[&str] = if cfg!(windows) { &["python.exe"] } else { &["python3", "python"] };
    for name in names {
        if let Some(p) = dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()) {
            return Some((p, vec![]));
        }
    }
    if cfg!(windows) {
        let launcher = dirs.iter().map(|d| d.join("py.exe")).find(|p| p.is_file());
        if let Some(p) = launcher.or_else(|| std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("py.exe")).filter(|p| p.is_file())) {
            return Some((p, vec!["-3"]));
        }
    }
    None
}

/// The end of a stream, as text: at most `MAX_OUTPUT` bytes, cut at a character.
fn tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= MAX_OUTPUT {
        return text.into_owned();
    }
    let mut from = text.len() - MAX_OUTPUT;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    format!("[… the first {} bytes are cut]\n{}", from, &text[from..])
}

/// Reads a stream to its end on a thread of its own, keeping its last bytes.
fn drain(mut stream: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, std::thread::JoinHandle<()>) {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let into = kept.clone();
    let handle = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        while let Ok(n) = stream.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut kept = into.lock().unwrap_or_else(|e| e.into_inner());
            kept.extend_from_slice(&buf[..n]);
            // Keep a little more than needed, so the cut falls inside a whole character
            if kept.len() > 2 * MAX_OUTPUT {
                let extra = kept.len() - MAX_OUTPUT - 8;
                kept.drain(..extra);
            }
        }
    });
    (kept, handle)
}

/// Stops a process and everything it started.
fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null());
        no_window(&mut c);
        let _ = c.status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
}

impl Runner {
    /// Stops a job's script, if it runs. What it gave by then is dropped: its job has already ended.
    pub fn kill(&self, job_id: &str) {
        let pid = self.running.lock().unwrap_or_else(|e| e.into_inner()).remove(job_id);
        if let Some(pid) = pid {
            kill_tree(pid);
        }
    }

    /// Runs a script to its end, or to its time limit.
    pub fn run(&self, s: &ScriptStart) -> ScriptEnd {
        let failed = |why: String| ScriptEnd { exit_code: -1, error: Some(why), ..Default::default() };
        let (program, args, extension) = match s.shell {
            Shell::Bash => match bash() {
                Some(p) => (p, vec![], "sh"),
                None => return failed("Bash wasn't found: install Git for Windows, which brings Git Bash".into()),
            },
            Shell::Python => match python() {
                Some((p, a)) => (p, a, "py"),
                None => return failed("Python wasn't found on PATH".into()),
            },
        };
        if !Path::new(&s.cwd).is_dir() {
            return failed(format!("The run's folder isn't there: {}", s.cwd));
        }
        let dir = std::env::temp_dir().join("sprocket-scripts");
        let file = dir.join(format!("{}.{extension}", s.job_id));
        // Bash reads LF lines; a CRLF one leaves a \r at the end of every command
        let text = s.text.replace("\r\n", "\n");
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, text)) {
            return failed(format!("The script couldn't be written to {}: {e}", file.display()));
        }
        let end = self.run_file(s, &program, &args, &file);
        let _ = std::fs::remove_file(&file);
        end
    }

    fn run_file(&self, s: &ScriptStart, program: &Path, args: &[&str], file: &Path) -> ScriptEnd {
        let failed = |why: String| ScriptEnd { exit_code: -1, error: Some(why), ..Default::default() };
        // Git Bash takes `C:/…` paths
        let file = file.display().to_string().replace('\\', "/");
        let mut c = Command::new(program);
        c.args(args)
            .arg(&file)
            .current_dir(&s.cwd)
            .stdin(if s.input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("SPROCKET_RUN_ID", &s.run_id)
            .env("SPROCKET_STEP", &s.step)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .envs(s.env.iter().map(|(k, v)| (k, v)));
        no_window(&mut c);
        let mut child = match c.spawn() {
            Ok(child) => child,
            Err(e) => return failed(format!("{} couldn't start: {e}", program.display())),
        };
        self.running.lock().unwrap_or_else(|e| e.into_inner()).insert(s.job_id.clone(), child.id());
        if let (Some(mut stdin), Some(input)) = (child.stdin.take(), s.input.clone()) {
            // On a thread: a script that doesn't read its stdin must not hold this one up
            std::thread::spawn(move || {
                let _ = stdin.write_all(input.as_bytes());
            });
        }
        let (out, out_thread) = drain(child.stdout.take().expect("piped"));
        let (err, err_thread) = drain(child.stderr.take().expect("piped"));

        let deadline = Instant::now() + Duration::from_secs(u64::from(s.minutes) * 60);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if Instant::now() >= deadline => {
                    kill_tree(child.id());
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => break None,
            }
        };
        self.running.lock().unwrap_or_else(|e| e.into_inner()).remove(&s.job_id);
        // A process it left behind can hold the pipes open: wait for them a little, not for ever
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until && !(out_thread.is_finished() && err_thread.is_finished()) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let stdout = tail(&out.lock().unwrap_or_else(|e| e.into_inner()));
        let stderr = tail(&err.lock().unwrap_or_else(|e| e.into_inner()));
        match status {
            Some(status) => ScriptEnd { exit_code: status.code().unwrap_or(-1), stdout, stderr, error: None },
            None => ScriptEnd {
                exit_code: -1,
                stdout,
                stderr,
                error: Some(format!("The script ran for more than {} minute{} and was stopped", s.minutes, if s.minutes == 1 { "" } else { "s" })),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(shell: Shell, text: &str, input: Option<&str>) -> ScriptStart {
        ScriptStart {
            job_id: format!("test-{}", crate::engine::steps::new_id()),
            run_id: "run".into(),
            step: "step".into(),
            cwd: std::env::temp_dir().display().to_string(),
            shell,
            text: text.into(),
            input: input.map(str::to_string),
            env: vec![("GREETING".into(), "hello".into())],
            minutes: 1,
        }
    }

    #[test]
    fn keeps_the_end_of_long_output() {
        let long = "é".repeat(MAX_OUTPUT);
        let t = tail(long.as_bytes());
        assert!(t.starts_with("[… the first"));
        assert!(t.len() < MAX_OUTPUT + 64);
    }

    // Real processes: skipped where the shell isn't installed
    #[test]
    fn runs_bash_with_its_env_and_stdin() {
        if bash().is_none() {
            return;
        }
        let end = Runner::default().run(&start(Shell::Bash, "read line\necho \"$GREETING $line\"\necho oops >&2\nexit 3\n", Some("world\n")));
        assert_eq!(end.error, None);
        assert_eq!(end.exit_code, 3);
        assert_eq!(end.stdout.trim(), "hello world");
        assert_eq!(end.stderr.trim(), "oops");
    }

    #[test]
    fn runs_python() {
        if python().is_none() {
            return;
        }
        let end = Runner::default().run(&start(Shell::Python, "import os, sys\nprint(f\"{{{os.environ['GREETING']}}}\")\nsys.exit(0)\n", None));
        assert_eq!(end.error, None, "{}", end.stderr);
        assert_eq!(end.exit_code, 0);
        assert_eq!(end.stdout.trim(), "{hello}");
    }
}
