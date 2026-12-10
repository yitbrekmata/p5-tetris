use clap::Parser;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Summarize a directory of per-game tick timing files")]
struct Args {
    /// Directory containing .txt files with: tick interval_us lateness_us.
    #[arg(long)]
    dir: PathBuf,
}

// Nearest-rank percentiles: sort first, then take ceil(p * sample count).
fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    sorted[(fraction * sorted.len() as f64).ceil().max(1.0) as usize - 1]
}

fn summarize(label: &str, values: &mut [f64]) {
    values.sort_by(f64::total_cmp);
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    println!(
        "{label:<24} {mean:>10.3} {:>10.3} {:>10.3} {:>10.3} {:>10.3}",
        percentile(values, 0.5),
        percentile(values, 0.95),
        percentile(values, 0.99),
        values[values.len() - 1],
    );
}

fn read_game(path: &Path) -> io::Result<(Vec<f64>, Vec<f64>)> {
    let mut intervals = Vec::new();
    let mut lateness = Vec::new();
    let mut previous_tick = 0;
    for (index, line) in BufReader::new(File::open(path)?).lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{}:{}: expected increasing positive tick, nonnegative interval_us, signed lateness_us",
                    path.display(),
                    index + 1
                ),
            )
        };
        let mut fields = line.split_whitespace();
        let tick: u64 = fields
            .next()
            .ok_or_else(&invalid)?
            .parse()
            .map_err(|_| invalid())?;
        let interval: u64 = fields
            .next()
            .ok_or_else(&invalid)?
            .parse()
            .map_err(|_| invalid())?;
        let late: i64 = fields
            .next()
            .ok_or_else(&invalid)?
            .parse()
            .map_err(|_| invalid())?;
        if fields.next().is_some() || tick <= previous_tick {
            return Err(invalid());
        }
        previous_tick = tick;
        intervals.push(interval as f64 / 1000.0);
        lateness.push(late as f64 / 1000.0);
    }
    Ok((intervals, lateness))
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let mut paths = Vec::new();
    for entry in fs::read_dir(&args.dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.path().extension().is_some_and(|ext| ext == "txt")
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    let mut intervals = Vec::new();
    let mut lateness = Vec::new();
    let mut game_p99 = Vec::new();
    let mut final_lateness = Vec::new();
    let mut empty_files = 0;
    for path in &paths {
        let (mut game_intervals, game_lateness) = read_game(path)?;
        let Some(&last_lateness) = game_lateness.last() else {
            empty_files += 1;
            continue;
        };
        final_lateness.push(last_lateness);
        game_intervals.sort_by(f64::total_cmp);
        game_p99.push(percentile(&game_intervals, 0.99));
        intervals.extend(game_intervals);
        lateness.extend(game_lateness);
    }
    if intervals.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "No tick samples found in .txt files",
        ));
    }
    let over_20ms = intervals
        .iter()
        .filter(|&&interval| interval > 20.0)
        .count();
    println!("Directory: {}", args.dir.display());
    println!(
        "Games with samples: {} | Empty files: {} | Tick samples: {}",
        game_p99.len(),
        empty_files,
        intervals.len()
    );
    println!("Target interval: 16.667 ms (60 Hz)");
    println!(
        "Intervals above 20 ms: {over_20ms}/{} ({:.2}%)",
        intervals.len(),
        over_20ms as f64 / intervals.len() as f64 * 100.0
    );
    println!();
    println!(
        "{:<24} {:>10} {:>10} {:>10} {:>10} {:>10}",
        "All values in ms", "Mean", "Median", "p95", "p99", "Max"
    );
    summarize("Tick interval (pooled)", &mut intervals);
    summarize("Tick lateness (pooled)", &mut lateness);
    summarize("Per-game interval p99", &mut game_p99);
    Ok(())
}
