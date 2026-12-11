//! The tasks of this repository. Each CI step runs one of them.

use crate::{SELF_CHECK, Step, Task};

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use smop::prelude::*;

/// The example app, from the repository root.
const TODO_APP: &str = "examples/todo-app";

/// The port of the browser smoke test.
const SMOKE_PORT: &str = "3000";

/// `n` random bytes in hex.
fn random_hex(n: usize) -> Result<String> {
    use std::fmt::Write as _;
    use std::io::Read as _;
    let mut bytes = vec![0; n];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    }))
}

/// The running example app. Drop stops it.
struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        // The check is over. A kill error changes nothing.
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// Starts the built example app in the prod profile (CSRF on), waits for
/// it, and runs the browser smoke test. Run `example-build` and `e2e-setup`
/// first.
fn e2e(root: &Path) -> Result<()> {
    let app_dir = root.join(TODO_APP);
    let metadata = sh::cargo()
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(app_dir.join("Cargo.toml"))
        .quiet()
        .output()?;
    let metadata: smop::serde_json::Value = smop::serde_json::from_str(&metadata)?;
    let target = metadata["target_directory"]
        .as_str()
        .context("cargo metadata has no target_directory")?;
    let log_path = app_dir.join("app.log");
    let log = std::fs::File::create(&log_path)?;
    let base = format!("http://127.0.0.1:{SMOKE_PORT}");
    let mut app = App(Command::new(Path::new(target).join("debug/figma-todo-app"))
        .current_dir(&app_dir)
        .env("AUTUMN_ENV", "prod")
        .env("AUTUMN_SECURITY__TRUSTED_HOSTS__HOSTS", "127.0.0.1")
        .env("AUTUMN_SERVER__HOST", "127.0.0.1")
        .env("AUTUMN_SERVER__PORT", SMOKE_PORT)
        .env("AUTUMN_SECURITY__SIGNING_SECRET", random_hex(32)?)
        .stdin(Stdio::null())
        .stderr(log.try_clone()?)
        .stdout(log)
        .spawn()
        .context("start the example app: run `cargo xtask example-build` first")?);
    let end = Instant::now() + Duration::from_mins(1);
    loop {
        let up = sh::cmd("curl")
            .args(["-sf", "-o", "/dev/null", &format!("{base}/")])
            .quiet()
            .run()
            .is_ok();
        if up {
            break;
        }
        if app.0.try_wait()?.is_some() || Instant::now() >= end {
            bail!(
                "the example app did not start:\n{}",
                fs::read_string(&log_path)?
            );
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let smoke = sh::cmd("npm")
        .args(["run", "-s", "smoke"])
        .dir(app_dir.join("e2e"))
        .env("BASE_URL", &base)
        .echo()
        .run();
    if smoke.is_err() {
        println!("{}", fs::read_string(&log_path)?);
    }
    smoke?;
    Ok(())
}

/// The tasks, in the order of `cargo xtask list`.
pub const TASKS: &[Task] = &[
    Task {
        name: "fmt",
        about: "Check the format of each crate.",
        steps: &[Step::Cargo(&["fmt", "--all", "--", "--check"])],
    },
    Task {
        name: "clippy",
        about: "Lint each target with warnings denied.",
        steps: &[Step::Cargo(&[
            "clippy",
            "--locked",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ])],
    },
    Task {
        name: "self-check",
        about: "Lint and test the xtask crate: the task table and the CI guards.",
        steps: SELF_CHECK,
    },
    Task {
        name: "test",
        about: "Run each target with all features.",
        steps: &[Step::Cargo(&[
            "test",
            "--locked",
            "--all-targets",
            "--all-features",
        ])],
    },
    Task {
        name: "doctest",
        about: "Run the README and API doc examples.",
        steps: &[Step::Cargo(&[
            "test",
            "--locked",
            "--doc",
            "--all-features",
        ])],
    },
    Task {
        name: "example-check",
        about: "Check that the example is in sync with its snapshot.",
        steps: &[Step::Cargo(&[
            "run",
            "--locked",
            "--",
            "--config",
            "examples/todo-app/figma.toml",
            "generate",
            "--check",
        ])],
    },
    Task {
        name: "example-build",
        about: "Build the example Autumn app.",
        steps: &[Step::Cargo(&[
            "build",
            "--locked",
            "--manifest-path",
            "examples/todo-app/Cargo.toml",
        ])],
    },
    Task {
        name: "e2e-setup",
        about: "Install the e2e npm packages and Playwright Chromium (with system packages).",
        steps: &[
            Step::CmdIn(
                "examples/todo-app/e2e",
                "npm",
                &["install", "--no-audit", "--no-fund"],
            ),
            Step::CmdIn(
                "examples/todo-app/e2e",
                "npx",
                &["playwright", "install", "--with-deps", "chromium"],
            ),
        ],
    },
    Task {
        name: "e2e",
        about: "Run the browser smoke test against the example app (prod profile, CSRF on). Run example-build and e2e-setup first.",
        steps: &[Step::Run("e2e", e2e)],
    },
    Task {
        name: "pre-commit",
        about: "Run fmt, clippy and test. The git hook runs this task.",
        steps: &[Step::Task("fmt"), Step::Task("clippy"), Step::Task("test")],
    },
];

/// The tasks of `cargo xtask ci`, in the order of the CI jobs.
pub const CI: &[&str] = &[
    "fmt",
    "clippy",
    "self-check",
    "test",
    "doctest",
    "example-check",
    "example-build",
    "e2e-setup",
    "e2e",
];

/// The tasks that only run locally. CI does not run them.
pub const LOCAL: &[&str] = &["pre-commit"];
