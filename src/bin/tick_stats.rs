use clap::Parser;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(about = "Summarize per-game tick timing and matchmaking queue waits")]
struct Args {
    /// Directory containing .txt files with: tick interval_us lateness_us.
    #[arg(long)]
    dir: PathBuf,
    /// Queue log path; defaults to <dir>/queue_times.txt.
    #[arg(long)]
    queue_times: Option<PathBuf>,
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

fn read_queue_times(reader: impl BufRead, path: &Path) -> io::Result<Vec<f64>> {
    let mut waits = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{}:{}: expected player1 wait1_ms player2 wait2_ms elo_gap (nonnegative waits and finite, nonnegative gap)",
                    path.display(),
                    index + 1
                ),
            )
        };
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(invalid());
        }
        let wait_one: u64 = fields[1].parse().map_err(|_| invalid())?;
        let wait_two: u64 = fields[3].parse().map_err(|_| invalid())?;
        let gap: f64 = fields[4].parse().map_err(|_| invalid())?;
        if !gap.is_finite() || gap < 0.0 {
            return Err(invalid());
        }
        // Unlike tick data, the server already records queue waits in milliseconds.
        waits.extend([wait_one as f64, wait_two as f64]);
    }
    Ok(waits)
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    let queue_path = args
        .queue_times
        .clone()
        .unwrap_or_else(|| args.dir.join("queue_times.txt"));
    let mut queue_waits = match File::open(&queue_path) {
        Ok(file) => read_queue_times(BufReader::new(file), &queue_path)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound && args.queue_times.is_none() => {
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in fs::read_dir(&args.dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry.file_name() != "queue_times.txt"
            && entry.path() != queue_path
            && entry.path().extension().is_some_and(|ext| ext == "txt")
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
    if intervals.is_empty() && queue_waits.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "No tick or queue-wait samples found",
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
    if !intervals.is_empty() {
        println!("Target interval: 16.667 ms (60 Hz)");
        println!(
            "Intervals above 20 ms: {over_20ms}/{} ({:.2}%)",
            intervals.len(),
            over_20ms as f64 / intervals.len() as f64 * 100.0
        );
    }
    println!("Queue log: {}", queue_path.display());
    println!(
        "Matched pairs: {} | Player queue-wait samples: {}",
        queue_waits.len() / 2,
        queue_waits.len()
    );
    println!();
    println!(
        "{:<24} {:>10} {:>10} {:>10} {:>10} {:>10}",
        "All values in ms", "Mean", "Median", "p95", "p99", "Max"
    );
    if !intervals.is_empty() {
        summarize("Tick interval (pooled)", &mut intervals);
        summarize("Tick lateness (pooled)", &mut lateness);
        summarize("Per-game interval p99", &mut game_p99);
        summarize("Final game lateness", &mut final_lateness);
    } else {
        println!("No tick samples available.");
    }
    if !queue_waits.is_empty() {
        summarize("Queue wait (per player)", &mut queue_waits);
        println!(
            "Queue waits cover matched players only; requests still waiting or abandoned are excluded."
        );
    } else {
        println!("No queue-wait samples available (log missing or empty).");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn queue_waits_include_both_players_and_preserve_milliseconds() {
        let input = "alice 0 bob 120 32.5\n\ncarol 25 dave 5 0.0\n";
        let mut waits = read_queue_times(Cursor::new(input), Path::new("queue_times.txt")).unwrap();
        assert_eq!(waits, vec![0.0, 120.0, 25.0, 5.0]);
        waits.sort_by(f64::total_cmp);
        assert_eq!(percentile(&waits, 0.5), 5.0);
        assert_eq!(percentile(&waits, 0.99), 120.0);
    }

    #[test]
    fn invalid_queue_rows_report_the_source_line() {
        for row in [
            "alice -1 bob 20 0.0",
            "alice 1 bob 20",
            "alice 1 bob 20 NaN",
            "alice 1 bob 20 0.0 extra",
        ] {
            let input = format!("\n{row}\n");
            let error =
                read_queue_times(Cursor::new(input), Path::new("queue_times.txt")).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(error.to_string().contains("queue_times.txt:2:"));
        }
    }
}
