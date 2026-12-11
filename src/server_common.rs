// Types and helpers shared by the thread-based and process-based servers (and the client).
// Nothing in here depends on how the server achieves concurrency.
use std::io;
use std::io::{BufRead, BufReader, BufWriter, Error, ErrorKind, Write};
use std::net::TcpStream;
use std::collections::HashMap;
use serde::{Serialize, Deserialize};
use rand::SeedableRng;
use std::time::{Duration, Instant};

use crate::game_engine::Move;

const STARTING_ELO: f64 = 1000.0;
const ELO_K: f64 = 32.0;

// messages the server sends to a client over TCP
#[derive(Clone)]
pub enum ClientCmd{
    Gameover(String),
    Gamestarted(u8, u64),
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
    // missing in leaderboard.json files saved before this field existed; filled in on load
    #[serde(default)]
    pub winrate: f64,
}

impl PlayerStats{
    // wins / games played (draws count as games), 0 if no games yet
    pub fn update_winrate(&mut self){
        let games = (self.wins + self.losses + self.draws) as f64;
        self.winrate = if games == 0.0 { 0.0 } else { self.wins as f64 / games };
    }
}

pub type Leaderboard = HashMap<String, PlayerStats>;

// loss = 0, win = 1, draw = 2
pub struct GameResult{
    pub win: i8,
    pub ticks: usize
}

pub struct GameConnection<'a>{
    pub player_id: u8,
    pub seed: [u8; 16],
    pub connection: &'a mut BufReader<TcpStream>
}

// Select a wire seed from the existing sixteen-byte resource configuration.
pub fn config_seed(seed: [u8; 16]) -> u64{
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&seed[..8]);
    u64::from_le_bytes(bytes)
}

pub fn format_seed(seed: u64) -> String{
    seed.to_string()
}

// Preserve exactly the state produced by Xoshiro's seed_from_u64 override.
// Existing game and bot interfaces accept the equivalent sixteen-byte seed.
pub fn expand_seed(seed: u64) -> [u8; 16]{
    crate::randomizer::RngAlgorithm::seed_from_u64(seed).state()
}

pub fn parse_seed(text: &str) -> io::Result<[u8; 16]>{
    let seed: u64 = text.parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    Ok(expand_seed(seed))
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
    connection.flush()?;
    Ok(())
}

// reads TCP connection by a single line and returns the appropriate network command a server can recieve.
// if there is some malformed input the method returns an Ignore enum for the server to handle

pub fn parse_server_tcp(connection: &mut BufReader<TcpStream>, silent: bool) -> io::Result<NetworkCmd>{
    let line = read_line(connection)?;
    if !silent {
        println!("{}", line);
    }
    Ok(parse_client_command(&line))
}

pub fn leaderboard_text(players: &Leaderboard) -> String{
    let mut rows: Vec<(String, PlayerStats)> = Vec::new();
    {
        for (name, stats) in players.iter(){
            rows.push((name.clone(), stats.clone()));
        }

    }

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
        let elo = format!("{:.3}", stats.elo);
        text += &format!( "\n{} {} {} {} {} {}", rank, name, elo, stats.wins, stats.losses, stats.draws);
    }
    return text;
}

pub fn update_elo(players: &mut Leaderboard, p1_name: &str, p2_name: &str, winner: i8){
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

        // update winrate
        stats.update_winrate();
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

        // update winrate
        stats.update_winrate();

    }
}

pub fn register(state: &mut Leaderboard, username: &str) -> String{
    if username.trim().is_empty() || username.len() > 32 || !username.is_ascii(){
        return "ERR".to_string();
    }
    if state.contains_key(username){ 
        return "ERR".to_string();
    }
    let new_player = PlayerStats{ elo: STARTING_ELO, wins: 0, losses: 0, draws: 0, winrate: 0.0}; // defualt vals for stats
    state.insert(username.to_string(), new_player);
    return "OK".to_string();
}

