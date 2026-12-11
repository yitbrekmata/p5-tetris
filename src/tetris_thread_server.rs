use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind::UnexpectedEof;
use std::net::{TcpListener, TcpStream};
use std::io;
use std::io::{BufReader, BufWriter, Write};
use std::thread;
use std::sync::{Mutex, Arc};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel, sync_channel};
use crate::game_engine::{self, GameEngine};
use std::time::{Instant, Duration, SystemTime, UNIX_EPOCH};

use crate::game_engine::Move;
use crate::server_common::{ClientCmd, NetworkCmd, Leaderboard, send_line, parse_server_tcp,
    register, update_elo, leaderboard_text, format_client_cmd, outcome_for,
    tick_stats_text, trace_text, serialize_leaderboard, deserialize_leaderboard, EloMatchmaker, save_queue_time};

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct ThreadServerConfig{
    pub silent: bool,
    pub leaderboard_file: PathBuf,
    pub port: u16,
    pub resources: String,
    pub trace_dir: Option<String>,
    pub tick_stats: Option<String>,
    pub max_game_ticks: usize,
}

// Own the usernames so results can be sent to another thread.
pub struct GameResult{
    pub p1_username: String,
    pub p2_username: String,
    pub win: i8,
    pub ticks: usize,
}

pub enum ServerCmd{
    Matchmake(MatchRequest), 
    Input(Move),
    GetLeaderboard(Sender<ClientCmd>),
    UpdateLeaderboard(GameResult, Sender<io::Result<()>>),
    Register(String, Sender<ClientCmd>),
    IsRegistered(String, Sender<Option<f64>>), // replies with the bot's elo, or None if not registered
}

pub struct ClientConnection{
    pub username: String,
    pub tx_client: Sender<ClientCmd>, 
    pub rx_client: Receiver<ServerCmd>,
    pub client_state: Arc<Mutex<ClientState>>
}

pub enum ClientState{
    Connected, 
    Queued, 
    InGame,
    Disconnected
}

pub struct MatchRequest{
    pub username: String, 
    pub tx_client: Sender<ClientCmd>,
    pub rx_client: Receiver<ServerCmd>,
    pub client_state: Arc<Mutex<ClientState>>,
    pub tx_accepted: Sender<bool>,
}

pub struct Server{
    players : Vec<String>,
    match_queue: VecDeque<String>
}

// method to run an actual game across network (will be spawned to run in a thread)

// main thread listens for connections 
// connects then spins up a thread that handles connection with that client and listens for specific commands 

// matchmake results in that thread communicating with main thread via some mpsc channel that this player wants to be matched
// the main thread does the match making 
// then the main server spins up a new thread that facilitates the game between both clients 
// when that thread is done it uses some channel it updates the main server with the results so leaderborad is updated
// then the main server tells the client handlers via channel it is done and the results
impl Server{

