//! Run through scripts/idle-memory.sh: idle memory only, over several fresh starts, for the number the website publishes.
//!
//! Each run starts the release notch on a fresh profile with no debug log and no page override, parks the pointer,
//! waits until its CPU is quiet, holds still for minutes (printing the curve), then samples the counter Task Manager
//! reads. Nothing is opened, hovered or switched. It gates nothing: `scripts/perf.sh` holds the limits.

use std::{
    fs,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode},
    thread::sleep,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use windows::Win32::{
    Foundation::{FILETIME, HANDLE},
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::GetProcessTimes,
    },
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SetCursorPos, SetProcessDPIAware},
};

#[path = "idle_memory/breakdown.rs"]
mod breakdown;

const DEFAULT_RUNS: usize = 3;
const DEFAULT_HOLD_SECONDS: u64 = 300;
const CURVE_INTERVAL_SECONDS: u64 = 60;
const SAMPLE_COUNT: usize = 7;
const SAMPLE_INTERVAL_SECONDS: u64 = 5;
const LINGER_INTERVAL_SECONDS: u64 = 5;
const SETTLE_LIMIT_SECONDS: u64 = 60;
const QUIET_WINDOW_SECONDS: u64 = 2;
/// Less CPU than this over a quiet window counts as settled (one `GetProcessTimes` tick is about 15.6 ms).
const QUIET_CPU_MS: f64 = 1.0;
const PARKED_POINTER: (i32, i32) = (50, 600);
const HOVER_Y: i32 = 1;
/// Long enough for an idle trim (if the build has one) to run between two opens.
const REOPEN_GAP_SECONDS: u64 = 15;
const BYTES_PER_MEGABYTE: f64 = 1024.0 * 1024.0;

/// Memory counters of one sample, in MiB.
#[derive(Clone, Copy)]
struct Sample {
    /// Task Manager's "Memory" column (Processes tab) and "Memory (private working set)" (Details tab).
    private_working_set_mb: f64,
    /// All resident pages, shared ones (system DLLs) included.
    working_set_mb: f64,
    /// Committed private memory, resident or paged out ("Commit size" in Task Manager).
    private_bytes_mb: f64,
}

struct RunningNotch {
    process: Child,
}

impl RunningNotch {
    /// Starts the notch on an empty settings file under `profile`, as a fresh install, with no debug log.
    fn start(executable: &Path, profile: &Path) -> Self {
        let _ = fs::remove_dir_all(profile);
        let settings = store::data_directory::data_directory_in(profile).expect("profile path");
        fs::create_dir_all(&settings).expect("create the test profile");
        fs::write(settings.join("settings.txt"), "").expect("write empty settings");
        park_pointer();
        let process = Command::new(executable)
            .env("APPDATA", profile)
            .env_remove("FOLDLINE_DEBUG")
            .env_remove("NOTCH_PAGES")
            .env_remove("FOLDLINE_LYRICS")
            .env_remove("FOLDLINE_SETTINGS_SOLID")
            .spawn()
            .expect("the notch executable should start");
        Self { process }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.process.as_raw_handle())
    }

    fn cpu_ms(&self) -> f64 {
        let (mut creation, mut exit, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe {
            let _ = GetProcessTimes(self.handle(), &mut creation, &mut exit, &mut kernel, &mut user);
        }
        (ticks(kernel) + ticks(user)) as f64 / 10_000.0
    }

    /// Seconds until CPU use stays under `QUIET_CPU_MS` for one quiet window, or `None` past the limit.
    fn wait_until_quiet(&self, started: Instant) -> Option<f64> {
        let deadline = Instant::now() + Duration::from_secs(SETTLE_LIMIT_SECONDS);
        let mut last = self.cpu_ms();
        while Instant::now() < deadline {
            sleep(Duration::from_secs(QUIET_WINDOW_SECONDS));
            let now = self.cpu_ms();
            if now - last < QUIET_CPU_MS {
                return Some(started.elapsed().as_secs_f64());
            }
            last = now;
        }
        None
    }

    fn sample(&self) -> Sample {
        let mut counters =
            PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        let is_read = unsafe {
            K32GetProcessMemoryInfo(self.handle(), (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(), counters.cb)
                .as_bool()
        };
        assert!(is_read, "GetProcessMemoryInfo failed (PrivateWorkingSetSize needs Windows 10 1809 or later)");
        Sample {
            private_working_set_mb: counters.PrivateWorkingSetSize as f64 / BYTES_PER_MEGABYTE,
            working_set_mb: counters.WorkingSetSize as f64 / BYTES_PER_MEGABYTE,
            private_bytes_mb: counters.PrivateUsage as f64 / BYTES_PER_MEGABYTE,
        }
    }
}

impl Drop for RunningNotch {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn park_pointer() {
    unsafe {
        let _ = SetCursorPos(PARKED_POINTER.0, PARKED_POINTER.1);
    }
}

fn unix_milliseconds() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis())
}

