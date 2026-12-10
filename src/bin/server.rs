use p5_tetris::tetris_thread_server::{Server, ThreadServerConfig};
use std::io;
use std::path::PathBuf;
use clap::Parser;
use p5_tetris::tetris_async_server::{AsyncServerConfig, run_async_server};
use p5_tetris::tetris_process_server::ProcessServerConfig;

#[derive(Parser)]
struct Args{
    /// Suppress routine server logs while keeping errors visible.
    #[arg(long)]
    silent: bool,
    #[arg(long, default_value = "resources")]
    resources: String,
    #[arg(long, default_value_t = 8080)]
    port: u16,
    #[arg(long, default_value = "threads", value_parser = ["threads", "async", "multi-process"])]
    mode: String,
    #[arg(long)]
    trace_dir: Option<String>,
    #[arg(long)]
    tick_stats: Option<String>,
    /// Directory used to load and save leaderboard.json.
    #[arg(long)]
    leaderboard_dir: Option<PathBuf>,
    #[arg(long, default_value_t = 18000)]
    max_game_ticks: usize,
}

pub fn main() -> io::Result<()>{
    let args = Args::parse();
    let leaderboard_file = args.leaderboard_dir
        .unwrap_or_else(|| PathBuf::from("."))
        .join("leaderboard.json");
    if args.max_game_ticks == 0{
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "max-game-ticks must be greater than zero"));
    }

    if args.mode == "async"{
        let config = AsyncServerConfig{
            silent: args.silent,
            leaderboard_file,
            port: args.port,
            resources: args.resources,
            trace_dir: args.trace_dir,
            tick_stats: args.tick_stats,
            max_game_ticks: args.max_game_ticks,
        };
        let runtime = tokio::runtime::Runtime::new()?;
        return runtime.block_on(run_async_server(config));
    }

    if args.mode == "multi-process"{
        let config = ProcessServerConfig{
            silent: args.silent,
            leaderboard_file,
            port: args.port,
            resources: args.resources,
            trace_dir: args.trace_dir,
            tick_stats: args.tick_stats,
            max_game_ticks: args.max_game_ticks,
        };
        return p5_tetris::tetris_process_server::Server::main_server(config);
    }

    let config = ThreadServerConfig{
        silent: args.silent,
        leaderboard_file,
        port: args.port,
        resources: args.resources,
        trace_dir: args.trace_dir,
        tick_stats: args.tick_stats,
        max_game_ticks: args.max_game_ticks,
    };
    Server::main_server(config)
}
