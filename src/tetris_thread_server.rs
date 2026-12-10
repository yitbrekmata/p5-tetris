use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind::UnexpectedEof;
use std::net::{TcpListener, TcpStream};
use std::io;
use std::io::{BufReader, BufWriter};
use std::thread;
use std::sync::{Mutex, Arc};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SendError, Sender, channel};
use crate::game_engine::{self, GameEngine};
use std::time::{Instant, Duration};

use crate::game_engine::Move;
use crate::common::{ClientCmd, NetworkCmd, PlayerStats, send_line, parse_server_tcp};

const LEADERBOARD_FILE: &str = "thread/leaderboard.json";
const STARTING_ELO: f64 = 1000.0;
const ELO_K: f64 = 32.0;

type Leaderboard = HashMap<String, PlayerStats>;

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
    UpdateLeaderboard(GameResult, Sender<u8>),
    Register(String, Sender<ClientCmd>),
    Ignore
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
    InGame(Sender<ServerCmd>),
    Disconnected
}

pub struct MatchRequest{
    pub username: String, 
    pub tx_client: Sender<ClientCmd>,
    pub rx_client: Receiver<ServerCmd>,
    pub client_state: Arc<Mutex<ClientState>>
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
    pub fn main_server(server_addr: &str) -> io::Result<()> {
        let listener = TcpListener::bind(server_addr)?; 

        let (leaderboard_tx, leaderboard_rx) = channel(); 
        let (matchmaker_tx, matchmaker_rx) = channel(); 

        let leaderboard_tx_1 = leaderboard_tx.clone();
        thread::spawn(move ||{
            Self::leaderboard_manager(leaderboard_rx); 
        });

        thread::spawn(move ||{
            Self::matchmaker_manager(matchmaker_rx, leaderboard_tx_1); 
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
                Self::client_reader(reader_connection, tx_writer, matchmaker_tx, leaderboard_tx, client_state_reader); 
            });
            
            thread::spawn(move ||{
                Self::client_writer(writer_connection, rx_writer, client_state_writer);
            });
        }
    }

    // listens on rx for commands to update the state of the server (match make, leaderboard)
    pub fn leaderboard_manager(rx: Receiver<ServerCmd>) -> io::Result<()> {
        let mut leaderboard = load_leaderboard();

        while let Ok(cmd) = rx.recv() {
            match cmd {
                ServerCmd::GetLeaderboard(tx) => {
                    let text = leaderboard_text(&leaderboard);
                    let _ = tx.send(ClientCmd::Leaderboard(text));
                }

                ServerCmd::UpdateLeaderboard(result, tx) => {
                    update_elo(
                        &mut leaderboard,
                        &result.p1_username,
                        &result.p2_username,
                        result.win,
                    );

                    save_leaderboard(&leaderboard, "");

                    let _ = tx.send(1);
                }

                ServerCmd::Register(username, tx) => {
                    let mut leaderboard = load_leaderboard(); 
                    let response = register(&mut leaderboard, &username); 
                    save_leaderboard(&leaderboard, "tmp");
                    
                    if response == "OK"{
                        tx.send(ClientCmd::OK); 
                    }
                    else if response == "ERR"{
                        tx.send(ClientCmd::Err);
                    }
                }

                _ => {}
            }
        }

        Ok(())
    }

    // maintains connection between a single client. sends one-shot messages to matchmaker and leaderboard managers. 
    pub fn client_reader(reader_connection: TcpStream, tx_writer: Sender<ClientCmd>, tx_match: Sender<ServerCmd>, tx_leaderboard: Sender<ServerCmd>, client_state: Arc<Mutex<ClientState>>) -> io::Result<()>{
        
        let mut reader = BufReader::new(reader_connection); 
        let mut tx_game : Option<Sender<ServerCmd>> = None; 

        loop{
            let cmd = parse_server_tcp(&mut reader);

            let cmd = match cmd{
                Ok(cmd) => cmd, 
                Err(other) => {
                    *client_state.lock().unwrap() = ClientState::Disconnected; 
                    return Err(other); 
                }
            }; 

            match cmd{
                NetworkCmd::Matchmake(username) => {
                    if let Some(game) = &tx_game {
                        if game.send(ServerCmd::Ignore).is_ok() {
                            continue;
                        }
                        
                        tx_game = None;
                    }

                    let (reader_tx, reader_rx) = channel();
                    let req = MatchRequest{username: username, tx_client: tx_writer.clone(), rx_client: reader_rx, client_state: client_state.clone()}; 
                    if tx_match.send(ServerCmd::Matchmake(req)).is_err() {
                        break;
                    }
                    tx_game = Some(reader_tx);
                }
                NetworkCmd::Input(action) => {
                    if let Some(sender) = &tx_game{
                        let server_cmd = ServerCmd::Input(action); 
                        sender.send(server_cmd); 
                    }
                }
                NetworkCmd::Leaderboard => {
                    tx_leaderboard.send(ServerCmd::GetLeaderboard(tx_writer.clone()));
                }
                NetworkCmd::Register(username) => {
                    tx_leaderboard.send(ServerCmd::Register(username, tx_writer.clone()));
                    tx_writer.send(ClientCmd::OK);
                }
                NetworkCmd::Ignore => {}
            }

        }

        Ok(())
    }

    pub fn client_writer(connection: TcpStream, rx: Receiver<ClientCmd>, shared_state: Arc<Mutex<ClientState>>) {
        let mut writer = BufWriter::new(connection);

        for cmd in rx {
            let line = match cmd {
                ClientCmd::Gameover(result) => format!("GAMEOVER {}", result),
                ClientCmd::Gamestarted(frame, seed) => format!("GAME_STARTED {} {}", frame, seed),
                ClientCmd::Frame(frame, p1, p2) => format!("FRAME {} {:?} {:?}", frame, p1, p2),
                ClientCmd::Queueing => "QUEUEING".to_string(),
                ClientCmd::Err => "ERR".to_string(),
                ClientCmd::OK => "OK".to_string(),
                ClientCmd::Leaderboard(board) => format!("LEADERBOARD {:?}", board),
            };
            if send_line(&mut writer, &line).is_err() {
                *shared_state.lock().unwrap() = ClientState::Disconnected; 
                break;
            }
        }
    }

    // listens on rx for requests to matchmake. 
    pub fn matchmaker_manager(rx: Receiver<ServerCmd>, leaderboard_tx: Sender<ServerCmd>) -> io::Result<()>{
        let mut waiting : Option<MatchRequest> = None; 

        // Wait until it receives a match request and timeout after a second to 
        // check queue only holds clients still connected... 
        loop{
            let cmd = match rx.recv_timeout(Duration::new(1, 0)) {
                Ok(cmd) => cmd, 
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(waiting_player) = &waiting{
                        if matches!(&*waiting_player.client_state.lock().unwrap(), ClientState::Disconnected){
                            waiting = None; 
                        }
                    }
                    continue; 
                },
                Err(RecvTimeoutError::Disconnected) => {
                    continue;
                }
            };

            match cmd{
                ServerCmd::Matchmake(request) => {
                    request.tx_client.send(ClientCmd::Queueing);
                    if let Some(waiting) = waiting.take(){
 
                        let p1 = ClientConnection{
                            username: waiting.username, 
                            tx_client: waiting.tx_client, 
                            rx_client: waiting.rx_client,
                            client_state: waiting.client_state.clone()
                        }; 

                        let p2 = ClientConnection{
                            username: request.username, 
                            tx_client: request.tx_client,
                            rx_client: request.rx_client,
                            client_state: request.client_state.clone()
                        };

                        p1.tx_client.send(ClientCmd::Gamestarted(0, 0));
                        p2.tx_client.send(ClientCmd::Gamestarted(0, 0));

                        let leaderboard_tx = leaderboard_tx.clone(); 
                        thread::spawn(move ||{
                            let result = Self::simulate_game(p1, p2, leaderboard_tx); 
                        });
                    }
                    else{
                        waiting = Some(request);
                        continue; 
                    }
                    
                }
                _ => {}
        }
    }

        Ok(())
    }

    // a single thread runs this
    pub fn simulate_game(player_one: ClientConnection, player_two: ClientConnection, leaderboard_tx: Sender<ServerCmd>) -> io::Result<()>{
        let mut frame: usize = 0; 
        let mut engines = [GameEngine::new(""), GameEngine::new("")]; 
        let tick_duration = Duration::from_secs_f64(1.0 / 60.0); 
        let mut next_tick = Instant::now(); 

        let mut result = None; 

        loop{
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

            game_engine::advance_multiplayer_frame(&mut engines, &[Some(player_one_move), Some(player_two_move)], frame);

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

        let mut player_one_msg = "WIN"; 
        let mut player_two_msg = "LOSE"; 

        if result.win == 2{
            player_two_msg = "WIN";
            player_one_msg = "LOSE"; 
        }
        if result.win == 0{
            player_one_msg = "DRAW"; 
            player_two_msg = "DRAW"; 
        }

        // Send to leaderboard, recieve ack 
        let (ack_tx, ack_rx) = channel(); 
        leaderboard_tx.send(ServerCmd::UpdateLeaderboard(result, ack_tx));
        ack_rx.recv();

        player_one.tx_client.send(ClientCmd::Gameover(player_one_msg.to_string()));
        player_two.tx_client.send(ClientCmd::Gameover(player_two_msg.to_string()));

        Ok(())
    } 
}

