//! Schedule module — macOS LaunchAgent for automated cleanup

use anyhow::{bail, Context, Result};
use plist::{Dictionary, Value};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::clean::CleanResult;
use crate::config::{self, ScheduleTasks};
use crate::ops::{self, DevFilter};
use crate::scanner::SystemCacheType;

const LAUNCH_AGENT_LABEL: &str = "com.macpurge.scheduled-cleanup";

/// Nobody watches a scheduled run, so without `cleanup.older_than_days` it still
/// spares the artifacts of projects touched in the last month.
const DEFAULT_DEV_AGE_DAYS: u32 = 30;

/// The schedule offered until the user chooses one.
const DEFAULT_SCHEDULE: &str = "weekly";

/// The five fields of a cron expression: launchd's name and the allowed values.
const CRON_FIELDS: [(&str, RangeInclusive<i64>); 5] =
    [("Minute", 0..=59), ("Hour", 0..=23), ("Day", 1..=31), ("Month", 1..=12), ("Weekday", 0..=7)];

/// Status of the scheduled cleanup
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleStatus {
    pub enabled: bool,
    pub cron: String,
    pub plist_path: String,
    pub plist_exists: bool,
    pub is_loaded: bool,
    pub tasks: ScheduleTasks,
    pub last_run: Option<String>,
}

/// Result of running scheduled tasks
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleRunResult {
    pub result: CleanResult,
    pub timestamp: String,
    pub tasks_run: Vec<String>,
}

/// Get the LaunchAgent plist path
pub fn get_launch_agent_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("Could not find home directory")?;
    Ok(home.join(format!("Library/LaunchAgents/{}.plist", LAUNCH_AGENT_LABEL)))
}

/// The LaunchAgent that runs `<program> schedule run-now` by the schedule.
fn generate_plist(cron: &str, program: &Path) -> Result<Vec<u8>> {
    let log_dir = config::get_config_dir()?;
    let text = |path: &Path| Value::from(path.to_string_lossy().into_owned());

    let mut agent = Dictionary::new();
    agent.insert("Label".into(), LAUNCH_AGENT_LABEL.into());
    agent.insert("ProgramArguments".into(), Value::Array(vec![text(program), "schedule".into(), "run-now".into()]));
    agent.insert("StartCalendarInterval".into(), calendar_interval(cron)?.into());
    agent.insert("StandardOutPath".into(), text(&log_dir.join("schedule-stdout.log")));
    agent.insert("StandardErrorPath".into(), text(&log_dir.join("schedule-stderr.log")));

    let mut xml = Vec::new();
    Value::Dictionary(agent).to_writer_xml(&mut xml)?;
    Ok(xml)
}

/// When launchd starts the cleanup: "daily", "weekly" or "monthly" at 03:00, or a
/// cron expression with a number or `*` in each field.
fn calendar_interval(schedule: &str) -> Result<Dictionary> {
    let schedule = schedule.trim();
    let cron = match schedule.to_lowercase().as_str() {
        "daily" => "0 3 * * *",
        "weekly" => "0 3 * * 0",
        "monthly" => "0 3 1 * *",
        _ => schedule,
    };
    let unknown = || {
        format!(
            "Unknown schedule '{schedule}'. Use daily, weekly, monthly or a cron expression such as '30 2 * * 1': \
             minute and hour as numbers, then day, month and weekday as a number or *"
        )
    };

    let values: Vec<&str> = cron.split_whitespace().collect();
    if values.len() != CRON_FIELDS.len() {
        bail!(unknown());
    }
    let mut interval = Dictionary::new();
    for (value, (field, allowed)) in values.into_iter().zip(CRON_FIELDS) {
        // A cleanup every minute or every hour is a mistake, not a schedule.
        if value == "*" && !matches!(field, "Minute" | "Hour") {
            continue;
        }
        let number = value.parse().ok().filter(|n| allowed.contains(n)).with_context(unknown)?;
        interval.insert(field.into(), Value::from(number));
    }
    Ok(interval)
}

/// Enable scheduled cleanup, or replace the one that is enabled: launchd will start
/// `program`, which has to be the command line tool.
pub fn enable_schedule(cron: &str, tasks: &ScheduleTasks, program: &Path) -> Result<()> {
    if task_names(tasks).is_empty() {
        bail!("Choose at least one cleanup task");
    }
    let plist = generate_plist(cron, program)?;
    let plist_path = get_launch_agent_path()?;

    let mut cfg = config::load_config()?;
    cfg.schedule = Some(config::ScheduleConfig {
        enabled: true,
        cron: cron.to_string(),
        tasks: tasks.clone(),
    });
    config::save_config(&cfg)?;

    if let Some(parent) = plist_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // launchd keeps the old schedule until the agent is unloaded.
    unload_agent()?;
    std::fs::write(&plist_path, plist)
        .with_context(|| format!("Failed to write plist: {}", plist_path.display()))?;

    let output = Command::new("launchctl")
        .args(["bootstrap", &launchd_domain()?])
        .arg(&plist_path)
        .output()
        .context("Failed to run launchctl")?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&plist_path);
        bail!("launchd did not accept the schedule: {}", String::from_utf8_lossy(&output.stderr).trim());
    }

    Ok(())
}

