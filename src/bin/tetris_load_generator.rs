// Spawns a bunch of bots that each connect to the server, matchmake, and play one game.
use p5_tetris::bot::{MultiPlayerBot, MultiTreeSearchBot, MultiRandomBot, TreeSearchBotType};
use p5_tetris::common::ClientCmd::{self};
use p5_tetris::tetris_client::Client;
use std::io::{Error, Result};
use std::result::Result::Err;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const SERVER_ADDR: &str = "127.0.0.1:8080";
// Total number of bots to run.
const NUM_CLIENTS: usize = 10_000;
// Maximum number of clients actively running at once.
const MAX_CONCURRENT_CLIENTS: usize = 200;


/// One client's whole life: register -> matchmake -> play
fn run_client<B: MultiPlayerBot>(username: String, bot: B) -> Result<()> {
    println!("{username}: registering");

    let mut client = Client::register(SERVER_ADDR, &username)?;

    println!("{username}: matchmaking");

    let connection = client.matchmake()?;

    println!("{username}: starting game");

    let result = connection.play(bot)?;

    println!("{username}: finished");

    println!("{username} finished: win={} ticks={}", result.win, result.ticks);

    Ok(())
}

#[tokio::main]
async fn main() {
    let mut tasks = JoinSet::new();

    // Limits how many blocking clients can run simultaneously.
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_CLIENTS));

    for i in 0..NUM_CLIENTS {
        let semaphore = semaphore.clone();

        tasks.spawn(async move {
            // Wait until a client slot becomes available.
            let permit = match semaphore.acquire_owned().await {
                Ok(permit) => permit,
                Err(e) => {
                    return (i, Err(e.to_string()));
                }
            };

            // Run the synchronous client on a blocking thread.
            let result = tokio::task::spawn_blocking(move || {
                let config = Path::new("");

                // Mix of bot types.
                match i % 9 {
                // 0 => run_client(format!("good-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicGoodBot)),
                // 1 => run_client(format!("deep-good-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepGoodBot)),
                // 2 => run_client(format!("balance-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicAllRounder)),
                // 3 => run_client(format!("deep-balance-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepAllRounder)),
                // 4 => run_client(format!("tetris-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicLineHunter)),
                // 5 => run_client(format!("deep-tetris-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepLineHunter)),
                // 6 => run_client(format!("survivor-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::BasicSurvivor)),
                // 7 => run_client(format!("deep-survivor-{i}"), MultiTreeSearchBot::with_type(config, TreeSearchBotType::DeepSurvivor)),
                // 8 => run_client(format!("bad-{i}"),  MultiRandomBot::new(config)),
                    0..8 => run_client(format!("bad-{i}"),  MultiRandomBot::new(config)),
                    _ => unreachable!(),
                }
            })
            .await;

            // Release the client slot once execution finishes.
            drop(permit);

            let result = match result {
                Ok(Ok(())) => Ok(()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(format!("Task panicked: {e}")),
            };

            (i, result)
        });
    }

    println!(
        "Started load generator: {} bots, {} concurrent clients",
        NUM_CLIENTS,
        MAX_CONCURRENT_CLIENTS
    );

    let mut completed = 0;
    let mut failed = 0;

    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((i, Ok(()))) => {
                completed += 1;
            }

            Ok((i, Err(e))) => {
                failed += 1;
                eprintln!("Client {i} failed: {e}");
            }

            Err(e) => {
                failed += 1;
                eprintln!("Task panicked: {e}");
            }
        }

        if (completed + failed) % 100 == 0 {
            println!( "Progress: {}/{} | Completed: {} | Failed: {}",
                completed + failed,
                NUM_CLIENTS,
                completed,
                failed
            );
        }
    }

    println!("========== LOAD TEST FINISHED ==========");
    println!("Total bots: {}", NUM_CLIENTS);
    println!("Completed: {}", completed);
    println!("Failed: {}", failed);
}