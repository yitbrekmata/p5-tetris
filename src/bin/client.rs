use p5_tetris::bot::{MultiTreeSearchBot, MultiPlayerBot};
use p5_tetris::tetris_client::Client;
use clap::{Parser, Subcommand};
use std::io;
use std::path::Path;

#[derive(Parser)]
struct Args{
    #[arg(long, default_value = "127.0.0.1:8080")]
    server: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command{
    Register{
        #[arg(long)]
        username: String,
    },
    Leaderboard,
    Matchmake{
        #[arg(long)]
        username: String,
        #[arg(long, default_value = "resources")]
        resources: String,
    },
}

pub fn main() -> io::Result<()>{
    let args = Args::parse();
    match args.command{
        Command::Register{username} => {
            Client::register(&args.server, &username)?;
            println!("OK");
        }
        Command::Leaderboard => {
            let mut client = Client::connect(&args.server, "")?;
            println!("{}", client.leaderboard()?);
        }
        Command::Matchmake{username, resources} => {
            let bot = MultiTreeSearchBot::new(Path::new(&resources));
            let mut client = Client::connect(&args.server, &username)?;
            let connection = client.matchmake()?;
            connection.play(bot)?;
        }
    }
    Ok(())
}
