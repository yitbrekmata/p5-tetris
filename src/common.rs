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
    Gamestarted(u8, u64),
    Queueing,
    Frame(usize, Move, Move),
    Leaderboard(Leaderboard),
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

#[derive(Debug, Clone)]
pub struct Leaderboard{
    pub leaderboard: Vec<String>
}

// loss = 0, win = 1, draw = 2
pub struct GameResult{
    pub win: i8,
    pub ticks: usize
}

pub struct GameConnection<'a>{
    pub player_id: u8,
    pub seed: u64,
    pub connection: &'a mut BufReader<TcpStream>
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
