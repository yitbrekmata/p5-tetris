use p5_tetris::tetris_thread_server::Server; 
use std::io; 
use std::io::{Error, ErrorKind};
use std::net::{TcpStream, TcpListener};

pub fn main() -> io::Result<()>{
    let server = Server::main_server("127.0.0.1:8080")?; //change based on what we want to implement (like if we want to check process do Server::main_server_thread)
    Ok(())
}