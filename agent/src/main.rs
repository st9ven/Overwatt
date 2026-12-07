//! Overwatt agent: measures how much power your GPU really needs.
//!
//! Version 0.1 is observe-only: it reads sensors and writes a report. It never
//! changes any GPU, driver or system setting.

mod analysis;
mod frames;
mod model;
mod telemetry;

use clap::{Parser, Subcommand};
use model::{Sample, Severity, Summary};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use telemetry::{DemoSource, GpuSource, NvmlSource};

#[derive(Parser)]
#[command(name = "overwatt", version, about = "Read-only GPU efficiency analyser", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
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
        /// Path to PresentMon.exe (auto-detected next to overwatt.exe if omitted).
        #[arg(long)]
        presentmon: Option<PathBuf>,
        /// Folder where session data is written.
        #[arg(long, default_value = "sessions")]
        out: PathBuf,
        /// Use a simulated RTX 3060 Ti session (works on any machine).
        #[arg(long)]
        demo: bool,
    },
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn open_source(demo: bool, gpu: u32) -> Result<Box<dyn GpuSource>, String> {
    Ok(if demo {
        Box::new(DemoSource::new())
    } else {
        Box::new(NvmlSource::new(gpu)?)
    })
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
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
        } => observe(ObserveOpts {
            gpu,
            target_fps,
            interval_ms,
            duration,
            presentmon,
            out,
            demo,
        }),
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
}

fn find_presentmon() -> Option<PathBuf> {
    let mut dirs = vec![PathBuf::from(".")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    dirs.into_iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.to_lowercase().starts_with("presentmon") && n.to_lowercase().ends_with(".exe")
            })
        })
}

fn observe(o: ObserveOpts) -> Result<(), String> {
    let mut source = open_source(o.demo, o.gpu)?;
    let info = source.info();

    let mut presentmon = if o.demo {
        None
    } else {
        match o.presentmon.clone().or_else(find_presentmon) {
            Some(path) => match frames::PresentMon::spawn(&path) {
                Ok(pm) => Some(pm),
                Err(e) => {
                    eprintln!(
                        "warning: {e}\n         continuing without FPS data (run as administrator?)"
                    );
                    None
                }
            },
            None => {
                eprintln!(
                    "note: PresentMon not found, FPS will not be measured. See README > Setup."
                );
                None
            }
        }
    };

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let dir = o.out.join(format!("session-{stamp}"));
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut log =
        BufWriter::new(File::create(dir.join("samples.jsonl")).map_err(|e| e.to_string())?);

    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst))
            .map_err(|e| e.to_string())?;
    }

    // The demo replays a two-minute session quickly; real sessions run in real time.
    let duration = if o.demo && o.duration == 0 {
        120
    } else {
        o.duration
    };
    let interval = Duration::from_millis(o.interval_ms);
    println!(
        "Overwatt {} | {} | target {:.0} FPS | observe-only, nothing is changed",
        env!("CARGO_PKG_VERSION"),
        info.name,
        o.target_fps
    );
    println!("Recording to {} (Ctrl+C to stop)\n", dir.display());

    let start = Instant::now();
    let mut samples: Vec<Sample> = Vec::new();
    let mut tick: u64 = 0;
    while !stop.load(Ordering::SeqCst) {
        let t = if o.demo {
            tick as f64
        } else {
            start.elapsed().as_secs_f64()
        };
        if duration > 0 && t >= duration as f64 {
            break;
        }
        let mut s = source.sample(t);
        if let Some((app, fps)) = presentmon.as_mut().and_then(|pm| pm.current()) {
            s.fps = Some(fps);
            s.app = Some(app);
        }
        s.est_cap_w = analysis::sample_cap(&info, &s, o.target_fps);
        serde_json::to_writer(&mut log, &s).map_err(|e| e.to_string())?;
        writeln!(log).map_err(|e| e.to_string())?;
        print_live(&s);
        samples.push(s);
        tick += 1;
        if o.demo {
            std::thread::sleep(Duration::from_millis(15));
        } else {
            let next = start + interval * tick as u32;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }
    drop(presentmon);
    log.flush().map_err(|e| e.to_string())?;
    println!();

    let summary = analysis::summarize(info, &samples, o.target_fps);
    fs::write(
        dir.join("summary.json"),
        serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    print_summary(&summary);
    println!("\nSession saved in {}", dir.display());
    println!(
        "Build the visual report with:  python -m overwatt_report \"{}\"",
        dir.display()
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
