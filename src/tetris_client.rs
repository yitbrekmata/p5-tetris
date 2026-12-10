use crate::server_common::{GameConnection, parse_seed};
use crate::bot::{MultiPlayerBot};
use std::io;
use std::io::{BufRead, BufReader, Read, Write};
use std::io::{Error, ErrorKind};
use std::net::TcpStream;

// Connection to server
pub struct Client {
    username: String,
    connection: BufReader<TcpStream>,
}

impl Client {
  // Some connection logic here
  fn read_line(&mut self) -> io::Result<String>{
    let mut buf = String::new(); 
    let bytes = self.connection.read_line(&mut buf)?; 

    if bytes == 0{
        return Err(Error::new(ErrorKind::UnexpectedEof, "Unexpectedly reached eof"));
    }

    return Ok(buf.trim_end().to_string());
  }

  fn send_line(&mut self, message: &str) -> io::Result<()>{
    self.connection.get_mut().write_all(format!("{message}\n").as_bytes())?;
    Ok(())
  }

  pub fn connect(server_addr: &str, username: &str) -> io::Result<Self>{
    let connection = TcpStream::connect(server_addr)?;
    Ok(Client{username: String::from(username), connection: BufReader::new(connection)})
  }

  pub fn register(server_addr: &str, username: &str) -> io::Result<Self>{
    let mut client = Self::connect(server_addr, username)?;

    client.send_line(&format!("REGISTER {}", username))?;
    let msg = client.read_line()?;

    if msg == "OK"{
        return Ok(client);
    }
    else if msg == "ERR"{
        return Err(Error::new(ErrorKind::AlreadyExists, "Username already exists"));
    }

    Err(Error::new(ErrorKind::InvalidData, "Server protocol violation"))
  }

  pub fn matchmake(&mut self) -> io::Result<GameConnection>{
    self.send_line(&format!("MATCHMAKE {}", self.username))?; 

    let mut line = self.read_line()?;
    let mut message = line.split_whitespace();

    loop{
        match message.next(){
            Some("GAME_START") => {
                let player_id  = message.next().unwrap().parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?; 
                let seed_text = message.next().ok_or_else(|| Error::new(ErrorKind::InvalidData, "Missing seed"))?;
                let seed = parse_seed(seed_text)?;

                return Ok(
                    GameConnection { player_id: player_id, seed: seed, connection: &mut self.connection}
                )
            }
            Some("QUEUING") => {
                line = self.read_line()?; 
                message = line.split_whitespace();
            }
            _ => return Err(Error::new(ErrorKind::InvalidData, "Unexpected server protocol misalignment"))
        }
    } 
  }

  pub fn leaderboard(&mut self) -> io::Result<String>{
    // make writes more tolerant to network errors by checking # bytes written
    self.send_line("LEADERBOARD")?;

    let msg = self.read_line()?; 

    let mut fields = msg.split_whitespace();
    if fields.next() != Some("LEADERBOARD"){
        return Err(Error::new(ErrorKind::InvalidData, "Invalid leaderboard response"));
    }
    let num_bots: usize = fields.next().unwrap_or("").parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?;

    let mut leaderboard = msg;
    for _ in 0..num_bots{
        let record = self.read_line()?; 
        leaderboard += "\n";
        leaderboard += &record;
    }

    Ok(leaderboard)
  }
}

impl<'a> GameConnection<'a> {
  pub fn play<B: MultiPlayerBot>(mut self, mut bot: B) -> io::Result<()>{
    bot.start_game(self.player_id, self.seed);
    let next_move = bot.get_move();
    self.send_line(&format!("INPUT {:?}", next_move))?;
    // let mut result = GameResult{ticks: 0, win: -1};

    loop{
        let line = self.read_line()?;
        println!("{}", line);
        let mut tokens = line.split_whitespace(); 


        match tokens.next(){
            Some("FRAME") => {
                let frame_number: usize = tokens.next().unwrap().parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?; 
                let p1_move = tokens.next().unwrap().parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?; 
                let p2_move  = tokens.next().unwrap().parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
                //result.ticks += 1; 
                // read frame info
                // pass to bot with update_with() 
                bot.update_with(&[p1_move, p2_move]);
                
                // get next move from bot
                // send move to server
                let next_move = bot.get_move(); 
                self.send_line(&format!("INPUT {:?}", next_move))?;
            }
            Some("GAMEOVER") => {
                // change result to win/lose 
                let outcome: String = tokens.next().unwrap().parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?; 
                // match &outcome[..]{
                //     "LOSS" => result.win = 0,
                //     "WIN" => result.win = 1, 
                //     "DRAW" => result.win = 2,
                //     _ => result.win = -1
                // }; 
                break; 
            }
            _ => return Err(Error::new(ErrorKind::InvalidData, "Invalid server protcol"))
        }
    }
    
    Ok(()) 
  }

  // sends specified message to the server
  fn read_line(&mut self) -> io::Result<String>{
    let mut buf = String::new(); 
    let bytes = self.connection.read_line(&mut buf)?; 

    if bytes == 0{
        return Err(Error::new(ErrorKind::UnexpectedEof, "Unexpectedly reached eof"));
    }

    return Ok(buf.trim_end().to_string());
  }

  fn send_line(&mut self, message: &str) -> io::Result<()>{
    self.connection.get_mut().write_all(format!("{message}\n").as_bytes())?;
    self.connection.get_mut().flush()?;
    Ok(())
  }
   
}
