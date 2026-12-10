use p5_tetris::tetris_thread_server::Server; 
use std::io; 
use std::io::{Error, ErrorKind};
use std::net::{TcpStream, TcpListener};
use p5_tetris::tetris_async_server::{AsyncServerConfig, run_async_server};

pub fn main() -> io::Result<()>{
    let args: Vec<String> = std::env::args().collect();
    if args.contains(&"async".to_string()){
        let config = AsyncServerConfig{
            port: 8080,
            resources: "resources".to_string(),
            trace_dir: Some("traces".to_string()),
            tick_stats: Some("stats".to_string()),
            max_game_ticks: 18000,

        };
        // only start tokio for async mode,  other modes don't get extra threads
        let runtime = tokio::runtime::Runtime::new()?;
        return runtime.block_on(run_async_server(config));
    } else if args.contains(&"multi-process".to_string()) {
        // game child processes are re-launched with this same arg, so they end up here too
        return p5_tetris::tetris_process_server::Server::main_server("127.0.0.1:8080");
    }
    let server = Server::main_server("127.0.0.1:8080")?; //change based on what we want to implement (like if we want to check process do Server::main_server_thread)
    Ok(())
}