// Repeatedly matchmake a population of bots until the workload deadline.
use clap::Parser;
use p5_tetris::bot::{
    MultiPlayerBot, MultiRandomBot, MultiTreeSearchBot, TetrisAction, TreeSearchBotType,
};
use p5_tetris::server_common::parse_seed;
use rand::RngExt;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, sleep_until, timeout_at};

// Keep the count correct on game errors and when the deadline cancels a bot.
struct ActiveBot<'a>(&'a AtomicUsize);

impl<'a> ActiveBot<'a> {
    fn new(active: &'a AtomicUsize) -> Self {
        active.fetch_add(1, Ordering::Relaxed);
        Self(active)
    }
}

impl Drop for ActiveBot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

// One bot's results during this run, for the average winrate.
#[derive(Default)]
struct BotRecord {
    wins: AtomicUsize,
    games: AtomicUsize,
}

// Keep each client's strategy for the whole run. Search bots are initialized
// lazily on the blocking pool because their constructors also plan moves.
enum LoadBot {
    Random(MultiRandomBot),
    Search {
        bot: Option<Box<MultiTreeSearchBot>>,
        bot_type: TreeSearchBotType,
        resources: String,
    },
}

enum BotUpdate {
    Start { player_id: u8, seed: [u8; 16] },
    Frame([TetrisAction; 2]),
}

impl BotUpdate {
    fn apply(self, bot: &mut impl MultiPlayerBot) -> TetrisAction {
        match self {
            Self::Start { player_id, seed } => bot.start_game(player_id, seed),
            Self::Frame(actions) => bot.update_with(&actions),
        }
        bot.get_move()
    }
}

impl LoadBot {
    async fn next_action(
        &mut self,
        update: BotUpdate,
        search_slots: &Arc<Semaphore>,
    ) -> Result<TetrisAction> {
        match self {
            Self::Random(bot) => Ok(update.apply(bot)),
            Self::Search {
                bot,
                bot_type,
                resources,
            } => {
                // Bound blocking work so thousands of search bots cannot each
                // launch their own search workers simultaneously.
                let permit = search_slots
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(Error::other)?;
                let previous = bot.take();
                let bot_type = *bot_type;
                let resources = resources.clone();
                let (updated, action) = tokio::task::spawn_blocking(move || {
                    // Hold the permit until the search finishes, even if the
                    // client's async task is cancelled at the workload deadline.
                    let _permit = permit;
                    let mut bot = previous.unwrap_or_else(|| {
                        Box::new(MultiTreeSearchBot::with_type(
                            Path::new(&resources),
                            bot_type,
                        ))
                    });
                    let action = update.apply(bot.as_mut());
                    (bot, action)
                })
                .await
                .map_err(Error::other)?;
                *bot = Some(updated);
                Ok(action)
            }
        }
    }
}

#[derive(Parser)]
#[command(name = "load-generator")]
struct Args {
    #[arg(value_name = "N")]
    n: usize,
    #[arg(long, default_value = "127.0.0.1:8080")]
    server: String,
    /// Use a different prefix for every load generator connected to the server.
    #[arg(long, default_value = "load-bot")]
    username_prefix: String,
    #[arg(long, default_value = "resources")]
    resources: String,
    /// Percentage of search bots, rounded down; the rest use random actions.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(0..=100))]
    search_percent: u32,
    /// Maximum concurrent search-bot updates (each search uses worker threads).
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    search_concurrency: u32,
    /// Duration in seconds; active connections close at the deadline.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..))]
    duration: u64,
}

async fn send(connection: &mut BufReader<TcpStream>, message: &str) -> Result<()> {
    connection
        .get_mut()
        .write_all(format!("{message}\n").as_bytes())
        .await
}

async fn receive(connection: &mut BufReader<TcpStream>) -> Result<String> {
    let mut line = String::new();
    if connection.read_line(&mut line).await? == 0 {
        return Err(Error::new(ErrorKind::UnexpectedEof, "Server disconnected"));
    }
    Ok(line.trim_end().to_string())
}

fn protocol_error(stage: &str, response: &str) -> Error {
    Error::new(
        ErrorKind::InvalidData,
        format!("Unexpected server response during {stage}: {response:?}"),
    )
}