pub fn format_client_cmd(cmd: ClientCmd) -> String {
    match cmd {
        ClientCmd::Gameover(result) => format!("GAMEOVER {}", result),
        ClientCmd::Gamestarted(frame, seed) => format!("GAME_START {} {}", frame, format_seed(seed)),
        ClientCmd::Frame(frame, p1, p2) => format!("FRAME {} {:?} {:?}", frame, p1, p2),
        ClientCmd::Queueing => "QUEUING".to_string(),
        ClientCmd::Err => "ERR".to_string(),
        ClientCmd::OK => "OK".to_string(),
        ClientCmd::Leaderboard(board) => board,
    }
}

pub fn outcome_for(win: i8, player: usize) -> String {
    match win {
        0 => "DRAW",
        w if w as usize == player + 1 => "WIN",
        _ => "LOSS",
    }.to_string()
}

pub fn parse_client_command(line: &str) -> NetworkCmd{
    if !line.is_ascii() {
        return NetworkCmd::Ignore;
    }
    let (command, argument) = line.split_once(' ').unwrap_or((line, ""));
    match command {
        "INPUT" => match argument.parse() {
            Ok(action) => NetworkCmd::Input(action),
            Err(_) => NetworkCmd::Ignore,
        },
        "MATCHMAKE" if !argument.trim().is_empty() => NetworkCmd::Matchmake(argument.to_string()),
        "REGISTER" if !argument.trim().is_empty() => NetworkCmd::Register(argument.to_string()),
        "LEADERBOARD" if argument.is_empty() => NetworkCmd::Leaderboard,
        _ => NetworkCmd::Ignore,
    }
}

pub fn tick_stats_text(tick_times: &[Instant], tick_duration: Duration) -> String{
    let mut text = String::new();
    for k in 1..tick_times.len(){
        let interval = tick_times[k].duration_since(tick_times[k - 1]).as_micros();
        let elapsed = tick_times[k].duration_since(tick_times[0]).as_micros();
        let expected = tick_duration.as_nanos() * k as u128 / 1000;
        let lateness = elapsed as i128 - expected as i128;
        text += &format!("{} {} {}\n", k, interval, lateness);
    }
    text
}

pub fn trace_text(seed: u64, player_one: &str, player_two: &str) -> String{
    format!("{}\n{}\n{}\n", seed, player_one, player_two)
}

pub fn serialize_leaderboard(players: &Leaderboard) -> io::Result<String>{
    serde_json::to_string(players).map_err(io::Error::other)
}

