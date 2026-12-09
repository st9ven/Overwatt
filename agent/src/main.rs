//! Overwatt agent: measures how much power your GPU really needs.
//!
//! Version 0.1 is observe-only: it reads sensors and writes a report. It never
//! changes any GPU, driver or system setting.

use clap::{Parser, Subcommand};
use overwatt_core::control::{Direction, NvmlPowerControl, PowerControl, spawn_watchdog};
use overwatt_core::model::{Sample, Severity, Summary};
use overwatt_core::recorder::{Recorder, RecorderConfig};
use overwatt_core::telemetry::{DemoSource, GpuSource, NvmlSource};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "overwatt", version, about = "Read-only GPU efficiency analyser", long_about = None)]
struct Cli {
    /// Without a command (for example when double-clicked), Overwatt starts in guided mode.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show GPU model, driver and power limits.
    Info {
        #[arg(long, default_value_t = 0)]
        gpu: u32,
        /// Use a simulated GPU instead of real hardware.
        #[arg(long)]
        demo: bool,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Record a session and estimate how much power could be saved.
    Observe {
        #[arg(long, default_value_t = 0)]
        gpu: u32,
        /// Frame rate you consider smooth enough (usually your monitor's refresh rate).
        #[arg(long, default_value_t = 60.0)]
        target_fps: f64,
        /// Sampling interval in milliseconds.
        #[arg(long, default_value_t = 500, value_parser = clap::value_parser!(u64).range(100..=10_000))]
        interval_ms: u64,
        /// Stop after this many seconds (0 = until Ctrl+C).
        #[arg(long, default_value_t = 0)]
        duration: u64,
        /// Path to PresentMon.exe (default: the one next to overwatt.exe).
        #[arg(long)]
        presentmon: Option<PathBuf>,
        /// Folder where session data is written.
        #[arg(long, default_value = "sessions")]
        out: PathBuf,
        /// Use a simulated RTX 3060 Ti session (works on any machine).
        #[arg(long)]
        demo: bool,
        /// Eco mode: lower the GPU power limit while the game runs above the target,
        /// and restore it when the session ends. Needs administrator rights.
        #[arg(long, conflicts_with = "performance")]
        eco: bool,
        /// Performance mode: raise the power limit to the highest value the driver
        /// allows while a game runs, back to normal at 80 °C, restored when the
        /// session ends. Never touches voltage, clocks or fans. Needs administrator rights.
        #[arg(long)]
        performance: bool,
    },
    /// Restore a power limit left lowered by an eco session that did not end cleanly.
    Restore,
    /// Internal: guards an eco session and restores the power limit if Overwatt dies.
    #[command(name = "__watchdog", hide = true)]
    Watchdog,
}

fn main() {
    let Some(command) = Cli::parse().command else {
        guided();
        return;
    };
    if let Err(e) = run(command) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Print a prompt and read one line from the console.
fn ask(prompt: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_owned()
}

/// Parse the answer to the target-FPS question; empty or invalid input means 60.
fn parse_target_fps(answer: &str) -> f64 {
    answer
        .parse::<f64>()
        .ok()
        .filter(|f| f.is_finite() && (10.0..=1000.0).contains(f))
        .unwrap_or(60.0)
}

/// Guided mode for people who double-click `overwatt.exe` instead of using a terminal.
/// The window stays open at the end so the summary can be read.
fn guided() {
    println!("Overwatt {} | guided mode", env!("CARGO_PKG_VERSION"));
    println!("Read-only: nothing on your PC will be changed.");
    println!("(From a terminal, run `overwatt --help` for every option.)\n");

    let result = (|| -> Result<(), String> {
        let info = NvmlSource::new(0)
            .map_err(|e| {
                format!("{e}\nNo NVIDIA GPU? Try the simulated session: overwatt observe --demo")
            })?
            .info();
        println!(
            "GPU found: {} (power limit {:.0} W, allowed {:.0}-{:.0} W)\n",
            info.name, info.enforced_power_limit_w, info.min_power_limit_w, info.max_power_limit_w
        );
        let target_fps = parse_target_fps(&ask(
            "Target FPS, usually your monitor's refresh rate [60]: ",
        ));
        let choice = ask(
            "Mode: [1] measure only, [2] eco (lower power while above target), \
             [3] performance (more power while gaming, back to normal at 80 °C) [1]: ",
        );
        let (eco, performance) = (choice == "2", choice == "3");
        println!("\nStart your game and play as usual.");
        println!("When you are done, come back to this window and press Ctrl+C.\n");
        observe(ObserveOpts {
            gpu: 0,
            target_fps,
            interval_ms: 500,
            duration: 0,
            presentmon: None,
            out: PathBuf::from("sessions"),
            demo: false,
            eco,
            performance,
        })
    })();
    if let Err(e) = result {
        eprintln!("\nerror: {e}");
    }
    ask("\nPress Enter to close this window...");
}

fn open_source(demo: bool, gpu: u32) -> Result<Box<dyn GpuSource + Send>, String> {
    Ok(if demo {
        Box::new(DemoSource::new())
    } else {
        Box::new(NvmlSource::new(gpu)?)
    })
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Info { gpu, demo, json } => {
            let info = open_source(demo, gpu)?.info();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?
                );
            } else {
                println!("GPU            {}", info.name);
                println!("Driver         {}", info.driver);
                println!(
                    "Power limit    {:.0} W (default {:.0} W)",
                    info.enforced_power_limit_w, info.default_power_limit_w
                );
                println!(
                    "Allowed range  {:.0} - {:.0} W",
                    info.min_power_limit_w, info.max_power_limit_w
                );
            }
            Ok(())
        }
        Command::Observe {
            gpu,
            target_fps,
            interval_ms,
            duration,
            presentmon,
            out,
            demo,
            eco,
            performance,
        } => observe(ObserveOpts {
            gpu,
            target_fps,
            interval_ms,
            duration,
            presentmon,
            out,
            demo,
            eco,
            performance,
        }),
        Command::Restore => match overwatt_core::control::recover(&state_dir())? {
            Some(w) => {
                println!("Power limit restored to {w:.0} W.");
                Ok(())
            }
            None => {
                println!("Nothing to restore: no session left the power limit changed.");
                Ok(())
            }
        },
        Command::Watchdog => overwatt_core::control::run_watchdog(&state_dir()).map(|_| ()),
    }
}

