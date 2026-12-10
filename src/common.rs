// Types and helpers shared by the thread-based and process-based servers (and the client).
// Nothing in here depends on how the server achieves concurrency.
use std::io;
use std::io::{BufRead, BufReader, BufWriter, Error, ErrorKind, Write};
use std::net::TcpStream;

use crate::game_engine::Move;

// messages the server sends to a client over TCP
#[derive(Clone)]
pub enum ClientCmd{
    Gameover(String),
    Gamestarted(u8, [u8; 16]),
    Queueing,
    Frame(usize, Move, Move),
    Leaderboard(String),
    OK,
    Err
}

// messages a client sends to the server over TCP
pub enum NetworkCmd{
    Matchmake(String),
    Register(String),
    Input(Move),
    Leaderboard,
    Ignore
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PlayerStats{
    pub elo: f64,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
}

type Leaderboard = HashMap<String, PlayerStats>;

// loss = 0, win = 1, draw = 2
pub struct GameResult{
    pub p1_username: &str, 
    pub p2_username: &str,
    pub win: i8,
    pub ticks: usize
}

pub struct GameConnection<'a>{
    pub player_id: u8,
    pub seed: [u8; 16],
    pub connection: &'a mut BufReader<TcpStream>
}

pub fn format_seed(seed: [u8; 16]) -> String{
    u128::from_le_bytes(seed).to_string()
}

pub fn parse_seed(text: &str) -> io::Result<[u8; 16]>{
    let seed: u128 = text.parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    Ok(seed.to_le_bytes())
}

// reads a single line from the connection
pub fn read_line(connection: &mut BufReader<TcpStream>) -> io::Result<String>{
    let mut buf = String::new();
    let bytes = connection.read_line(&mut buf)?;

    if bytes == 0{
        return Err(Error::new(ErrorKind::UnexpectedEof, "Unexpectedly reached eof"));
    }

    return Ok(buf.trim_end().to_string());
}

// sends specified message over the connection
pub fn send_line(connection: &mut BufWriter<TcpStream>, message: &str) -> io::Result<()>{
    connection.write_all(format!("{message}\n").as_bytes())?;
    connection.flush();
    Ok(())
}

// reads TCP connection by a single line and returns the appropriate network command a server can recieve.
// if there is some malformed input the method returns an Ignore enum for the server to handle
pub fn parse_server_tcp(connection: &mut BufReader<TcpStream>) -> io::Result<NetworkCmd> {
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