// Async sockets allow cancellation even while waiting indefinitely for a match.
async fn play_game(
    connection: &mut BufReader<TcpStream>,
    username: &str,
    bot: &mut LoadBot,
    search_slots: &Arc<Semaphore>,
) -> Result<bool> {
    send(connection, &format!("MATCHMAKE {username}")).await?;
    loop {
        let line = receive(connection).await?;
        let invalid = || protocol_error("matchmaking", &line);
        let mut tokens = line.split_whitespace();
        match tokens.next() {
            Some("QUEUING") => {}
            Some("GAME_START") => {
                let player_id = tokens
                    .next()
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?;
                let seed = parse_seed(tokens.next().ok_or_else(invalid)?)?;
                let action = bot
                    .next_action(BotUpdate::Start { player_id, seed }, search_slots)
                    .await?;
                send(connection, &format!("INPUT {action:?}")).await?;
                break;
            }
            _ => return Err(invalid()),
        }
    }
    loop {
        let line = receive(connection).await?;
        let invalid = || protocol_error("gameplay", &line);
        let mut tokens = line.split_whitespace();
        match tokens.next() {
            Some("FRAME") => {
                let _frame: usize = tokens
                    .next()
                    .ok_or_else(invalid)?
                    .parse()
                    .map_err(|_| invalid())?;
                let mut actions = [TetrisAction::E; 2];
                for action in &mut actions {
                    *action = tokens
                        .next()
                        .ok_or_else(invalid)?
                        .parse()
                        .map_err(|_| invalid())?;
                }
                let action = bot
                    .next_action(BotUpdate::Frame(actions), search_slots)
                    .await?;
                send(connection, &format!("INPUT {action:?}")).await?;
            }
            // true if this bot won (LOSS and DRAW both count as not winning)
            Some("GAMEOVER") => return Ok(tokens.next() == Some("WIN")),
            _ => return Err(invalid()),
        }
    }
}

async fn random_wait() {
    // Independent uniform pauses between zero and one second.
    let seconds = rand::rng().random_range(0.0..1.0);
    sleep(Duration::from_secs_f64(seconds)).await;
}