struct ObserveOpts {
    gpu: u32,
    target_fps: f64,
    interval_ms: u64,
    duration: u64,
    presentmon: Option<PathBuf>,
    out: PathBuf,
    demo: bool,
    eco: bool,
    performance: bool,
}

fn state_dir() -> PathBuf {
    overwatt_core::control::state_dir()
}

/// PresentMon is looked for next to `overwatt.exe` only, never in the current
/// directory: an elevated terminal opened in a folder such as Downloads must not
/// run a stray `PresentMon.exe` found there. `--presentmon` sets it explicitly.
fn find_presentmon() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))?;
    overwatt_core::find_presentmon([exe_dir.as_path()])
}

fn observe(o: ObserveOpts) -> Result<(), String> {
    // A previous eco session that did not end cleanly is undone before anything else.
    if !o.demo
        && let Ok(Some(w)) = overwatt_core::control::recover(&state_dir())
    {
        println!("Restored a power limit left by an earlier session ({w:.0} W).");
    }
    let direction = match (o.eco, o.performance) {
        (true, _) => Some(Direction::Lower),
        (_, true) => Some(Direction::Raise),
        _ => None,
    };
    let (source, eco): (Box<dyn GpuSource + Send>, Option<Box<dyn PowerControl>>) =
        match (o.demo, direction) {
            (true, Some(d)) => {
                let (src, ctl) = DemoSource::with_control(d);
                (Box::new(src), Some(Box::new(ctl)))
            }
            (_, None) => (open_source(o.demo, o.gpu)?, None),
            (false, Some(d)) => (
                open_source(false, o.gpu)?,
                Some(Box::new(NvmlPowerControl::new(o.gpu, state_dir(), d)?)),
            ),
        };
    // Real eco sessions are guarded by a watchdog process (see control.rs).
    let watchdog = match (&eco, o.demo) {
        (Some(_), false) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            Some(spawn_watchdog(&exe, &["__watchdog"])?)
        }
        _ => None,
    };
    let info = source.info();
    let presentmon = if o.demo {
        None
    } else {
        let found = o.presentmon.clone().or_else(find_presentmon);
        if found.is_none() {
            eprintln!("note: PresentMon not found, FPS will not be measured. See README.");
        }
        found
    };
    let cfg = RecorderConfig {
        target_fps: o.target_fps,
        interval: Duration::from_millis(o.interval_ms),
        // The demo replays a two-minute session quickly; real sessions run in real time.
        duration_s: match (o.demo, o.duration) {
            (true, 0) => Some(120.0),
            (_, 0) => None,
            (_, d) => Some(d as f64),
        },
        presentmon,
        out_dir: o.out.clone(),
        simulated_tick: o.demo.then(|| Duration::from_millis(15)),
    };

    let mode = match direction {
        Some(Direction::Lower) => {
            "eco mode: power limit lowered only while above target, restored at the end"
        }
        Some(Direction::Raise) => {
            "performance mode: power limit raised within the driver's range while gaming, \
             back to normal at 80 °C, restored at the end"
        }
        None => "observe-only, nothing is changed",
    };
    println!(
        "Overwatt {} | {} | target {:.0} FPS | {mode}",
        env!("CARGO_PKG_VERSION"),
        info.name,
        o.target_fps
    );
    println!("Recording to {} (Ctrl+C to stop)\n", o.out.display());

    let recorder = Recorder::start(source, cfg, eco, print_live)?;
    for w in recorder.live().warnings {
        eprintln!("warning: {w}");
    }
    let stop = recorder.stop_flag();
    ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst)).map_err(|e| e.to_string())?;
    let result = recorder.wait();
    // The recorder has restored the limit by now; let the watchdog exit cleanly.
    if let Some(w) = watchdog {
        w.finish();
    }
    let result = result?;
    println!();
    print_summary(&result.summary);
    println!("\nSession saved in {}", result.dir.display());
    println!(
        "Build the visual report with:  overwatt-report \"{}\"",
        result.dir.display()
    );
    Ok(())
}

