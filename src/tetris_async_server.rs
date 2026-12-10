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
pub const TICK_MICROS: u64 = 16667;                     // one tick is 1/60 sec
pub const STARTING_ELO: f64 = 1000.0;                   
const ELO_K: f64 = 32.0;                            
pub const LEADERBOARD_FILE: &str = "leaderboard.json";  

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
    let players = state.lock().unwrap().players.clone(); // copy everything out so we let go of the lock quickly
    format_leaderboard(&players)
}

// sorts + formats the LEADERBOARD reply. pub so the process server sends the exact same text
pub fn format_leaderboard(players: &HashMap<String, PlayerStats>) -> String{
    let mut rows: Vec<(String, PlayerStats)> = Vec::new();
    for (name, stats) in players.iter(){
        rows.push((name.clone(), stats.clone()));
    }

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

// Game task
// runs one whole game at 60 tps, DOES NOT WAIT FOR CLIENT
//on every  tick ( as SPEC STATES): take inputs -> apply them -> send FRAME then check if game over
async fn simulate_game(mut player_one: MatchRequest, mut player_two: MatchRequest, state: SharedState, config: AsyncServerConfig){
    // {server start time},{game number}, so  never repeats
    let game_id;
    {
        let mut state = state.lock().unwrap();
        state.game_count += 1;
        game_id = format!("{}-{}", state.start_time, state.game_count);
    }

    // GameEngine::new will reads json files from disk, which blocks
    let resources = config.resources.clone();
    let engine_setup = tokio::task::spawn_blocking(move || {
        return [GameEngine::new(&resources), GameEngine::new(&resources)];

    });
    let mut engines = engine_setup.await.unwrap();

    // never use this seed i think b/c we just use the config.json seed always?
    let seed: u64 = 0;
    let _ = player_one.tx_client.send(format!("GAME_START 0 {}", seed)); //throw away, unsused results
    let _ = player_two.tx_client.send(format!("GAME_START 1 {}", seed));

    //for trace file, every applied move gets added on
    let mut p1_trace = String::new();
    let mut p2_trace = String::new();

    // keep it in mem, only write at the end so as to not slow down game
    let mut tick_times: Vec<Instant> = Vec::new();

    // fires every TICK_MICROS
    let mut ticker = tokio::time::interval(Duration::from_micros(TICK_MICROS));
    let mut frame: usize = 0;

    // 0 = draw, 
    //1 = player one won, 
    // 2 = player two won - same as check_multiplayer_over)
    let mut winner: i8;

    loop{
        ticker.tick().await;
        // TIMESTAMP
        tick_times.push(Instant::now());

        // step 1: take whatever is in each input slot
        let (p1_move, p1_left) = take_input(&mut player_one.rx_inputs);
        let (p2_move, p2_left) = take_input(&mut player_two.rx_inputs);

        // disconnected = LOSE
        // both disconnected = DRAW
        if p1_left && p2_left{
            winner = 0;
            break;
        }
        if p1_left {
            winner = 2;
            break;
        }
        if p2_left{
            winner = 1;
            break;
        }

        // step 2: apply moves, in order!
        game_engine::advance_multiplayer_frame(&mut engines, &[Some(p1_move), Some(p2_move)], frame);
        p1_trace += &format!("{:?}", p1_move);
        p2_trace += &format!("{:?}", p2_move);

        // step 3; tell both players what actually got applied
        let frame_line = format!("FRAME {} {:?} {:?}", frame, p1_move, p2_move);
        let _ = player_one.tx_client.send(frame_line.clone());
        let _ = player_two.tx_client.send(frame_line);
        frame += 1;
        

        // step 4. check - did someone top out?
        winner = game_engine::check_multiplayer_over(&mut engines);
        if winner >= 0{
            break;
        }
        // ran out of time = draw
        if frame >= config.max_game_ticks{
            winner = 0;
            break;

        }
    }

    // give results to each player
    let p1_result;
    let p2_result;
    if winner == 1{
        p1_result = "WIN";
        p2_result = "LOSS";
    }
    else if winner == 2
    {

        p2_result = "WIN";
        p1_result = "LOSS";
    }
    else{
        p1_result = "DRAW";
        p2_result = "DRAW";
    }
    let _ = player_one.tx_client.send(format!("GAMEOVER {}", p1_result));
    let _ = player_two.tx_client.send(format!("GAMEOVER {}", p2_result));

    // update both elos, cna use ONE lock, then let both players queue again
    let copy_of_players;
    {
        let mut state = state.lock().unwrap();
        update_elo(&mut state.players, &player_one.username, &player_two.username, winner);
        state.busy_players.remove(&player_one.username);
        state.busy_players.remove(&player_two.username);
        copy_of_players = state.players.clone();
    } // lock released before we do .await below
    save_leaderboard(&copy_of_players, &game_id).await;

    //  line 1 is player one's moves, line 2 is player twos moves
    if let Some(dir) = &config.trace_dir
    {
        let path = format!("{}/{}.txt", dir, game_id);
        let contents = format!("{}\n{}\n", p1_trace, p2_trace);
        let _ = tokio::fs::write(path, contents).await;
    }

    // tick stats file
    if let Some(dir) = &config.tick_stats{
        let path = format!("{}/{}.txt", dir, game_id);
        let contents = tick_stats_text(&tick_times);
        let _ = tokio::fs::write(path, contents).await;
    }
}

// empties a player's input channel
// the FIRST input since the last tick is the one that counts we'll throw away the extras
fn take_input(rx_inputs: &mut UnboundedReceiver<Move>) -> (Move, bool){
    let mut action = Move::E;   
    let mut got_one = false;

    loop{
        match rx_inputs.try_recv(){
            Ok(new_move) => {
                if !got_one{
                    action = new_move;
                    got_one = true;
                }
                // else- slot already full, throw this one away
            }
            Err(TryRecvError::Empty) => {
                return (action, false);   //nothing left to read
            }
            Err(TryRecvError::Disconnected) => {
                return (action, true);    // their client_manager ended, they left
            }
        }
    }
}

// elo formula, basically straight from the spec
// score = 1 for a win, 0.5 is a draw, 0 a loss
pub fn update_elo(players: &mut HashMap<String, PlayerStats>, p1_name: &str, p2_name: &str, winner: i8){
    // have to copy the old stats first
    let p1_old = match players.get(p1_name){
        Some(stats) => stats.clone(),
        None => return,
    };
    let p2_old = match players.get(p2_name){
        Some(stats) => stats.clone(),
        None => return,
    };

    let p1_score;
    let p2_score;
    if winner == 1{ //p1 won
        p1_score = 1.0;
        p2_score = 0.0;
    }


    else if winner == 2 { // p2 won
        p1_score = 0.0;
        p2_score = 1.0;
    }
    else
    { // draw
        p1_score = 0.5;
        p2_score = 0.5;
    }

    let p1_expected = 1.0 / (1.0 +  f64::powf(10.0, ( p2_old.elo - p1_old.elo )/ 400.0) );
    let p2_expected = 1.0 / (1.0 +  f64::powf(10.0, ( p1_old.elo - p2_old.elo )/ 400.0) );

    // player one
    if let Some(stats) = players.get_mut(p1_name){
        stats.elo = p1_old.elo + ELO_K * (p1_score - p1_expected);
        if winner == 1{
            stats.wins += 1;
        }
        else if winner == 2{
            stats.losses += 1;
        }
        else{
            stats.draws += 1;
        }
    }

    // p2
    if let Some(stats) = players.get_mut(p2_name)
    {
        stats.elo = p2_old.elo + ELO_K * (p2_score - p2_expected);
        if winner == 2{
            stats.wins += 1;
        }
        else if winner == 1{
            stats.losses += 1;
        }
        else{
            stats.draws += 1;
        }
    }
}

// interval ik = tk - t(k-1)
// both in ms, one line per tick starts at k = 1
pub fn tick_stats_text(tick_times: &Vec<Instant>) -> String{
    let mut text = String::new();
    if tick_times.len() == 0
    {
        return text;
    }
    let first_tick = tick_times[0];
    for k in 1..tick_times.len()
    {
        let interval = tick_times[k].duration_since(tick_times[k - 1]).as_micros() as i64;
        let since_start = tick_times[k].duration_since(first_tick).as_micros() as i64;
        let should_be_at = (k as i64) * (TICK_MICROS as i64);
        let lateness = since_start - should_be_at;
        text += &format!("{} {} {}\n", k, interval, lateness);
    }
    text
}

// Leaderboard 
// reads the leaderboard back from disk
//we start with an empty leaderboard if the file is empty
async fn load_leaderboard() -> HashMap<String, PlayerStats>{
    let file_contents = match tokio::fs::read_to_string(LEADERBOARD_FILE).await{
        Ok(text) => text,
        Err(_) => return HashMap::new(),
    };
    match serde_json::from_str(&file_contents){
        Ok(players) => return players,
        Err(_) => return HashMap::new(),
    }
}

// write the leaderboard to a temp file, then renames it over the real one
// if we crash in the middle of writing can't leave a half written file, partial failure?
// temp_name keeps the temp files to prevent collides
async fn save_leaderboard(players: &HashMap<String, PlayerStats>, temp_name: &str) {
    let json = match serde_json::to_string(players){
        Ok(json) => json,
        Err(_) => return,
    };

    let temp_path = format!("{}.{}.tmp", LEADERBOARD_FILE, temp_name);
    if tokio::fs::write(&temp_path, json).await.is_ok()
    {
        let _ = tokio::fs::rename(&temp_path, LEADERBOARD_FILE).await;
    }
}