async fn run_client(
    server: &str,
    username: &str,
    completed: &AtomicUsize,
    failed: &AtomicUsize,
    active: &AtomicUsize,
    record: &BotRecord,
    mut bot: LoadBot,
    search_slots: &Arc<Semaphore>,
) {
    random_wait().await;
    let mut registered = false;
    loop {
        let result: Result<()> = async {
            let mut connection = BufReader::new(TcpStream::connect(server).await?);
            if !registered {
                send(&mut connection, &format!("REGISTER {username}")).await?;
                let response = receive(&mut connection).await?;
                match response.as_str() {
                    // ERR means the name is taken, i.e. this bot was registered by an
                    // earlier run (saved leaderboard), so just go matchmake with it
                    "OK" | "ERR" => registered = true,
                    _ => return Err(protocol_error("registration", &response)),
                }
            }
            loop {
                let won = {
                    // Active includes matchmaking and playing, but excludes pauses.
                    let _active = ActiveBot::new(active);
                    play_game(&mut connection, username, &mut bot, search_slots).await?
                };
                completed.fetch_add(1, Ordering::Relaxed);
                record.games.fetch_add(1, Ordering::Relaxed);
                if won {
                    record.wins.fetch_add(1, Ordering::Relaxed);
                }
                random_wait().await;
            }
        }
        .await;
        if let Err(error) = result {
            failed.fetch_add(1, Ordering::Relaxed);
            eprintln!("{username}: {error}; retrying");
        }
        random_wait().await;
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if args.n == 0 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "N must be greater than zero",
        ));
    }
    let longest_username = format!("{}-{}", args.username_prefix, args.n - 1);
    if args.username_prefix.is_empty()
        || !args.username_prefix.is_ascii()
        || args
            .username_prefix
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        || longest_username.len() > 32
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "username prefix must be nonempty ASCII without whitespace or control characters; prefix-index must fit within 32 characters",
        ));
    }
    // Read config.json once before timing the workload, then clone the bot's
    // in-memory state. start_game resets each bot using the server's game seed.
    let bot_template = MultiRandomBot::new(Path::new(""));
    let search_slots = Arc::new(Semaphore::new(args.search_concurrency as usize));
    let started = Instant::now();
    let deadline = started + Duration::from_secs(args.duration);
    let completed = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let active = Arc::new(AtomicUsize::new(0));
    // one record per bot, indexed by bot number
    let records: Arc<Vec<BotRecord>> =
        Arc::new((0..args.n).map(|_| BotRecord::default()).collect());
    let sampled_active = active.clone();
    let sampler = tokio::spawn(async move {
        let mut samples = Vec::new();
        // Sample halfway through each second, avoiding startup and shutdown boundaries.
        let mut interval =
            interval_at(started + Duration::from_millis(500), Duration::from_secs(1));
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = sleep_until(deadline) => break,
                _ = interval.tick() => samples.push(sampled_active.load(Ordering::Relaxed)),
            }
        }
        samples
    });
    let mut tasks = JoinSet::new();
    let mut search_budget = 0;
    let mut basic_count = 0;
    let mut deep_count = 0;
    for i in 0..args.n {
        let server = args.server.clone();
        let username = format!("{}-{i}", args.username_prefix);
        let completed = completed.clone();
        let failed = failed.clone();
        let active = active.clone();
        let records = records.clone();
        // Spread search bots across the population, with exactly
        // floor(N * search_percent / 100) searches rather than a random count.
        search_budget += args.search_percent;
        let bot = if search_budget >= 100 {
            search_budget -= 100;
            let bot_type = if basic_count == deep_count {
                basic_count += 1;
                TreeSearchBotType::BasicGoodBot
            } else {
                deep_count += 1;
                TreeSearchBotType::DeepGoodBot
            };
            LoadBot::Search {
                bot: None,
                bot_type,
                resources: args.resources.clone(),
            }
        } else {
            LoadBot::Random(bot_template.clone())
        };
        let search_slots = search_slots.clone();
        tasks.spawn(async move {
            let _ = timeout_at(
                deadline,
                run_client(
                    &server,
                    &username,
                    &completed,
                    &failed,
                    &active,
                    &records[i],
                    bot,
                    &search_slots,
                ),
            )
            .await;
        });
    }
    println!(
        "Started load generator: {} bots for {} seconds",
        args.n, args.duration
    );
    println!(
        "Bot mix: {} random, {} basic search, {} deep search; search concurrency: {}",
        args.n - basic_count - deep_count,
        basic_count,
        deep_count,
        args.search_concurrency,
    );
    while let Some(result) = tasks.join_next().await {
        result.map_err(Error::other)?;
    }
    let samples = sampler.await.map_err(Error::other)?;
    let average_active = if samples.is_empty() {
        0.0
    } else {
        samples.iter().map(|&count| count as f64).sum::<f64>() / samples.len() as f64
    };
    println!("========== LOAD TEST FINISHED ==========");
    println!("Total bots: {}", args.n);
    println!("Completed games: {}", completed.load(Ordering::Relaxed));
    println!("Failed attempts: {}", failed.load(Ordering::Relaxed));
    println!(
        "Average load: {:.2}/{} active bots ({:.2}%) across {} samples",
        average_active,
        args.n,
        average_active / args.n as f64 * 100.0,
        samples.len(),
    );
    // Give each bot with completed games equal weight; draws count as non-wins.
    let winrates: Vec<f64> = records
        .iter()
        .filter_map(|record| {
            let games = record.games.load(Ordering::Relaxed);
            if games == 0 {
                None
            } else {
                let wins = record.wins.load(Ordering::Relaxed);
                Some(wins as f64 / games as f64)
            }
        })
        .collect();

    println!("Bots with completed games: {}", winrates.len());
    if winrates.is_empty() {
        println!("No completed games; win-rate statistics unavailable.");
    } else {
        let count = winrates.len() as f64;
        let mean = winrates.iter().sum::<f64>() / count;
        let variance = winrates
            .iter()
            .map(|rate| (rate - mean).powi(2))
            .sum::<f64>()
            / count;
        let mean_distance = winrates.iter().map(|rate| (rate - 0.5).abs()).sum::<f64>() / count;

        println!("Average win rate: {:.2}%", mean * 100.0);
        println!(
            "Win-rate standard deviation: {:.2} percentage points",
            variance.sqrt() * 100.0
        );
        println!(
            "Mean absolute distance from 50%: {:.2} percentage points",
            mean_distance * 100.0
        );
    }
    println!("Connections still active at the deadline were closed.");
    Ok(())
}