fn fmt_opt<T: std::fmt::Display>(v: Option<T>, unit: &str) -> String {
    v.map_or_else(|| "  -".into(), |x| format!("{x}{unit}"))
}

fn print_live(s: &Sample) {
    let fps = s.fps.map_or_else(String::new, |f| {
        format!(" | {f:>5.0} FPS {}", s.app.as_deref().unwrap_or(""))
    });
    print!(
        "\r  {:>7.1}s | {:>6} | {:>4} | {:>5}{fps}          ",
        s.t,
        fmt_opt(s.power_w.map(|p| format!("{p:.0}")), " W"),
        fmt_opt(s.gpu_util_pct, "%"),
        fmt_opt(s.temp_c, " °C"),
    );
    let _ = std::io::stdout().flush();
}

fn print_summary(s: &Summary) {
    let f = |v: Option<f64>, unit: &str, dec: usize| {
        v.map_or("-".into(), |x| format!("{x:.dec$}{unit}"))
    };
    println!("\n── Summary ─────────────────────────────────────────");
    println!(
        "  Duration           {:.0} s ({} samples)",
        s.duration_s, s.samples
    );
    println!("  Average power      {}", f(s.avg_power_w, " W", 1));
    println!("  Peak power         {}", f(s.max_power_w, " W", 1));
    println!("  Energy used        {}", f(s.energy_wh, " Wh", 2));
    println!("  Average FPS        {}", f(s.avg_fps, "", 1));
    println!("  Efficiency         {}", f(s.fps_per_watt, " FPS/W", 3));
    if let Some(p) = &s.pacing {
        let near = p.near_target.as_ref().unwrap_or(&p.all);
        println!("  1% low             {:.0} FPS", near.low1_fps);
        println!(
            "  Stutters           {} ({:.1}/min)",
            near.stutters, near.stutters_per_min
        );
    }
    println!(
        "  Possible savings   {} ({})",
        f(s.est_savings_w, " W", 1),
        f(s.est_savings_pct, "%", 0)
    );
    if !s.findings.is_empty() {
        println!("\n── Findings ────────────────────────────────────────");
        for x in &s.findings {
            let tag = match x.severity {
                Severity::Opportunity => "SAVE",
                Severity::Warning => "WARN",
                Severity::Info => "INFO",
            };
            println!("  [{tag}] {}", x.message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_target_fps;

    #[test]
    fn target_fps_answers() {
        assert_eq!(parse_target_fps(""), 60.0);
        assert_eq!(parse_target_fps("144"), 144.0);
        assert_eq!(parse_target_fps("abc"), 60.0);
        assert_eq!(parse_target_fps("0"), 60.0);
        assert_eq!(parse_target_fps("NaN"), 60.0);
    }
}
