use std::collections::VecDeque;
use std::net::{TcpListener, TcpStream};
use std::io;
use std::io::{BufReader, BufWriter};
use std::thread;
use std::sync::mpsc::{Receiver, SendError, Sender, channel};
use crate::game_engine::{self, GameEngine};
use std::time::{Instant, Duration};

use crate::game_engine::Move;
use crate::common::{ClientCmd, NetworkCmd, Leaderboard, GameResult, send_line, parse_server_tcp};

pub enum ServerCmd{
    Matchmake(MatchRequest), 
    Input(Move),
    Leaderboard(Sender<ClientCmd>),
    Ignore
}

pub struct ClientConnection{
    pub username: String,
    pub tx_client: Sender<ClientCmd>, 
    pub rx_client: Receiver<ServerCmd>
}

pub struct MatchRequest{
    pub username: String, 
    pub tx_client: Sender<ClientCmd>,
    pub rx_client: Receiver<ServerCmd>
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
    // each  client has a channel to send the main server requests to update the leaderboard 
    // and add a client to the queue for matchmaking. 
    pub fn main_server(server_addr: &str) -> io::Result<()> {
        let listener = TcpListener::bind(server_addr)?; 

        let (leaderboard_tx, leaderboard_rx) = channel(); 
        let (matchmaker_tx, matchmaker_rx) = channel(); 

        // thread::spawn(move ||{
        //     Self::leaderboard_manager(leaderboard_rx); 
        // });

        thread::spawn(move ||{
            Self::matchmaker_manager(matchmaker_rx); 
        });

        loop{
            let connection = listener.accept()?.0;

            let matchmaker_tx = matchmaker_tx.clone(); 
            let leaderboard_tx = leaderboard_tx.clone(); 
            thread::spawn(move ||{
                Self::client_manager(connection, matchmaker_tx, leaderboard_tx); 
            }); 
        }
    }

    // listens on rx for commands to update the state of the server (match make, leaderboard)
    pub fn leaderboard_manager(rx: Receiver<ServerCmd>) -> io::Result<()>{
        todo!()
    }

    // maintains connection between a single client. sends one-shot messages to matchmaker and leaderboard managers. 
    pub fn client_manager(reader_connection: TcpStream, tx_match: Sender<ServerCmd>, tx_leaderboard: Sender<ServerCmd>) -> io::Result<()>{
        // spawn thread to help with writing, also create channels 
        let writer_connection = reader_connection.try_clone()?; 
        let (tx_writer, rx_writer) = channel(); 

        thread::spawn(move ||{
            Self::client_writer(writer_connection, rx_writer);
        });

        let mut reader = BufReader::new(reader_connection); 
        let mut tx_game : Option<Sender<ServerCmd>> = None; 

        loop{
            let cmd = parse_server_tcp(&mut reader)?; 

            match cmd{
                NetworkCmd::Matchmake(username) => {
                    if let Some(game) = &tx_game {
                        if game.send(ServerCmd::Ignore).is_ok() {
                            continue;
                        }
                        
                        tx_game = None;
                    }

                    let (reader_tx, reader_rx) = channel();
                    let req = MatchRequest{username: username, tx_client: tx_writer.clone(), rx_client: reader_rx}; 
                    if tx_match.send(ServerCmd::Matchmake(req)).is_err() {
                        break Ok(());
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
                    tx_leaderboard.send(ServerCmd::Leaderboard(tx_writer.clone()));
                }
                NetworkCmd::Register(username) => {tx_writer.send(ClientCmd::OK);}
                NetworkCmd::Ignore => {}
            }

        }
    
    }

    pub fn client_writer(connection: TcpStream, rx: Receiver<ClientCmd>) {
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
                break;
            }
        }
    }

    // listens on rx for requests to matchmake. 
    pub fn matchmaker_manager(rx: Receiver<ServerCmd>) -> io::Result<()>{
        let mut waiting : Option<MatchRequest> = None; 

        while let Ok(cmd) = rx.recv(){
            match cmd{
                ServerCmd::Matchmake(request) => {
                    request.tx_client.send(ClientCmd::Queueing);
                    if let Some(waiting) = waiting.take(){
 
                        let p1 = ClientConnection{
                            username: waiting.username, 
                            tx_client: waiting.tx_client, 
                            rx_client: waiting.rx_client
                        }; 

                        let p2 = ClientConnection{
                            username: request.username, 
                            tx_client: request.tx_client,
                            rx_client: request.rx_client
                        };

                        p1.tx_client.send(ClientCmd::Gamestarted(0, 0));
                        p2.tx_client.send(ClientCmd::Gamestarted(0, 0));

                        thread::spawn(move ||{
                            Self::simulate_game(p1, p2); 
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

    // update_leaderboard 
    pub fn update_leaderboard(&self, result: GameResult){
        todo!()
    }

    // a single thread runs this
    pub fn simulate_game(player_one: ClientConnection, player_two: ClientConnection) -> io::Result<GameResult>{
        let mut frame: usize = 0; 
        let mut engines = [GameEngine::new(""), GameEngine::new("")]; 
        let tick_duration = Duration::from_secs_f64(1.0 / 60.0); 
        let mut next_tick = Instant::now(); 

        loop{
            let mut player_one_move = Move::E; 
            let mut player_two_move = Move::E; 
            
            if let Ok(cmd) = player_one.rx_client.try_recv(){
                if let ServerCmd::Input(action) = cmd{
                    player_one_move = action; 
                }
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
        let result = GameResult{
            win : game_engine::check_multiplayer_over(&mut engines), 
            ticks: frame
        }; 

        Ok(result)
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
fn update_elo(players: &mut HashMap<String, PlayerStats>, p1_name: &str, p2_name: &str, winner: i8){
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
fn tick_stats_text(tick_times: &Vec<Instant>) -> String{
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