fn load_leaderboard() -> Leaderboard {
    let file_contents = match std::fs::read_to_string(LEADERBOARD_FILE) {
        Ok(text) => text,
        Err(_) => return HashMap::new(),
    };

    match serde_json::from_str(&file_contents) {
        Ok(players) => return players,
        Err(_) => return HashMap::new(),
    }
}

fn leaderboard_text(players: &Leaderboard) -> String{
    let mut rows: Vec<(String, PlayerStats)> = Vec::new(); // copy everything out so we let go of the lock quickly
    {
        for (name, stats) in players.iter(){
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

fn save_leaderboard(players: &Leaderboard, temp_name: &str) {
    let json = match serde_json::to_string(players) {
        Ok(json) => json,
        Err(_) => return,
    };

    let temp_path = format!("{}.{}.tmp", LEADERBOARD_FILE, temp_name);

    if std::fs::write(&temp_path, json).is_ok() {
        let _ = std::fs::rename(&temp_path, LEADERBOARD_FILE);
    }
}

fn update_elo(players: &mut Leaderboard, p1_name: &str, p2_name: &str, winner: i8){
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


fn register(state: &mut Leaderboard, username: &str) -> String{
    if username.len() == 0 || username.len() > 32 || !username.is_ascii(){ // check for legnth, ascii chars
        return "ERR".to_string();
    }
    if state.contains_key(username){ 
        return "ERR".to_string();
    }
    let new_player = PlayerStats{ elo: STARTING_ELO, wins: 0, losses: 0, draws: 0 }; // defualt vals for stats
    state.insert(username.to_string(), new_player);
    return "OK".to_string();
}
