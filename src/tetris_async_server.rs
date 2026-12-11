use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::game_engine::{self, GameEngine, Move};
use crate::server_common::{ClientCmd, NetworkCmd, Leaderboard, register, update_elo,
    leaderboard_text, parse_client_command, format_client_cmd, outcome_for,
    tick_stats_text, trace_text, serialize_leaderboard, deserialize_leaderboard, EloMatchmaker, save_queue_time};

// CONSTANTS (adjustable)
const TICK_MICROS: u64 = 16667;                     // one tick is 1/60 sec

#[derive(Clone)]
pub struct AsyncServerConfig{  //struct with everything from commandline
    pub silent: bool,
    pub leaderboard_file: PathBuf,
    pub port: u16,
    pub resources: String,
    pub trace_dir: Option<String>,
    pub tick_stats: Option<String>,
    pub max_game_ticks: usize,
}

pub struct ServerState{
    players: Leaderboard, // every bot
    leaderboard_dirty: bool,
    busy_players: HashSet<String>, // bots that are either playing or in a game
    active_games: HashSet<String>,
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
    Leave { username: String, tx_client: UnboundedSender<String> },
}

// main entry poiont
// load the leaderboard, starts the matchmaker, then accepts clients forever
pub async fn run_async_server(config: AsyncServerConfig) -> std::io::Result<()>{
    let start_time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    // get the old leaderboard back (empty if there isn't one yet)
    if let Some(parent) = config.leaderboard_file.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    let players = load_leaderboard(&config.leaderboard_file).await;
    let state: SharedState = Arc::new(Mutex::new(ServerState{
        players: players,
        leaderboard_dirty: false,
        busy_players: HashSet::new(),
        active_games: HashSet::new(),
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
    tokio::spawn(leaderboard_writer(state.clone(), config.leaderboard_file.clone()));
    let (tx_matchmaker, rx_matchmaker) = unbounded_channel();
    tokio::spawn(matchmaker_manager(rx_matchmaker, state.clone(), config.clone()));
    let listener = TcpListener::bind(("0.0.0.0", config.port)).await?;
    if !config.silent {
        println!("async server listening on port {}", config.port);
    }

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
    let mut writer_task = tokio::spawn(client_writer(write_half, rx_writer));

    let mut lines = BufReader::new(read_half).lines();
    let mut tx_game: Option<UnboundedSender<Move>> = None;  // where INPUTs go, Some once we matchmake
    let mut my_username: Option<String> = None;   // who matched as
    loop
    {
        let next = tokio::select! {
            next = lines.next_line() => next,
            _ = &mut writer_task => break,
        };
        let line = match next {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(_) => break,
        };
        match parse_client_command(&line){
            NetworkCmd::Register(username) => {
                let reply;
                {
                    let mut state = state.lock().unwrap();
                    reply = register(&mut state.players, &username);
                    if reply == "OK" {
                        state.leaderboard_dirty = true;
                    }
                }
                let _ = tx_writer.send(reply);
            }
            NetworkCmd::Leaderboard => {
                let players = state.lock().unwrap().players.clone();
                let _ = tx_writer.send(leaderboard_text(&players));
            }
            NetworkCmd::Matchmake(username) => {
                // The input receiver stays open while this connection is queued or playing.
                if tx_game.as_ref().is_some_and(|sender| !sender.is_closed())
                    || !try_mark_busy(&state, &username){
                    let _ = tx_writer.send("ERR".to_string());
                    continue;
                }
                let (tx_inputs, rx_inputs) = unbounded_channel();
                tx_game = Some(tx_inputs);
                my_username = Some(username.clone());
                let _ = tx_writer.send(format_client_cmd(ClientCmd::Queueing));
                let request = MatchRequest{
                    username,
                    tx_client: tx_writer.clone(),
                    rx_inputs,
                };
                if tx_matchmaker.send(MatchmakerMsg::Join(request)).is_err(){
                    state.lock().unwrap().busy_players.remove(my_username.as_ref().unwrap());
                    let _ = tx_writer.send("ERR".to_string());
                    tx_game = None;
                    my_username = None;
                }
            }
            NetworkCmd::Input(action) => {
                if let Some(sender) = &tx_game{
                    let _ = sender.send(action);
                }
            }
            NetworkCmd::Ignore => {
                let in_game = my_username.as_ref().map(|name| {
                    state.lock().unwrap().active_games.contains(name)
                }).unwrap_or(false);
                if !in_game {
                    let _ = tx_writer.send("ERR".to_string());
                }
            }
        }
    }

    // if we get here the client is gone
    // tx_game gets dropped when this function ends, which tells a running game we left
    // if we were still sitting in the queue, ask the matchmaker to take us out
    drop(tx_game);
    if let Some(username) = my_username{
        let _ = tx_matchmaker.send(MatchmakerMsg::Leave { username, tx_client: tx_writer });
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

// Matchmaker task holds the waiting players and pairs them up
// pairs bots by elo using the shared EloMatchmaker (see server_common.rs)
async fn matchmaker_manager(mut rx_matchmaker: UnboundedReceiver<MatchmakerMsg>, state: SharedState, config: AsyncServerConfig){
    let mut waiting: EloMatchmaker<MatchRequest> = EloMatchmaker::new();
    // elo windows widen over time, so re-check the queue regularly even if no messages arrive
    let mut retry = tokio::time::interval(Duration::from_millis(250));
    loop
    {
        tokio::select! {
            msg = rx_matchmaker.recv() => {
                let msg = match msg{
                    Some(msg) => msg,
                    None => break,
                };

                match msg {

                    MatchmakerMsg::Join(request) => {
                        // lock is dropped right away, never held across an await
                        let elo = state.lock().unwrap().players.get(&request.username).map(|stats| stats.elo).unwrap_or(1000.0);
                        let username = request.username.clone();
                        waiting.join(request, &username, elo);
                    }
                    MatchmakerMsg::Leave { username, tx_client } =>
                    {
                        // only matters if they're still waiting
                        // (if they're in a game, simulate_game notices on its own)
                        waiting.retain(|entry| {
                            let remove = entry.username == username
                                && entry.handle.tx_client.same_channel(&tx_client);
                            if remove {
                                state.lock().unwrap().busy_players.remove(&entry.username);
                            }
                            !remove
                        });
                    }
                }
            }
            _ = retry.tick() => {}
        }

        // Drop disconnected requests before they can become a match/forfeit.
        waiting.retain(|entry| {
            let connected = !entry.handle.rx_inputs.is_closed()
                && !entry.handle.tx_client.is_closed();
            if !connected {
                state.lock().unwrap().busy_players.remove(&entry.username);
            }
            connected
        });

        // start as many games as possible
        while let Some(pair) = waiting.next_match() {
            if let Some(dir) = &config.tick_stats {
                save_queue_time(dir, &pair);
            }
            tokio::spawn(simulate_game(pair.player_one.handle, pair.player_two.handle, state.clone(), config.clone() ) );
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

    // Load the configured resources off the async runtime because disk reads block.
    let resources = config.resources.clone();
    let engine_setup = tokio::task::spawn_blocking(move || {
        let game_config = crate::parser::fetch_game_config(&resources).expect("couldn't load resources");
        let seed = crate::server_common::config_seed(game_config.board.random_seed);
        let rng_seed = crate::server_common::expand_seed(seed);
        let engines = [GameEngine::new_with_seed(&resources, rng_seed), GameEngine::new_with_seed(&resources, rng_seed)];
        (engines, seed)

    });
    let (mut engines, seed) = engine_setup.await.unwrap();

    {
        let mut state = state.lock().unwrap();
        state.active_games.insert(player_one.username.clone());
        state.active_games.insert(player_two.username.clone());
    }

    let _ = player_one.tx_client.send(format_client_cmd(ClientCmd::Gamestarted(0, seed)));
    let _ = player_two.tx_client.send(format_client_cmd(ClientCmd::Gamestarted(1, seed)));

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
        let frame_line = format_client_cmd(ClientCmd::Frame(frame, p1_move, p2_move));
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

    let p1_result = outcome_for(winner, 0);
    let p2_result = outcome_for(winner, 1);

    // update both elos, cna use ONE lock, then let both players queue again
    {
        let mut state = state.lock().unwrap();
        update_elo(&mut state.players, &player_one.username, &player_two.username, winner);
        state.busy_players.remove(&player_one.username);
        state.busy_players.remove(&player_two.username);
        state.active_games.remove(&player_one.username);
        state.active_games.remove(&player_two.username);
        state.leaderboard_dirty = true;
        // Release the connection's matchmaking guard before sending GAMEOVER.
        player_one.rx_inputs.close();
        player_two.rx_inputs.close();
        let _ = player_one.tx_client.send(format_client_cmd(ClientCmd::Gameover(p1_result)));
        let _ = player_two.tx_client.send(format_client_cmd(ClientCmd::Gameover(p2_result)));
    } // lock released before we do .await below

    // Trace: wire seed, player zero's applied moves, player one's applied moves.
    if let Some(dir) = &config.trace_dir
    {
        let path = format!("{}/{}.txt", dir, game_id);
        let contents = trace_text(seed, &p1_trace, &p2_trace);
        let _ = tokio::fs::write(path, contents).await;
    }

    // tick stats file
    if let Some(dir) = &config.tick_stats{
        let path = format!("{}/{}.txt", dir, game_id);
        let contents = tick_stats_text(&tick_times, Duration::from_micros(TICK_MICROS));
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

// Leaderboard 
// reads the leaderboard back from disk
//we start with an empty leaderboard if the file is empty
async fn load_leaderboard(path: &Path) -> Leaderboard{
    let file_contents = match tokio::fs::read_to_string(path).await{
        Ok(text) => text,
        Err(_) => return HashMap::new(),
    };
    match deserialize_leaderboard(&file_contents){
        Ok(players) => return players,
        Err(_) => return HashMap::new(),
    }
}

// Only this task writes snapshots. Registrations and games update memory immediately.
async fn leaderboard_writer(state: SharedState, path: PathBuf) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let snapshot = {
            let mut state = state.lock().unwrap();
            if !state.leaderboard_dirty {
                continue;
            }
            let snapshot = state.players.clone();
            state.leaderboard_dirty = false;
            snapshot
        };
        // No state lock is held during file operations. New updates mark it dirty again.
        if let Err(error) = save_leaderboard(&snapshot, &path).await {
            state.lock().unwrap().leaderboard_dirty = true;
            eprintln!("could not save leaderboard; will retry: {error}");
        }
    }
}

async fn save_leaderboard(players: &Leaderboard, path: &Path) -> std::io::Result<()> {
    let json = serialize_leaderboard(players)?;
    let temp_path = path.with_extension("json.snapshot.tmp");
    tokio::fs::write(&temp_path, json).await?;
    tokio::fs::rename(&temp_path, path).await
}
