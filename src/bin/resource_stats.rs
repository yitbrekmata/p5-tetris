// Summarize pidstat -u -h [-H] and memwatch.sh logs.
// Also builds standalone: rustc --edition 2024 resource_stats.rs -o resource-stats
use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

fn invalid(path: &Path, line: usize, message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}:{line}: {message}", path.display()),
    )
}

fn read_cpu(reader: impl BufRead, path: &Path) -> io::Result<Vec<f64>> {
    let mut columns = None;
    let mut totals = BTreeMap::<String, f64>::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        let fields: Vec<_> = line
            .trim_start_matches([' ', '\t', '#'])
            .split_whitespace()
            .collect();
        if fields.is_empty() {
            continue;
        }
        if let (Some(cpu), Some(pid), Some(uid)) = (
            fields.iter().position(|&field| field == "%CPU"),
            fields.iter().position(|&field| field == "PID"),
            fields.iter().position(|&field| field == "UID"),
        ) {
            columns = Some((cpu, pid, uid));
            continue;
        }
        let Some((cpu, pid, uid)) = columns else {
            continue;
        };
        // Some pidstat versions omit AM/PM from the header's Time label.
        let timestamp_len = if fields.get(1).is_some_and(|field| {
            field.eq_ignore_ascii_case("AM") || field.eq_ignore_ascii_case("PM")
        }) {
            2
        } else {
            1
        };
        let Some(cpu) = cpu.checked_sub(uid).map(|offset| offset + timestamp_len) else {
            continue;
        };
        let Some(pid) = pid.checked_sub(uid).map(|offset| offset + timestamp_len) else {
            continue;
        };
        // Ignore banners and pidstat's final per-process Average rows.
        if fields[0].starts_with("Average")
            || !fields
                .get(pid)
                .is_some_and(|field| field.parse::<u64>().is_ok())
        {
            continue;
        }
        let value: f64 = fields
            .get(cpu)
            .and_then(|field| field.parse().ok())
            .filter(|value: &f64| value.is_finite() && *value >= 0.0)
            .ok_or_else(|| invalid(path, index + 1, "expected a nonnegative numeric %CPU value"))?;
        // Everything before UID is the timestamp, including AM/PM if present.
        // Sum parent and child processes within a sample; never average PIDs.
        let timestamp = fields[..timestamp_len].join(" ");
        *totals.entry(timestamp).or_default() += value;
    }
    if totals.is_empty() {
        return Err(invalid(
            path,
            0,
            "no CPU samples found; use pidstat -u -h -C tetris-server 1",
        ));
    }
    Ok(totals.into_values().collect())
}

fn read_memory(reader: impl BufRead, path: &Path) -> io::Result<Vec<f64>> {
    let mut values = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.is_empty() || fields == ["time", "num_procs", "total_kb"] {
            continue;
        }
        if fields.len() != 3 || fields.iter().any(|field| field.parse::<u64>().is_err()) {
            return Err(invalid(
                path,
                index + 1,
                "expected timestamp process_count total_kb",
            ));
        }
        // memwatch already sums PSS across server processes. Convert KiB to MiB.
        values.push(fields[2].parse::<u64>().unwrap() as f64 / 1024.0);
    }
    if values.is_empty() {
        return Err(invalid(path, 0, "no memory samples found"));
    }
    Ok(values)
}

fn summary(values: &[f64]) -> (f64, f64) {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let peak = values.iter().copied().fold(0.0, f64::max);
    (mean, peak)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("Usage: resource-stats <cpu-log.txt> <memory-log.txt>");
        return Ok(());
    }
    if args.len() != 2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Usage: resource-stats <cpu-log.txt> <memory-log.txt>",
        ));
    }
    let cpu_path = Path::new(&args[0]);
    let memory_path = Path::new(&args[1]);
    let cpu = read_cpu(BufReader::new(File::open(cpu_path)?), cpu_path)?;
    let memory = read_memory(BufReader::new(File::open(memory_path)?), memory_path)?;
    let (cpu_mean, cpu_peak) = summary(&cpu);
    let (memory_mean, memory_peak) = summary(&memory);

    println!("CPU log: {}", cpu_path.display());
    println!("Memory log: {}", memory_path.display());
    println!();
    println!(
        "{:<24} {:>12} {:>12} {:>10}",
        "Measurement", "Average", "Peak", "Samples"
    );
    println!(
        "{:<24} {:>12.2} {:>12.2} {:>10}",
        "Server CPU (%)",
        cpu_mean,
        cpu_peak,
        cpu.len()
    );
    println!(
        "{:<24} {:>12.2} {:>12.2} {:>10}",
        "Server PSS (MiB)",
        memory_mean,
        memory_peak,
        memory.len()
    );
    println!();
    println!("CPU: process totals per timestamp; 100% means one fully occupied CPU core.");
    println!("Memory: total PSS across server processes, averaged over recorded samples.");
    println!("CPU and memory logs are summarized independently; use matching workload windows.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn cpu_sums_processes_before_averaging_samples() {
        let input = "Linux test\n# Time UID PID %usr %system %guest %wait %CPU CPU Command\n\
            12:00:01 1000 10 0 0 0 0 30.0 0 tetris-server\n\
            12:00:01 1000 11 0 0 0 0 50.0 1 tetris-server\n\
            12:00:02 1000 10 0 0 0 0 40.0 0 tetris-server\n\
            Average: 1000 10 0 0 0 0 999.0 0 tetris-server\n";
        let cpu = read_cpu(Cursor::new(input), Path::new("cpu.txt")).unwrap();
        assert_eq!(cpu, vec![80.0, 40.0]);
        assert_eq!(summary(&cpu), (60.0, 80.0));
    }

    #[test]
    fn cpu_supports_epoch_and_am_pm_timestamps() {
        for (header, timestamp) in [
            ("Time", "1797000000"),
            ("Time AM", "12:00:01 AM"),
            ("Time", "12:00:01 PM"),
        ] {
            let input = format!(
                "# {header} UID PID %CPU Command\n{timestamp} 1000 10 120.0 tetris-server\n"
            );
            let cpu = read_cpu(Cursor::new(input), Path::new("cpu.txt")).unwrap();
            assert_eq!(cpu, vec![120.0]);
        }
    }

    #[test]
    fn memory_converts_units_and_rejects_incomplete_rows() {
        let input = "time num_procs total_kb\n1797000000 1 1024\n1797000001 2 3072\n";
        let memory = read_memory(Cursor::new(input), Path::new("memory.txt")).unwrap();
        assert_eq!(summary(&memory), (2.0, 3.0));
        assert!(read_memory(Cursor::new("1797000000 1\n"), Path::new("memory.txt")).is_err());
    }

    #[test]
    fn empty_logs_are_errors() {
        assert!(read_cpu(Cursor::new(""), Path::new("cpu.txt")).is_err());
        assert!(
            read_memory(
                Cursor::new("time num_procs total_kb\n"),
                Path::new("memory.txt")
            )
            .is_err()
        );
    }
}
