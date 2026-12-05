use p5_tetris::bot::{MultiTreeSearchBot, MultiPlayerBot};
use p5_tetris::tetris_client::{Client};
use p5_tetris::tetris_server::GameConnection;
use std::io; 
use std::io::{Error, ErrorKind};
use std::net::TcpStream;
use std::path::Path;

pub fn main() -> io::Result<()>{
    let bot = MultiTreeSearchBot::new(Path::new(""));
    let mut client = Client::register("127.0.0.1:8080", "yitbrek-bot")?; 
    let connection = client.matchmake()?; 
    connection.play(bot)?;

    Ok(())
}