/// Disable scheduled cleanup
pub fn disable_schedule() -> Result<()> {
    let plist_path = get_launch_agent_path()?;

    unload_agent()?;
    if plist_path.exists() {
        std::fs::remove_file(&plist_path)?;
    }

    // Update config
    let mut cfg = config::load_config()?;
    if let Some(ref mut schedule) = cfg.schedule {
        schedule.enabled = false;
        config::save_config(&cfg)?;
    }

    Ok(())
}

/// launchd's name for the session of the user who owns the home directory.
fn launchd_domain() -> Result<String> {
    let home = dirs::home_dir().context("Could not find home directory")?;
    Ok(format!("gui/{}", std::fs::metadata(home)?.uid()))
}

fn is_agent_loaded() -> bool {
    Command::new("launchctl")
        .args(["list", LAUNCH_AGENT_LABEL])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Unload the agent and wait until it is gone: launchd refuses to load a new one
/// with the same label before that.
fn unload_agent() -> Result<()> {
    if !is_agent_loaded() {
        return Ok(());
    }
    let output = Command::new("launchctl")
        .args(["bootout", &format!("{}/{}", launchd_domain()?, LAUNCH_AGENT_LABEL)])
        .output()
        .context("Failed to run launchctl")?;
    for _ in 0..20 {
        if !is_agent_loaded() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("launchd did not unload the schedule: {}", String::from_utf8_lossy(&output.stderr).trim())
}

/// Get current schedule status
pub fn get_schedule_status() -> Result<ScheduleStatus> {
    let plist_path = get_launch_agent_path()?;
    let plist_exists = plist_path.exists();

    let cfg = config::load_config()?;
    let schedule = cfg.schedule.clone().unwrap_or(config::ScheduleConfig {
        enabled: false,
        cron: DEFAULT_SCHEDULE.to_string(),
        tasks: ScheduleTasks::recommended(),
    });

    let is_loaded = plist_exists && is_agent_loaded();

    // Read last run from log
    let last_run = config::get_schedule_log_path()
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|content| content.lines().last().map(String::from));

    Ok(ScheduleStatus {
        enabled: schedule.enabled && is_loaded,
        cron: schedule.cron,
        plist_path: plist_path.display().to_string(),
        plist_exists,
        is_loaded,
        tasks: schedule.tasks,
        last_run,
    })
}

type Task = fn() -> Result<CleanResult>;

/// The chosen tasks in the order they run. The Trash comes last, so that it also
/// frees what the tasks before it have moved there.
fn chosen_tasks(tasks: &ScheduleTasks) -> Vec<(&'static str, Task)> {
    let all: [(bool, &'static str, Task); 6] = [
        (tasks.clean_dev, "Dev artifacts", clean_old_dev_artifacts),
        (tasks.clean_packages, "Package caches", clean_package_caches),
        (tasks.clean_docker, "Docker", || crate::docker::prune(false)),
        (tasks.clean_system, "System logs", || ops::clean_system(SystemCacheType::SystemLogs, false, None)),
        (tasks.clean_browsers, "Browser caches", || ops::clean_system(SystemCacheType::BrowserCache, false, None)),
        (tasks.empty_trash, "Trash", || ops::clean_system(SystemCacheType::Trash, false, None)),
    ];
    all.into_iter().filter(|(chosen, ..)| *chosen).map(|(_, name, task)| (name, task)).collect()
}

/// Names of the chosen tasks.
pub fn task_names(tasks: &ScheduleTasks) -> Vec<&'static str> {
    chosen_tasks(tasks).into_iter().map(|(name, _)| name).collect()
}

fn clean_old_dev_artifacts() -> Result<CleanResult> {
    let days = config::load_config()?.cleanup.older_than_days.unwrap_or(DEFAULT_DEV_AGE_DAYS);
    let filter = DevFilter { min_age_days: Some(days.into()), ..Default::default() };
    let mut paths = Vec::new();
    for dir in ops::project_dirs()? {
        paths.extend(ops::scan_dev(&dir, &filter)?.entries.into_iter().map(|e| e.path));
    }
    Ok(ops::clean_paths(&paths, false))
}

fn clean_package_caches() -> Result<CleanResult> {
    let paths: Vec<PathBuf> = ops::package_caches(None)?.into_iter().map(|c| c.path).collect();
    Ok(ops::clean_paths(&paths, false))
}

/// Run the tasks from the config (called by LaunchAgent or manually)
pub fn run_scheduled_tasks() -> Result<ScheduleRunResult> {
    let schedule = config::load_config()?.schedule.context("No schedule yet. Run: macpurge schedule enable")?;
    run_tasks(&schedule.tasks)
}

/// Run cleanup tasks now, write the result to the log and show a notification.
pub fn run_tasks(tasks: &ScheduleTasks) -> Result<ScheduleRunResult> {
    let mut total = CleanResult::new();
    let mut tasks_run = Vec::new();
    for (name, task) in chosen_tasks(tasks) {
        // A failed task is reported and does not stop the ones after it.
        match task() {
            Ok(r) => total.merge(r),
            Err(e) => total.errors.push(format!("{name}: {e:#}")),
        }
        tasks_run.push(name.to_string());
    }
    if tasks_run.is_empty() {
        bail!("Choose at least one cleanup task");
    }

    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    // Log the run
    if let Ok(log_path) = config::get_schedule_log_path() {
        let log_line = format!(
            "{} | Freed {} | Tasks: {}\n",
            timestamp,
            crate::utils::format_size(total.bytes_freed),
            tasks_run.join(", ")
        );
        // Append to log (create if doesn't exist)
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(log_line.as_bytes())
            });
    }

    // Send macOS notification
    let notification_msg = format!(
        "MacPurge freed {}. Tasks: {}",
        crate::utils::format_size(total.bytes_freed),
        tasks_run.join(", ")
    );
    let _ = Command::new("osascript")
        .args([
            "-e",
            &format!(
                "display notification \"{}\" with title \"MacPurge Scheduled Cleanup\"",
                notification_msg
            ),
        ])
        .output();

    Ok(ScheduleRunResult {
        result: total,
        timestamp,
        tasks_run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interval(schedule: &str) -> Vec<(String, i64)> {
        let fields = calendar_interval(schedule).unwrap();
        fields.into_iter().map(|(name, value)| (name, value.as_signed_integer().unwrap())).collect()
    }

    fn fields(expected: &[(&str, i64)]) -> Vec<(String, i64)> {
        expected.iter().map(|(name, value)| (name.to_string(), *value)).collect()
    }

    #[test]
    fn named_schedules_run_at_three() {
        assert_eq!(interval("daily"), fields(&[("Minute", 0), ("Hour", 3)]));
        assert_eq!(interval("Weekly"), fields(&[("Minute", 0), ("Hour", 3), ("Weekday", 0)]));
        assert_eq!(interval("monthly"), fields(&[("Minute", 0), ("Hour", 3), ("Day", 1)]));
    }

    #[test]
    fn every_cron_field_counts() {
        assert_eq!(interval("0 3 * * 0"), interval("weekly"));
        assert_eq!(
            interval("30 2 15 6 1"),
            fields(&[("Minute", 30), ("Hour", 2), ("Day", 15), ("Month", 6), ("Weekday", 1)])
        );
    }

    #[test]
    fn a_schedule_that_cannot_be_read_is_an_error() {
        for text in ["", "yearly", "0 3", "0 3 * *", "60 3 * * *", "0 24 * * *", "0 3 * * 8", "0 3 0 * *", "* 3 * * *", "0 */6 * * *", "0 3 * * 1-5"] {
            let error = calendar_interval(text).unwrap_err().to_string();
            assert!(error.contains("Unknown schedule"), "{text}: {error}");
        }
    }

    #[test]
    fn plist_keeps_any_path_intact() {
        let program = "/Applications/R&D <tools>/macpurge";
        let xml = generate_plist("weekly", Path::new(program)).unwrap();
        let agent = Value::from_reader_xml(&xml[..]).unwrap().into_dictionary().unwrap();
        assert_eq!(agent["Label"].as_string(), Some(LAUNCH_AGENT_LABEL));
        let arguments: Vec<_> = agent["ProgramArguments"].as_array().unwrap().iter().map(|a| a.as_string().unwrap()).collect();
        assert_eq!(arguments, [program, "schedule", "run-now"]);
        assert_eq!(agent["StartCalendarInterval"].as_dictionary().unwrap()["Weekday"].as_signed_integer(), Some(0));
    }

    #[test]
    fn a_schedule_needs_tasks() {
        let none = ScheduleTasks::default();
        assert!(task_names(&none).is_empty());
        assert!(enable_schedule("weekly", &none, Path::new("/usr/local/bin/macpurge")).is_err());
        assert!(run_tasks(&none).is_err());
        assert_eq!(task_names(&ScheduleTasks::recommended()), ["Dev artifacts", "Package caches"]);
    }

    #[test]
    fn the_trash_is_emptied_last() {
        let all = ScheduleTasks {
            clean_dev: true, clean_packages: true, clean_docker: true, clean_system: true, clean_browsers: true, empty_trash: true,
        };
        assert_eq!(task_names(&all).last(), Some(&"Trash"));
    }
}
