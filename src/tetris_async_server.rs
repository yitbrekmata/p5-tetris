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

// client tasks; one of these per connection
// read lines from the client until they disconnect, ignore any bad/invalid lines
async fn client_manager(connection: TcpStream, state: SharedState, tx_matchmaker: UnboundedSender<MatchmakerMsg>){
    // split so reading and writing can happen in different tasks
    let (read_half, write_half) = connection.into_split();

    // start the writer task, we talk to it through tx_writer
    let (tx_writer, rx_writer) = unbounded_channel();
    tokio::spawn(client_writer(write_half, rx_writer));

    let mut lines = BufReader::new(read_half).lines();
    let mut tx_game: Option<UnboundedSender<Move>> = None;  // where INPUTs go, Some once we matchmake
    let mut my_username: Option<String> = None;   // who matched as
    loop
    {
        let next = lines.next_line().await;
        let line = match next {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(_) => break,
        };
        let mut tokens = line.split_whitespace();
        let command = tokens.next();

        match command{
            Some("REGISTER") => {
                // no name given - empty name then register() says ERR
                let username = match tokens.next(){
                    Some(name) => name,
                    None => "",
                };
                let reply = register(&state, username);

                // save right away so a new bot survives a restart
                if reply == "OK"{
                    let copy_of_players = state.lock().unwrap().players.clone();
                    let temp_name = format!("reg-{}", username);
                    save_leaderboard(&copy_of_players, &temp_name).await;
                }
                let _ = tx_writer.send(reply);
            }
            Some("LEADERBOARD") => 
            {
                let text = leaderboard_text(&state);
                let _ = tx_writer.send( text );
            }

            Some("MATCHMAKE") => {
                let username = match tokens.next(){
                    Some(name) => name.to_string(),
                    None => {
                        let _ = tx_writer.send("ERR".to_string());
                        continue;
                    }
                    };

                //has to be registered, and can't already be queued or playing
                if !try_mark_busy(&state, &username){
                    let _ = tx_writer.send("ERR".to_string());
                    continue;
                }

                //brand new input channel for this game
                let (tx_inputs, rx_inputs) = unbounded_channel();
                tx_game = Some(tx_inputs);
                my_username = Some(username.clone());
                let _ = tx_writer.send("QUEUING".to_string());

                //hand the matchmaker everything it needs to start a game with us
                let request = MatchRequest{
                    username: username,
                    tx_client: tx_writer.clone(),
                    rx_inputs: rx_inputs,
                };
                let _ = tx_matchmaker.send(MatchmakerMsg::Join(request));
            }

            Some("INPUT") => {
                // turn the letter into a Move, junk letters become None and get ignored
                let action = match tokens.next(){
                    Some(letter) => letter.parse::<Move>().ok(),
                    None => None,
                };

                // only forward it if it's a real move AND we're queued / in a game
                if let Some(action) = action{
                    if let Some(sender) = &tx_game {
                        let _ = sender.send(action);
                    }
            }}

            _ => {
                // unknown command ->just ignore it
            }
        }
    }

    // if we get here the client is gone
    // tx_game gets dropped when this function ends, which tells a running game we left
    // if we were still sitting in the queue, ask the matchmaker to take us out
    if let Some(username) = my_username{
        let _ = tx_matchmaker.send(MatchmakerMsg::Leave(username));
    }
}

// write half | stop when everyone holding a sender is gone, or  socket breaks
async fn client_writer(mut write_half: OwnedWriteHalf, mut rx_writer: UnboundedReceiver<String>)
{
    loop{
        let line = match rx_writer.recv().await{
            Some(line) => line,
            None => break,  // no senders left
            };
        let message = format!("{}\n", line);
        let result = write_half.write_all(message.as_bytes()).await;
        if result.is_err(){
            break;  // client is gone
        }
    }
}

// REGISTER <username>
fn register(state: &SharedState, username: &str) -> String{
    if username.len() == 0 || username.len() > 32 || !username.is_ascii(){ // check for legnth, ascii chars
        return "ERR".to_string();
    }
    let mut state = state.lock().unwrap();
    if state.players.contains_key(username){ // alr exists
        return "ERR".to_string();
    }
    let new_player = PlayerStats{ elo: STARTING_ELO, wins: 0, losses: 0, draws: 0 }; // defualt vals for stats
    state.players.insert(username.to_string(), new_player);
    return "OK".to_string();
}

// marks a bot as busy
// returns false if it isn't registered or it's alr busy
fn try_mark_busy(state: &SharedState, username: &str) -> bool {
    let mut state = state.lock().unwrap();
    if !state.players.contains_key(username){
        return false;
    }
    if state.busy_players.contains(username)
    {
        return false;
    }
    state.busy_players.insert(username.to_string());
    return true;
}

// builds the whole LEADERBOARD reply
//highest elo first, if two bots have the same elo the one smaller name goes first alpahteically
fn leaderboard_text(state: &SharedState) -> String{
    let mut rows: Vec<(String, PlayerStats)> = Vec::new(); // copy everything out so we let go of the lock quickly
    {
        let state = state.lock().unwrap();
        for (name, stats) in state.players.iter(){
            rows.push((name.clone(), stats.clone()));
        }

    } //relase lock by this pt

    rows.sort_by(|a, b| {
        if a.1.elo > b.1.elo{
            std::cmp::Ordering::Less  // a > b
        }
        else if a.1.elo < b.1.elo {
            std::cmp::Ordering::Greater // b > a
        }
        else{
            a.0.cmp(&b.0) // b = a, cmp using names
        }
    });


    let mut text = format!("LEADERBOARD {}", rows.len());
    for i in 0..rows.len(){
        let name = &rows[i].0;
        let stats =  &rows[i].1;
        let rank = i + 1;
        let elo = stats.elo.round() as i64;
        text += &format!( "\n{} {} {} {} {} {}", rank, name, elo, stats.wins, stats.losses, stats.draws);
    }
    return text;
}

// Matchmaker task holds the waiting players and pairs them up
// currently FIFO: as soon as 2 are waiting, the 2 oldest play
// TODO FOR PART 5 : make this better, i.e pair the closest elo and allow a bigger elo gap or smth
async fn matchmaker_manager(mut rx_matchmaker: UnboundedReceiver<MatchmakerMsg>, state: SharedState, config: AsyncServerConfig){
    let mut waiting: Vec<MatchRequest> = Vec::new();
    loop
    {
        let msg = match rx_matchmaker.recv().await{
            Some(msg) => msg,
            None => break,
        };

        match msg {

            
            MatchmakerMsg::Join(request) => {
                waiting.push(request);
            }
            MatchmakerMsg::Leave(username) =>
            {
                // only matters if they're still waiting
                // (if they're in a game, simulate_game notices on its own)
                let mut found_at: Option<usize> = None;
                for i in 0..waiting.len(){
                    if waiting[i].username == username{
                        found_at = Some(i);
                    }
                }
                if let Some(i ) = found_at{
                    waiting.remove(i);
                    state.lock().unwrap().busy_players.remove( &username );
                }
            }
        }

        // start as many games as possible
        while waiting.len() >= 2 {
            let player_one = waiting.remove(0);
            let player_two = waiting.remove(0);
            tokio::spawn(simulate_game(player_one, player_two, state.clone(), config.clone() ) );
        }
    }
}