pub fn deserialize_leaderboard(text: &str) -> io::Result<Leaderboard>{
    let mut players: Leaderboard = serde_json::from_str(text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    // recompute so old files (no winrate saved) get correct values instead of 0
    for stats in players.values_mut(){
        stats.update_winrate();
    }
    Ok(players)
}


/*      elo matchmaking (shared by every server)      */

// How far apart two bots' elos may be when they first join the queue.
const MATCH_BASE_WINDOW: f64 = 50.0;
// Extra elo difference allowed for every second a bot has waited.
const MATCH_WINDOW_GROWTH_PER_SEC: f64 = 5.0;
// After this long a bot gets matched with anyone, so queue times stay bounded.
const MATCH_MAX_WAIT: Duration = Duration::from_secs(10);

// One bot waiting in the queue. `handle` is whatever the server uses to reach the client
// (a client id in the process server, a MatchRequest in the thread/async servers).
pub struct QueueEntry<T>{
    pub handle: T,
    pub username: String,
    pub elo: f64,
    pub joined: Instant,
}

// A pairing the matchmaker made. The wait times and elo gap are useful for the part 5 metrics.
pub struct Matched<T>{
    pub player_one: QueueEntry<T>,
    pub player_two: QueueEntry<T>,
    pub wait_one: Duration,
    pub wait_two: Duration,
    pub elo_gap: f64,
}

// Elo matchmaker with a search window that widens the longer a bot waits.
// The longest-waiting bot is matched first, with the closest-elo bot that fits its window.
// Holds no locks and does no I/O, so each server owns one in whatever way suits it.
pub struct EloMatchmaker<T>{
    queue: Vec<QueueEntry<T>>, // kept in join order, oldest first
}

impl<T> EloMatchmaker<T>{
    pub fn new() -> Self{
        EloMatchmaker{ queue: Vec::new() }
    }

    pub fn len(&self) -> usize{
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool{
        self.queue.is_empty()
    }

    pub fn contains(&self, username: &str) -> bool{
        self.queue.iter().any(|e| e.username == username)
    }

    // adds a bot to the back of the queue using its current elo from the leaderboard
    pub fn join(&mut self, handle: T, username: &str, elo: f64){
        self.queue.push(QueueEntry{ handle, username: username.to_string(), elo, joined: Instant::now() });
    }

    // removes a bot (e.g. it disconnected while waiting) and hands its entry back
    pub fn leave(&mut self, username: &str) -> Option<QueueEntry<T>>{
        let index = self.queue.iter().position(|e| e.username == username)?;
        Some(self.queue.remove(index))
    }

    // Keep join times and queue order when removing stale requests.
    pub fn retain(&mut self, mut keep: impl FnMut(&QueueEntry<T>) -> bool){
        self.queue.retain(|entry| keep(entry));
    }

    // largest elo difference a bot that has waited `waited` will accept
    pub fn window(waited: Duration) -> f64{
        if waited >= MATCH_MAX_WAIT{
            return f64::INFINITY;
        }
        MATCH_BASE_WINDOW + MATCH_WINDOW_GROWTH_PER_SEC * waited.as_secs_f64()
    }

    // Finds one pair, if any. Call it again until it returns None to start every possible game.
    // Windows widen over time, so call this periodically too, not only when someone joins.
    pub fn next_match(&mut self) -> Option<Matched<T>>{
        let now = Instant::now();
        for i in 0..self.len(){
            let waited_i = now.duration_since(self.queue[i].joined);
            let mut best: Option<(usize, f64)> = None;

            for j in 0..self.len(){
                if i == j || self.queue[i].username == self.queue[j].username{
                    continue; // cant matchmake with yourself
                }
                let waited_j = now.duration_since(self.queue[j].joined);
                let gap = (self.queue[i].elo - self.queue[j].elo).abs();
                // the pair is allowed if the bot that has waited longer is fine with the gap
                // in more simpler terms, if at least one of the bots is allowed to matchmake, then both 
                // can matchmake
                let allowed = Self::window(waited_i).max(Self::window(waited_j));
                if gap > allowed{
                    continue; // do not matchmake if the elo gap is too much
                }
                if best.map_or(true, |(_, best_gap)| gap < best_gap){
                    best = Some((j, gap));
                }
            }

            if let Some((j, gap)) = best{
                // remove the later index first so the earlier one doesn't shift
                let (first, second) = if i < j { (i, j) } else { (j, i) };
                let later = self.queue.remove(second); // remove later index first to avoid index sliding 
                let earlier = self.queue.remove(first);
                let wait_one = now.duration_since(earlier.joined);
                let wait_two = now.duration_since(later.joined);
                return Some(Matched{ player_one: earlier, player_two: later, wait_one, wait_two, elo_gap: gap });
            }
        }
        None
    }
}

// adds one line per match to <dir>/queue_times.txt:
// "<player one> <ms waited> <player two> <ms waited> <elo gap>"
pub fn save_queue_time<T>(dir: &str, pair: &Matched<T>){
    let line = format!("{} {} {} {} {:.1}\n",
        pair.player_one.username, pair.wait_one.as_millis(),
        pair.player_two.username, pair.wait_two.as_millis(), pair.elo_gap);
    let path = std::path::Path::new(dir).join("queue_times.txt");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path){
        let _ = file.write_all(line.as_bytes());
    }
}

impl<T> Default for EloMatchmaker<T>{
    fn default() -> Self{
        Self::new()
    }
}