fn describe(sample: &Sample) -> String {
    format!(
        "private working set {:.1} MB, working set {:.1} MB, private bytes {:.1} MB",
        sample.private_working_set_mb, sample.working_set_mb, sample.private_bytes_mb
    )
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) { (sorted[middle - 1] + sorted[middle]) / 2.0 } else { sorted[middle] }
}

fn minimum(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::INFINITY, f64::min)
}

fn option_value(arguments: &[String], name: &str) -> Option<String> {
    arguments.iter().position(|argument| argument == name).and_then(|index| arguments.get(index + 1)).cloned()
}

/// Opens and closes the notch `count` times, `REOPEN_GAP_SECONDS` apart, printing the CPU of each cycle and memory after it.
fn reopen(notch: &RunningNotch, count: u32) {
    let center_x = unsafe { GetSystemMetrics(SM_CXSCREEN) } / 2;
    let mut cycle_cpu = Vec::new();
    for index in 1..=count {
        let before = notch.cpu_ms();
        unsafe {
            let _ = SetCursorPos(center_x, HOVER_Y);
        }
        sleep(Duration::from_millis(1000));
        park_pointer();
        sleep(Duration::from_millis(1000));
        let cpu = notch.cpu_ms() - before;
        cycle_cpu.push(cpu);
        println!("    open {index}: {cpu:.0} ms CPU for open+close; right after: {}", describe(&notch.sample()));
        sleep(Duration::from_secs(REOPEN_GAP_SECONDS));
        println!("    open {index}: {REOPEN_GAP_SECONDS} s later: {}", describe(&notch.sample()));
    }
    println!(
        "  reopen CPU per open+close: median {:.0} ms, maximum {:.0} ms",
        median(&cycle_cpu),
        cycle_cpu.iter().copied().fold(0.0, f64::max)
    );
}