    // listens for connections to the server and spins up threads to handle 
    // each client has a channel to send the main server requests to update the leaderboard 
    // and add a client to the queue for matchmaking. 
    pub fn main_server(config: ThreadServerConfig) -> io::Result<()> {
        let silent = config.silent;
        if config.max_game_ticks == 0{
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "max-game-ticks must be greater than zero"));
        }
        let leaderboard = load_leaderboard(&config.leaderboard_file)?;
        save_leaderboard(&leaderboard, &config.leaderboard_file, "startup")?;
        crate::parser::fetch_game_config(&config.resources)?;
        if let Some(dir) = &config.trace_dir{
            std::fs::create_dir_all(dir)?;
        }
        if let Some(dir) = &config.tick_stats{
            std::fs::create_dir_all(dir)?;
        }
        let listener = TcpListener::bind(("0.0.0.0", config.port))?;

        let (leaderboard_tx, leaderboard_rx) = channel(); 
        let (matchmaker_tx, matchmaker_rx) = channel(); 

        let leaderboard_tx_1 = leaderboard_tx.clone();
        let leaderboard_file = config.leaderboard_file.clone();
        thread::spawn(move ||{
            if let Err(error) = Self::leaderboard_manager(leaderboard_rx, leaderboard, leaderboard_file) {
                eprintln!("leaderboard manager stopped: {error}");
            }
        });

        thread::spawn(move ||{
            if let Err(error) = Self::matchmaker_manager(matchmaker_rx, leaderboard_tx_1, config){
                eprintln!("matchmaker stopped: {error}");
            }
        });

        loop{
            let reader_connection = listener.accept()?.0;
            let writer_connection = reader_connection.try_clone()?; 

            let matchmaker_tx = matchmaker_tx.clone(); 
            let leaderboard_tx = leaderboard_tx.clone(); 
            
            let client_state = Arc::new(Mutex::new(ClientState::Connected));

            // channel through which services write to the client's write thread
            let (tx_writer, rx_writer) = channel(); 
            
            let client_state_reader = client_state.clone(); 
            let client_state_writer = client_state.clone(); 

            thread::spawn(move ||{
                Self::client_reader(reader_connection, tx_writer, matchmaker_tx, leaderboard_tx, client_state_reader, silent);
            });
            
            thread::spawn(move ||{
                Self::client_writer(writer_connection, rx_writer, client_state_writer);
            });
        }
    }

    // listens on rx for commands to update the state of the server (match make, leaderboard)
    pub fn leaderboard_manager(rx: Receiver<ServerCmd>, mut leaderboard: Leaderboard, leaderboard_file: PathBuf) -> io::Result<()> {
        let save_interval = Duration::from_secs(10);
        let mut next_save = Instant::now() + save_interval;
        let mut dirty = false;

        loop {
            // Check the deadline even when commands keep arriving continuously.
            if Instant::now() >= next_save {
                if dirty {
                    match save_leaderboard(&leaderboard, &leaderboard_file, "snapshot") {
                        Ok(()) => dirty = false,
                        Err(error) => eprintln!("could not save leaderboard; will retry: {error}"),
                    }
                }
                next_save = Instant::now() + save_interval;
            }

            let cmd = match rx.recv_timeout(next_save.saturating_duration_since(Instant::now())) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    if dirty {
                        save_leaderboard(&leaderboard, &leaderboard_file, "snapshot")?;
                    }
                    return Ok(());
                }
            };
            match cmd {
                ServerCmd::GetLeaderboard(tx) => {
                    let text = leaderboard_text(&leaderboard);
                    let _ = tx.send(ClientCmd::Leaderboard(text));
                }

                ServerCmd::IsRegistered(username, tx) => {
                    let _ = tx.send(leaderboard.get(&username).map(|stats| stats.elo));
                }

                ServerCmd::UpdateLeaderboard(result, tx) => {
                    update_elo(
                        &mut leaderboard,
                        &result.p1_username,
                        &result.p2_username,
                        result.win,
                    );

                    dirty = true;
                    // Acknowledge the in-memory update; persistence is batched.
                    let _ = tx.send(Ok(()));
                }

                ServerCmd::Register(username, tx) => {
                    let response = register(&mut leaderboard, &username); 
                    
                    if response == "OK"{
                        dirty = true;
                        let _ = tx.send(ClientCmd::OK);
                    }
                    else if response == "ERR"{
                        let _ = tx.send(ClientCmd::Err);
                    }
                }

                _ => {}
            }
        }

    }

    // maintains connection between a single client. sends one-shot messages to matchmaker and leaderboard managers. 
    pub fn client_reader(reader_connection: TcpStream, tx_writer: Sender<ClientCmd>, tx_match: Sender<ServerCmd>, tx_leaderboard: Sender<ServerCmd>, client_state: Arc<Mutex<ClientState>>, silent: bool) -> io::Result<()>{
        
        let mut reader = BufReader::new(reader_connection); 
        let mut tx_game : Option<SyncSender<ServerCmd>> = None; 

        loop{
            let cmd = parse_server_tcp(&mut reader, silent);

            let cmd = match cmd{
                Ok(cmd) => cmd, 
                Err(other) => {
                    *client_state.lock().unwrap() = ClientState::Disconnected; 
                    return Err(other); 
                }
            }; 

            match cmd{
                NetworkCmd::Matchmake(username) => {
                    let (reader_tx, reader_rx) = sync_channel(1);
                    let (accepted_tx, accepted_rx) = channel();
                    let req = MatchRequest{username: username, tx_client: tx_writer.clone(), rx_client: reader_rx, client_state: client_state.clone(), tx_accepted: accepted_tx};
                    if tx_match.send(ServerCmd::Matchmake(req)).is_err() {
                        break;
                    }
                    if accepted_rx.recv().unwrap_or(false){
                        tx_game = Some(reader_tx);
                    }
                }
                NetworkCmd::Input(action) => {
                    if let Some(sender) = &mut tx_game{
                        let server_cmd = ServerCmd::Input(action);
                        match sender.try_send(server_cmd){
                            Ok(_) => {}
                            Err(TrySendError::Full(_)) => {}, 
                            Err(TrySendError::Disconnected(_)) => {
                                tx_game = None; 
                            }
                        } 
                    }
                }
                NetworkCmd::Leaderboard => {
                    tx_leaderboard.send(ServerCmd::GetLeaderboard(tx_writer.clone()));
                }
                NetworkCmd::Register(username) => {
                    tx_leaderboard.send(ServerCmd::Register(username, tx_writer.clone()));
                }
                NetworkCmd::Ignore => {
                    if !matches!(&*client_state.lock().unwrap(), ClientState::InGame) {
                        let _ = tx_writer.send(ClientCmd::Err);
                    }
                }
            }

        }

        Ok(())
    }

    pub fn client_writer(connection: TcpStream, rx: Receiver<ClientCmd>, shared_state: Arc<Mutex<ClientState>>) {
        let mut writer = BufWriter::new(connection);

        for cmd in rx {
            let line = format_client_cmd(cmd);
            if send_line(&mut writer, &line).is_err() {
                *shared_state.lock().unwrap() = ClientState::Disconnected; 
                break;
            }
        }
    }

    // listens on rx for requests to matchmake. 
    pub fn matchmaker_manager(rx: Receiver<ServerCmd>, leaderboard_tx: Sender<ServerCmd>, config: ThreadServerConfig) -> io::Result<()>{
        let mut clients: HashMap<String, Arc<Mutex<ClientState>>> = HashMap::new();
        let mut waiting: EloMatchmaker<MatchRequest> = EloMatchmaker::new();
        let start_time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_nanos();
        let mut game_count = 0;

        loop{
            // take anyone who disconnected while queued out of the queue
            // (the sweep below then removes them from clients)
            for (username, state) in &clients{
                if matches!(&*state.lock().unwrap(), ClientState::Disconnected){
                    waiting.leave(username);
                }
            }

            let mut inactive = Vec::new();
            for (username, state) in &clients{
                match &*state.lock().unwrap(){
                    ClientState::Connected | ClientState::Disconnected => {
                        inactive.push(username.clone());
                    }
                    _ => {}
                }
            }
            for username in inactive{
                clients.remove(&username);
            }

            // on a timeout we still fall through to the pairing below, since elo windows widen over time
            let cmd = match rx.recv_timeout(Duration::new(1, 0)) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };

            match cmd{
                Some(ServerCmd::Matchmake(request)) => {
                    let (registered_tx, registered_rx) = channel();
                    if leaderboard_tx.send(ServerCmd::IsRegistered(request.username.clone(), registered_tx)).is_err(){
                        break;
                    }
                    let elo = match registered_rx.recv().unwrap_or(None){
                        Some(elo) => elo,
                        None => {
                            let _ = request.tx_client.send(ClientCmd::Err);
                            let _ = request.tx_accepted.send(false);
                            continue;
                        }
                    };

                    if let Some(state) = clients.get(&request.username){
                        match &*state.lock().unwrap(){
                            ClientState::Queued | ClientState::InGame => {
                                let _ = request.tx_client.send(ClientCmd::Err);
                                let _ = request.tx_accepted.send(false);
                                continue;
                            }
                            _ => {}
                        }
                    }

                    {
                        let mut state = request.client_state.lock().unwrap();
                        match &*state{
                            ClientState::Connected => *state = ClientState::Queued,
                            _ => {
                                let _ = request.tx_client.send(ClientCmd::Err);
                                let _ = request.tx_accepted.send(false);
                                continue;
                            }
                        }
                    }

                    clients.insert(request.username.clone(), request.client_state.clone());
                    let _ = request.tx_client.send(ClientCmd::Queueing);
                    let _ = request.tx_accepted.send(true);
                    let username = request.username.clone();
                    waiting.join(request, &username, elo);
                }
                _ => {}
            }

            // start every game the elo matchmaker can make right now
            while let Some(pair) = waiting.next_match(){
                if let Some(dir) = &config.tick_stats {
                    save_queue_time(dir, &pair);
                }
                let (first_elo, second_elo) = (pair.player_one.elo, pair.player_two.elo);
                let first = pair.player_one.handle;
                let second = pair.player_two.handle;
                let first_left;
                let second_left;

                {
                    let mut first_state = first.client_state.lock().unwrap();
                    let mut second_state = second.client_state.lock().unwrap();
                    first_left = matches!(&*first_state, ClientState::Disconnected);
                    second_left = matches!(&*second_state, ClientState::Disconnected);
                    if !first_left && !second_left{
                        *first_state = ClientState::InGame;
                        *second_state = ClientState::InGame;
                    }
                }

                // someone left right before the game started: put whoever is still here back in the queue
                if first_left || second_left{
                    if second_left{
                        clients.remove(&second.username);
                    }
                    else{
                        let username = second.username.clone();
                        waiting.join(second, &username, second_elo);
                    }
                    if first_left{
                        clients.remove(&first.username);
                    }
                    else{
                        let username = first.username.clone();
                        waiting.join(first, &username, first_elo);
                    }
                    continue;
                }

                let p1 = ClientConnection{
                    username: first.username,
                    tx_client: first.tx_client,
                    rx_client: first.rx_client,
                    client_state: first.client_state,
                };
                let p2 = ClientConnection{
                    username: second.username,
                    tx_client: second.tx_client,
                    rx_client: second.rx_client,
                    client_state: second.client_state,
                };

                let leaderboard_tx = leaderboard_tx.clone();
                let config = config.clone();
                game_count += 1;
                let game_id = format!("{}-{}", start_time, game_count);
                thread::spawn(move ||{
                    if let Err(error) = Self::simulate_game(p1, p2, leaderboard_tx, config, game_id){
                        eprintln!("game failed: {error}");
                    }
                });
            }
        }

        Ok(())
    }

    // a single thread runs this
    pub fn simulate_game(player_one: ClientConnection, player_two: ClientConnection, leaderboard_tx: Sender<ServerCmd>, config: ThreadServerConfig, game_id: String) -> io::Result<()>{
        let mut frame: usize = 0; 
        let game_config = crate::parser::fetch_game_config(&config.resources)?;
        let seed = crate::server_common::config_seed(game_config.board.random_seed);
        let rng_seed = crate::server_common::expand_seed(seed);
        let mut engines = [
            GameEngine::new_with_seed(&config.resources, rng_seed),
            GameEngine::new_with_seed(&config.resources, rng_seed),
        ];
        let mut player_one_trace = String::new();
        let mut player_two_trace = String::new();
        let _ = player_one.tx_client.send(ClientCmd::Gamestarted(0, seed));
        let _ = player_two.tx_client.send(ClientCmd::Gamestarted(1, seed));
        let tick_duration = Duration::from_secs_f64(1.0 / 60.0); 
        let mut next_tick = Instant::now(); 
        let mut tick_times = Vec::new();

        let mut result = None; 

        loop{
            let tick_time = Instant::now();
            let mut player_one_move = Move::E; 
            let mut player_two_move = Move::E; 
            
            if matches!(&*player_one.client_state.lock().unwrap(), ClientState::Disconnected){
                result = Some(GameResult{
                    p1_username: player_one.username.clone(),
                    p2_username: player_two.username.clone(),
                    win: 2, 
                    ticks: frame
                });

                break; 
            }

            
            if let Ok(cmd) = player_one.rx_client.try_recv(){
                if let ServerCmd::Input(action) = cmd{
                    player_one_move = action; 
                }
            }

            if matches!(&*player_two.client_state.lock().unwrap(), ClientState::Disconnected){
                result = Some(GameResult { 
                    p1_username: player_one.username.clone(),
                    p2_username: player_two.username.clone(),
                    win: 1, 
                    ticks: frame 
                });
                break;
            }

            if let Ok(cmd) = player_two.rx_client.try_recv() {
                if let ServerCmd::Input(action) = cmd{
                    player_two_move = action; 
                }
            }

            if config.tick_stats.is_some(){
                tick_times.push(tick_time);
            }
            game_engine::advance_multiplayer_frame(&mut engines, &[Some(player_one_move), Some(player_two_move)], frame);
            if config.trace_dir.is_some(){
                player_one_trace += &format!("{:?}", player_one_move);
                player_two_trace += &format!("{:?}", player_two_move);
            }

            let frame_desc = ClientCmd::Frame(frame, player_one_move, player_two_move); 
            let res_player1_client = player_one.tx_client.send(frame_desc.clone());
            let res_player2_client = player_two.tx_client.send(frame_desc.clone()); 

            if res_player1_client.is_err() || res_player2_client.is_err() {
                // do something for debugging
            }

            frame += 1; 
            if game_engine::check_multiplayer_over(&mut engines) >= 0{
                break; 
            }
            if frame >= config.max_game_ticks{
                result = Some(GameResult{
                    p1_username: player_one.username.clone(),
                    p2_username: player_two.username.clone(),
                    win: 0,
                    ticks: frame,
                });
                break;
            }
            next_tick += tick_duration; 
            thread::sleep(next_tick.saturating_duration_since(Instant::now()));
        }

        // send game over
        if result.is_none(){
            result = Some(GameResult{
                p1_username: player_one.username.clone(),
                p2_username: player_two.username.clone(),
                win : game_engine::check_multiplayer_over(&mut engines), 
                ticks: frame
            }); 
        }

        let result = result.unwrap(); 

        let player_one_msg = outcome_for(result.win, 0);
        let player_two_msg = outcome_for(result.win, 1);

        // Wait for the in-memory leaderboard update, not the periodic disk save.
        let (ack_tx, ack_rx) = channel();
        if leaderboard_tx.send(ServerCmd::UpdateLeaderboard(result, ack_tx)).is_err(){
            eprintln!("leaderboard manager disconnected");
        }
        else{
            match ack_rx.recv(){
                Ok(Ok(())) => {}
                Ok(Err(error)) => eprintln!("could not update leaderboard: {error}"),
                Err(error) => eprintln!("leaderboard acknowledgement failed: {error}"),
            }
        }

        if let Some(dir) = &config.trace_dir{
            if let Err(error) = write_trace(dir, &game_id, seed, &player_one_trace, &player_two_trace){
                eprintln!("could not save game trace: {error}");
            }
        }
        if let Some(dir) = &config.tick_stats{
            if let Err(error) = write_tick_stats(dir, &game_id, &tick_times, tick_duration){
                eprintln!("could not save tick stats: {error}");
            }
        }

        {
            let mut state = player_one.client_state.lock().unwrap();
            if !matches!(&*state, ClientState::Disconnected){
                *state = ClientState::Connected;
            }
            let _ = player_one.tx_client.send(ClientCmd::Gameover(player_one_msg));
        }
        {
            let mut state = player_two.client_state.lock().unwrap();
            if !matches!(&*state, ClientState::Disconnected){
                *state = ClientState::Connected;
            }
            let _ = player_two.tx_client.send(ClientCmd::Gameover(player_two_msg));
        }

        Ok(())
    } 
}

fn load_leaderboard(path: &Path) -> io::Result<Leaderboard> {
    let file_contents = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(error),
    };

    deserialize_leaderboard(&file_contents)
}

fn write_trace(dir: &str, game_id: &str, seed: u64, player_one: &str, player_two: &str) -> io::Result<()>{
    let path = std::path::Path::new(dir).join(format!("{}.txt", game_id));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(trace_text(seed, player_one, player_two).as_bytes())
}

fn write_tick_stats(dir: &str, game_id: &str, tick_times: &[Instant], tick_duration: Duration) -> io::Result<()>{
    let text = tick_stats_text(tick_times, tick_duration);

    let path = std::path::Path::new(dir).join(format!("{}.txt", game_id));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(text.as_bytes())
}

fn save_leaderboard(players: &Leaderboard, path: &Path, temp_name: &str) -> io::Result<()> {
    let json = serialize_leaderboard(players)?;

    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty(){
            std::fs::create_dir_all(parent)?;
        }
    }

    let temp_path = path.with_extension(format!("json.{}.tmp", temp_name));

    std::fs::write(&temp_path, json)?;
    std::fs::rename(&temp_path, path)
}
