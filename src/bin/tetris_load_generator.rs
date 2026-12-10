// Spawns a bunch of bots that each connect to the server, matchmake, and play one game.
use p5_tetris::bot::{MultiPlayerBot, MultiTreeSearchBot, MultiRandomBot, TreeSearchBotType};
use p5_tetris::common::ClientCmd::{self};
use p5_tetris::tetris_client::Client;
use std::io::{Error, Result};
use std::result::Result::Err;
use std::path::Path;
use tokio::task::JoinSet;

const SERVER_ADDR: &str = "127.0.0.1:8080";
const NUM_CLIENTS: usize = 10_000; // keep this even so everyone gets an opponent

/// One client's whole life: register -> matchmake -> play
fn run_client<B: MultiPlayerBot>(username: String, bot: B) -> Result<()> {
    let mut client = Client::register(SERVER_ADDR, &username)?;
    let connection = client.matchmake()?;
    let result = connection.play(bot)?;
    println!("{username} finished: win={} ticks={}", result.win, result.ticks);
    Ok(())
}

fn input_path(file: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("cli-tests")
        .join(file)
        .to_str()
        .unwrap()
        .to_string()
}

#[tokio::main]
async fn main(){

    let mut tasks = JoinSet::new();
    
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");


    for i in 0..NUM_CLIENTS {
        tasks.spawn_blocking(move || {
            let config = Path::new("");
            // mix of bot types; usernames must be unique or REGISTER fails
            let res: Result<()> = match i % 9 {
                0 => run_client(format!("good-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicGoodBot)),
                1 => run_client(format!("deep-good-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepGoodBot)),

                2 => run_client(format!("balance-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicAllRounder)),
                3 => run_client(format!("deep-balance-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepAllRounder)),

                4 => run_client(format!("tetris-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicLineHunter)),
                5 => run_client(format!("deep-tetris-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepLineHunter)),

                6 => run_client(format!("survivor-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicSurvivor)),
                7 => run_client(format!("deep-survivor-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepSurvivor)),

                9 => run_client(format!("bad-{i}"),  MultiRandomBot::new(config)),

                _ => Err(Error::other("Weird mishap with % operation on i"))
            };

            (i, res) // for debugging
        });

    }

    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((_, Ok(()))) => {}
            Ok((i, Err(e))) => eprintln!("client {i} failed: {e}"),
            Err(e) => eprintln!("task panicked: {e}"),
        }
    }

}