/// Holds the notch idle for `hold_seconds`, printing one sample per `CURVE_INTERVAL_SECONDS` to show any trimming.
fn hold(notch: &RunningNotch, run: usize, hold_seconds: u64) {
    let mut held = 0;
    while held < hold_seconds {
        let step = CURVE_INTERVAL_SECONDS.min(hold_seconds - held);
        sleep(Duration::from_secs(step));
        held += step;
        println!("    run {run} idle {held:>4} s: {}", describe(&notch.sample()));
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (Some(executable), Some(profile)) = (option_value(&arguments, "--exe"), option_value(&arguments, "--profile"))
    else {
        eprintln!(
            "usage: idle_memory --exe <foldline.exe> --profile <scratch directory> [--runs N] [--hold SECONDS] \
             [--linger SECONDS] [--reopen COUNT] [--breakdown]"
        );
        return ExitCode::from(2);
    };
    let runs = option_value(&arguments, "--runs").and_then(|value| value.parse().ok()).unwrap_or(DEFAULT_RUNS).max(1);
    let hold_seconds =
        option_value(&arguments, "--hold").and_then(|value| value.parse().ok()).unwrap_or(DEFAULT_HOLD_SECONDS);
    let linger_seconds: u64 = option_value(&arguments, "--linger").and_then(|value| value.parse().ok()).unwrap_or(0);
    let reopen_count: u32 = option_value(&arguments, "--reopen").and_then(|value| value.parse().ok()).unwrap_or(0);
    let with_breakdown = arguments.iter().any(|argument| argument == "--breakdown");
    let (executable, profile) = (PathBuf::from(executable), PathBuf::from(profile));
    unsafe {
        let _ = SetProcessDPIAware();
    }

    println!(
        "Idle memory: {runs} fresh starts, release build, fresh profile, no debug log; settle, hold {hold_seconds} s, \
         then {SAMPLE_COUNT} samples {SAMPLE_INTERVAL_SECONDS} s apart (run value = median of its samples)"
    );
    let mut run_values: Vec<Sample> = Vec::new();
    for run in 1..=runs {
        let notch = RunningNotch::start(&executable, &profile);
        let started = Instant::now();
        sleep(Duration::from_secs(3));
        let Some(settled_after) = notch.wait_until_quiet(started) else {
            println!("  run {run}: CPU never went quiet within {SETTLE_LIMIT_SECONDS} s; run skipped");
            continue;
        };
        println!("  run {run}: settled at {settled_after:.0} s; {}", describe(&notch.sample()));
        park_pointer();
        hold(&notch, run, hold_seconds);
        let mut samples = Vec::with_capacity(SAMPLE_COUNT);
        for index in 0..SAMPLE_COUNT {
            if index > 0 {
                sleep(Duration::from_secs(SAMPLE_INTERVAL_SECONDS));
            }
            samples.push(notch.sample());
        }
        let pick = |field: fn(&Sample) -> f64| median(&samples.iter().map(field).collect::<Vec<_>>());
        let value = Sample {
            private_working_set_mb: pick(|sample| sample.private_working_set_mb),
            working_set_mb: pick(|sample| sample.working_set_mb),
            private_bytes_mb: pick(|sample| sample.private_bytes_mb),
        };
        println!("  run {run}: {}", describe(&value));
        run_values.push(value);

        let is_last = run == runs;
        if is_last && reopen_count > 0 {
            reopen(&notch, reopen_count);
        }
        if is_last && with_breakdown {
            breakdown::print(notch.handle());
        }
        if is_last && linger_seconds > 0 {
            println!("  lingering {linger_seconds} s, process id {}: compare Task Manager now", notch.process.id());
            let deadline = Instant::now() + Duration::from_secs(linger_seconds);
            while Instant::now() < deadline {
                println!("    at {} ms (Unix): {}", unix_milliseconds(), describe(&notch.sample()));
                sleep(Duration::from_secs(LINGER_INTERVAL_SECONDS));
            }
        }
    }
    let _ = fs::remove_dir_all(&profile);

    if run_values.is_empty() {
        println!("No run settled; nothing to report.");
        return ExitCode::from(1);
    }
    let column = |field: fn(&Sample) -> f64| run_values.iter().map(field).collect::<Vec<_>>();
    let private_working_set = column(|sample| sample.private_working_set_mb);
    let working_set = column(|sample| sample.working_set_mb);
    let private_bytes = column(|sample| sample.private_bytes_mb);
    println!("Over {} runs (MiB, labelled MB):", run_values.len());
    println!(
        "  private working set (Task Manager \"Memory\")  median {:.1} MB, minimum {:.1} MB",
        median(&private_working_set),
        minimum(&private_working_set)
    );
    println!(
        "  working set (resident, shared pages too)     median {:.1} MB, minimum {:.1} MB",
        median(&working_set),
        minimum(&working_set)
    );
    println!(
        "  private bytes (commit)                       median {:.1} MB, minimum {:.1} MB",
        median(&private_bytes),
        minimum(&private_bytes)
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{median, minimum};

    #[test]
    fn the_median_of_an_odd_count_is_the_middle_value() {
        assert_eq!(median(&[18.0, 16.0, 17.0]), 17.0);
    }

    #[test]
    fn the_median_of_an_even_count_averages_the_two_middle_values() {
        assert_eq!(median(&[16.0, 20.0, 18.0, 17.0]), 17.5);
    }

    #[test]
    fn the_minimum_is_the_lowest_run() {
        assert_eq!(minimum(&[17.2, 16.4, 16.9]), 16.4);
    }
}
