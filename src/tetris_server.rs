use std::collections::VecDeque;
use std::io::{Error, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::io;
use std::io::{BufRead, Write, BufReader, BufWriter};
use std::thread;
use std::sync::mpsc::{channel, Receiver, Sender};
use crate::game_engine::{self, GameEngine};
use std::time::{Instant, Duration};

use crate::game_engine::Move;
use crate::tetris_client::Client;
pub struct Server{
    players : Vec<String>,
    match_queue: VecDeque<String>
}

pub enum ServerCmd{
    Matchmake(MatchRequest), 
    Input(Move),
    Leaderboard(Sender<ClientCmd>),
    Ignore
}

#[derive(Clone)]
pub enum ClientCmd{
    Gameover(String),
    Gamestarted(u8, u64), 
    Queueing,
    Frame(usize, Move, Move),
    Leaderboard(Leaderboard),
    OK,
    Err
}

pub enum NetworkCmd{
    Matchmake(String),
    Register(String), 
    Input(Move), 
    Leaderboard, 
    Ignore
}

#[derive(Debug, Clone)]
pub struct Leaderboard{
    pub leaderboard: Vec<String>
}

pub struct GameConnection<'a>{
    pub player_id: u8, 
    pub seed: u64,
    pub connection: &'a mut BufReader<TcpStream>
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

// method to run an actual game across network (will be spawned to run in a thread)

// loss = 0, win = 1, draw = 2
pub struct GameResult{
    pub win: i8, 
    pub ticks: usize
}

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
    pub fn main_server(server_addr: &str) -> io::Result<()>{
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
            player_one.tx_client.send(frame_desc.clone());
            player_two.tx_client.send(frame_desc.clone()); 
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

// sends specified message to the server
fn read_line(connection: &mut BufReader<TcpStream>) -> io::Result<String>{
    let mut buf = String::new(); 
    let bytes = connection.read_line(&mut buf)?; 

    if bytes == 0{
        return Err(Error::new(ErrorKind::UnexpectedEof, "Unexpectedly reached eof"));
    }

    return Ok(buf.trim_end().to_string());
}

fn send_line(connection: &mut BufWriter<TcpStream>, message: &str) -> io::Result<()>{
    connection.write_all(format!("{message}\n").as_bytes())?;
    connection.flush();
    Ok(())
}

// reads TCP connection by a single line and returns the appropriate network command a server can recieve. 
// if there is some malformed input the method returns an Ignore enum for the server to handle
fn parse_server_tcp(connection: &mut BufReader<TcpStream>) -> io::Result<NetworkCmd> {
    let line = read_line(connection)?;
    println!("{}", line);
    let mut tokens = line.split_whitespace();

    match tokens.next() {
        Some("INPUT") => {
            match tokens.next().and_then(|s| s.parse().ok()) {
                Some(action) => Ok(NetworkCmd::Input(action)),
                None => Ok(NetworkCmd::Ignore),
            }
        }

        Some("MATCHMAKE") => {
            match tokens.next() {
                Some(username) => {
                    Ok(NetworkCmd::Matchmake(username.to_string()))
                }
                None => Ok(NetworkCmd::Ignore),
            }
        }

        Some("LEADERBOARD") => Ok(NetworkCmd::Leaderboard),

        Some("REGISTER") => {
            match tokens.next(){
                Some(username) => {
                    Ok(NetworkCmd::Register(username.to_string()))
                }
                None => Ok(NetworkCmd::Ignore),
            }
        }

        _ => Ok(NetworkCmd::Ignore),
    }
}