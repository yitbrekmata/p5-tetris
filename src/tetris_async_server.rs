use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::game_engine::{self, GameEngine, Move};

// CONSTANTS (adjustable)
const TICK_MICROS: u64 = 16667;                     // one tick is 1/60 sec
const STARTING_ELO: f64 = 1000.0;                   
const ELO_K: f64 = 32.0;                            
const LEADERBOARD_FILE: &str = "leaderboard.json";  

#[derive(Clone)]
pub struct AsyncServerConfig{  //struct with everything from commandline
    pub port: u16,
    pub resources: String,
    pub trace_dir: Option<String>,
    pub tick_stats: Option<String>,
    pub max_game_ticks: usize,
}


// one row of the leaderboard
//  soserde_json save it to a file and read it back, which is why we have serialize/deserialize
#[derive(Clone, Serialize, Deserialize)]
pub struct PlayerStats{
    pub elo: f64,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
}

pub struct ServerState{
    players: HashMap<String, PlayerStats>, // every bot
    busy_players: HashSet<String>, // bots that are either playing or in a game
    game_count: usize,              
    start_time: u64,       
}

type SharedState = Arc<Mutex<ServerState>>; // easier to usen name

// basicalyl same as match request in threadserver
pub struct MatchRequest{
    username: String,
    tx_client: UnboundedSender<String>, // send lines
    rx_inputs: UnboundedReceiver<Move>, // players INPUTs pipe
}

pub enum MatchmakerMsg{
    Join(MatchRequest),
    Leave(String),  // distonected player, kick them
}


// main entry poiont
// load the leaderboard, starts the matchmaker, then accepts clients forever
pub async fn run_async_server(config: AsyncServerConfig) -> std::io::Result<()>{
    let start_time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    // get the old leaderboard back (empty if there isn't one yet)
    let players = load_leaderboard().await;
    let state: SharedState = Arc::new(Mutex::new(ServerState{
        players: players,
        busy_players: HashSet::new(),
        game_count: 0,
        start_time: start_time, }));

    // make the output folders rn so games don't fail if writing later
    if let Some(dir) = &config.trace_dir{
        tokio::fs::create_dir_all(dir).await?;
    }
    if let Some(dir) = &config.tick_stats {
        tokio::fs::create_dir_all(dir).await?;
    }

    // one matchmaker  for the whole server
    let (tx_matchmaker, rx_matchmaker) = unbounded_channel();
    tokio::spawn(matchmaker_manager(rx_matchmaker, state.clone(), config.clone()));
    let listener = TcpListener::bind(("0.0.0.0", config.port)).await?;
    println!("async server listening on port {}", config.port);

    loop {
        // wait for someone to connect
        let accepted = listener.accept().await;
        let connection = match accepted{
            Ok((stream, _addr)) => stream,
            Err(e) => 
            {
                // one bad accept shouldn't kill the whole server
                eprintln!("accept failed: {}", e);
                continue;
            }
        };
        // every client gets its own task
        tokio::spawn(client_manager(connection, state.clone(), tx_matchmaker.clone()));
    }
}