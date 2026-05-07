use crate::error::AICSchedulerError;
use crate::RunArgs;
use clap::Args;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

const REQUIRED_ENV_VARS: [&str; 1] = ["API_TOKEN"];

/// Arguments for generating and enabling scheduler systemd units.
#[derive(Args, Debug, Clone)]
pub(crate) struct ConfigureArgs {
    /// systemd `OnCalendar` schedule, for example `"hourly"` or `"*-*-* *:00:00"`.
    #[arg(long)]
    pub schedule: String,

    /// Unit base name (without `.service` / `.timer`) in user-level systemd.
    #[arg(long, default_value = "aic-scheduler")]
    pub unit_name: String,

    /// Path to `aic_scheduler` binary that systemd will execute.
    #[arg(long, default_value = "aic_scheduler")]
    pub scheduler_bin: String,

    /// Path to dotenv file that contains runtime environment variables.
    #[arg(long, default_value = ".env")]
    pub env_file: String,

    /// Runtime scheduler arguments embedded in generated `ExecStart`.
    #[command(flatten)]
    pub run: RunArgs,
}

/// Creates or updates systemd user units and enables the timer.
///
/// This function performs the full configure workflow:
/// - validates required env vars (`API_TOKEN`) exist in current process env or `env_file`
/// - writes `<unit>.service` and `<unit>.timer` in the user systemd directory
/// - reloads systemd user daemon and enables+starts the timer
pub(crate) fn configure_systemd(args: ConfigureArgs) -> Result<(), AICSchedulerError> {
    ensure_required_env_vars(Path::new(&args.env_file))?;

    let cwd = std::env::current_dir().map_err(|err| AICSchedulerError::SystemdWriteFailed(err))?;
    let scheduler_bin = absolutize_path(Path::new(&args.scheduler_bin), &cwd);
    let config_path = absolutize_path(Path::new(&args.run.config_path), &cwd);
    let db_path = absolutize_path(Path::new(&args.run.db_path), &cwd);
    let aic_bin = absolutize_path(Path::new(&args.run.aic_bin), &cwd);
    let env_file = absolutize_path(Path::new(&args.env_file), &cwd);

    let systemd_user_dir = systemd_user_dir()?;
    fs::create_dir_all(&systemd_user_dir)
        .map_err(|err| AICSchedulerError::SystemdWriteFailed(err))?;

    let service_path = systemd_user_dir.join(format!("{}.service", args.unit_name));
    let timer_path = systemd_user_dir.join(format!("{}.timer", args.unit_name));

    let service_contents = render_service_unit(
        args.unit_name.as_str(),
        cwd.as_path(),
        scheduler_bin.as_path(),
        env_file.as_path(),
        &args.run,
        config_path.as_path(),
        db_path.as_path(),
        aic_bin.as_path(),
    );
    let timer_contents = render_timer_unit(args.unit_name.as_str(), args.schedule.as_str());

    fs::write(&service_path, service_contents)
        .map_err(|err| AICSchedulerError::SystemdWriteFailed(err))?;
    fs::write(&timer_path, timer_contents)
        .map_err(|err| AICSchedulerError::SystemdWriteFailed(err))?;

    run_systemctl_user(&["daemon-reload"])?;
    run_systemctl_user(&["enable", "--now", &format!("{}.timer", args.unit_name)])?;

    println!(
        "Configured and enabled systemd timer: {}.timer",
        args.unit_name
    );
    println!("Service file: {}", service_path.display());
    println!("Timer file: {}", timer_path.display());
    Ok(())
}

/// Ensures all required environment variables are available to scheduled runs.
///
/// Variables may come from:
/// - the current process environment (`std::env`)
/// - the provided dotenv file referenced by `EnvironmentFile=` in systemd.
fn ensure_required_env_vars(env_file: &Path) -> Result<(), AICSchedulerError> {
    let mut missing = Vec::new();
    for var in REQUIRED_ENV_VARS {
        let present_in_process = std::env::var(var)
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
        let present_in_file = dotenvy::from_path_iter(env_file).ok().is_some_and(|iter| {
            iter.filter_map(Result::ok)
                .any(|(k, v)| k == var && !v.trim().is_empty())
        });
        if !present_in_process && !present_in_file {
            missing.push(var.to_string());
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(AICSchedulerError::MissingEnvironmentVariables(missing))
    }
}

/// Runs a `systemctl --user` command and surfaces stderr on failure.
fn run_systemctl_user(args: &[&str]) -> Result<(), AICSchedulerError> {
    let output = StdCommand::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|err| AICSchedulerError::SystemCommandFailed(err))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(AICSchedulerError::SystemCommandFailed(std::io::Error::new(
        ErrorKind::Other,
        format!(
            "`systemctl --user {}` failed: {}",
            args.join(" "),
            stderr.trim()
        ),
    )))
}

/// Resolves the user-level systemd directory.
///
/// Uses `$XDG_CONFIG_HOME/systemd/user` when set, otherwise `$HOME/.config/systemd/user`.
fn systemd_user_dir() -> Result<PathBuf, AICSchedulerError> {
    if let Ok(config_home) = std::env::var("XDG_CONFIG_HOME") {
        return Ok(Path::new(&config_home).join("systemd/user"));
    }
    let home = std::env::var("HOME").map_err(|_| {
        AICSchedulerError::MissingEnvironmentVariables(vec!["HOME".parse().unwrap()])
    })?;
    Ok(Path::new(&home).join(".config/systemd/user"))
}

/// Converts a path to absolute using `cwd` when it is relative.
fn absolutize_path(path: &Path, cwd: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

/// Builds the systemd service unit file content.
fn render_service_unit(
    unit_name: &str,
    working_directory: &Path,
    scheduler_bin: &Path,
    env_file: &Path,
    run_args: &RunArgs,
    config_path: &Path,
    db_path: &Path,
    aic_bin: &Path,
) -> String {
    format!(
        "[Unit]\nDescription=AIC Scheduler ({unit_name})\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=oneshot\nWorkingDirectory={working_directory}\nEnvironmentFile={env_file}\nExecStart={scheduler_bin} --config-path {config_path} --db-path {db_path} --aic-bin {aic_bin} --log-format {log_format}\n\n[Install]\nWantedBy=default.target\n",
        working_directory = working_directory.display(),
        env_file = env_file.display(),
        scheduler_bin = scheduler_bin.display(),
        config_path = config_path.display(),
        db_path = db_path.display(),
        aic_bin = aic_bin.display(),
        log_format = run_args.log_format.as_str(),
    )
}

/// Builds the systemd timer unit file content.
fn render_timer_unit(unit_name: &str, schedule: &str) -> String {
    format!(
        "[Unit]\nDescription=AIC Scheduler Timer ({unit_name})\n\n[Timer]\nOnCalendar={schedule}\nPersistent=true\nUnit={unit_name}.service\n\n[Install]\nWantedBy=timers.target\n"
    )
}
