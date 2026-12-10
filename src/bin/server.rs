use p5_tetris::tetris_thread_server::{Server, ThreadServerConfig};
use std::io;
use clap::Parser;
use p5_tetris::tetris_async_server::{AsyncServerConfig, run_async_server};
use p5_tetris::tetris_process_server::ProcessServerConfig;

#[derive(Parser)]
struct Args{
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
    #[arg(long, default_value_t = 18000)]
    max_game_ticks: usize,
}

pub fn main() -> io::Result<()>{
    let args = Args::parse();
    if args.max_game_ticks == 0{
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "max-game-ticks must be greater than zero"));
    }

    if args.mode == "async"{
        let config = AsyncServerConfig{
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
            port: args.port,
            resources: args.resources,
            trace_dir: args.trace_dir,
            tick_stats: args.tick_stats,
            max_game_ticks: args.max_game_ticks,
        };
        return p5_tetris::tetris_process_server::Server::main_server(config);
    }

    let config = ThreadServerConfig{
        port: args.port,
        resources: args.resources,
        trace_dir: args.trace_dir,
        tick_stats: args.tick_stats,
        max_game_ticks: args.max_game_ticks,
    };
    Server::main_server(config)
}
