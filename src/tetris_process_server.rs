use std::collections::{HashMap, VecDeque};
use std::env;
use std::io;
use std::io::{BufReader, BufWriter, Error, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread; // only used for thread::sleep, no threads are spawned
use std::time::{Duration, Instant};

use crate::game_engine::{self, GameEngine, Move};
use crate::common::{read_line, send_line, parse_server_tcp, format_seed};
pub use crate::common::{ClientCmd, NetworkCmd, Leaderboard, GameResult};

// When this environment variable is set, main_server runs as a game child process instead of as
// the main server. The parent sets it when it re-launches its own executable for a game.
const GAME_PORT_ENV: &str = "TETRIS_GAME_PORT";

pub struct Server{
    players : Vec<String>,
    match_queue: VecDeque<String>
}

// where a connected client currently is
#[derive(Clone, Copy, PartialEq)]
enum ClientState{
    Idle,
    Queued,
    InGame(usize, usize) // (game id, player index 0 or 1)
}

// Parent's view of one connected client. Replaces the thread server's client_manager and
// client_writer threads: the main loop reads and writes this socket directly.
pub struct ClientConnection{
    reader: BufReader<TcpStream>,
    writer: BufWriter<TcpStream>,
    state: ClientState
}

// Parent's view of one running game. Replaces the thread server's simulate_game thread.
struct GameProcess{
    child: Child,
    reader: BufReader<TcpStream>, // control socket to the child
    writer: BufWriter<TcpStream>,
    players: [usize; 2] // client ids
}

// Architecture:
// Parent process: one loop that polls sockets. Each pass it accepts new clients,
// handles any complete lines from clients, and handles any complete lines from game processes.
// It owns all client sockets and all managerial state (matchmaking queue, leaderboard).
//
// Game child process: when two players are matched, the parent opens a private localhost
// TcpListener, re-launches its own executable, and the child
// connects back.
impl Server {
    /// The main server process handles registration, leaderboard and matchmaking. For every game, it spawns a new child process
    /// (for example with std::process::Command) which runs the game session. When the game ends, the child process will report the
    /// result back to the main server process so that the leaderboard can be updated. This is accomplished through TCP sockets.
    pub fn main_server(server_addr: &str) -> io::Result<()> {
        // a re-launched copy of this executable: run one game and exit
        if let Ok(port) = env::var(GAME_PORT_ENV) {
            let port: u16 = port.parse().map_err(|_| Error::new(ErrorKind::InvalidInput, "bad game port"))?;
            return Self::game_process(port);
        }

        let listener = TcpListener::bind(server_addr)?;
        listener.set_nonblocking(true)?;

        let mut clients: HashMap<usize, ClientConnection> = HashMap::new();
        let mut games: HashMap<usize, GameProcess> = HashMap::new();
        let mut waiting: Option<usize> = None; // same role as `waiting` in the thread matchmaker
        let mut next_id: usize = 0;

        loop {
            Self::accept_clients(&listener, &mut clients, &mut next_id);
            Self::poll_clients(&mut clients, &mut games, &mut waiting, &mut next_id);
            Self::poll_games(&mut clients, &mut games);
            thread::sleep(Duration::from_millis(1));
        }
    }

    /*      parent process functionality        */ 

    fn accept_clients(listener: &TcpListener, clients: &mut HashMap<usize, ClientConnection>, next_id: &mut usize) {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // client sockets stay blocking so common's read_line/send_line work on them;
                    // has_data() is what keeps the loop from freezing on a quiet client
                    let Ok((reader, writer)) = split_stream(stream) else { continue };
                    clients.insert(*next_id, ClientConnection{reader, writer, state: ClientState::Idle});
                    *next_id += 1;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) => { eprintln!("accept failed: {e}"); return; }
            }
        }
    }

    // handles every command each client has sent since the last pass
    fn poll_clients(clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, waiting: &mut Option<usize>, next_id: &mut usize) {
        let ids: Vec<usize> = clients.keys().copied().collect(); // vector of all the client keys (we will use this to loop over them)

        for id in ids {
            loop {
                let Some(client) = clients.get_mut(&id) else { break };
                if !matches!(has_data(&client.reader), Ok(true)) {
                    break;
                }
                match parse_server_tcp(&mut client.reader) {
                    Ok(cmd) => Self::handle_client_cmd(id, cmd, clients, games, waiting, next_id),
                    // EOF or socket error: like the thread server, a game the client was in keeps running without them
                    Err(_) => {
                        clients.remove(&id);
                        if *waiting == Some(id) {
                            *waiting = None;
                        }
                        break;
                    }
                }
            }
        }
    }

    // same behaviour as the match in the thread server's client_manager abstraction of client commands
    fn handle_client_cmd(id: usize, cmd: NetworkCmd, clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, waiting: &mut Option<usize>, next_id: &mut usize) {
        match cmd {
            NetworkCmd::Matchmake(_username) => {
                // already queued or in a game -> ignore
                if clients.get(&id).map(|c| c.state) != Some(ClientState::Idle) {
                    return;
                }
                Self::send_to(clients, id, ClientCmd::Queueing);

                // the matchmaker logic from the thread server
                match waiting.take() {
                    Some(other) if other != id && clients.contains_key(&other) => {
                        Self::start_game(other, id, clients, games, next_id);
                    }
                    _ => {
                        *waiting = Some(id);
                        if let Some(client) = clients.get_mut(&id) {
                            client.state = ClientState::Queued;
                        }
                    }
                }
            }
            NetworkCmd::Input(action) => {
                if let Some(ClientState::InGame(game_id, player)) = clients.get(&id).map(|c| c.state) {
                    if let Some(game) = games.get_mut(&game_id) {
                        let _ = send_line(&mut game.writer, &format!("INPUT {} {:?}", player, action));
                    }
                }
            }
            NetworkCmd::Leaderboard => {
                // TODO: reply with the leaderboard (leaderboard_manager is still todo!() in the thread server too)
            }
            NetworkCmd::Register(_username) => {
                Self::send_to(clients, id, ClientCmd::OK);
            }
            NetworkCmd::Ignore => {}
        }
    }

    // replaces spawning the simulate_game thread: start a child process for the game
    fn start_game(player_one: usize, player_two: usize, clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, next_id: &mut usize) {
        let (child, reader, writer) = match Self::spawn_game_process() {
            Ok(started) => started,
            Err(e) => {
                eprintln!("failed to start game: {e}");
                for player in [player_one, player_two] {
                    Self::send_to(clients, player, ClientCmd::Err);
                    if let Some(client) = clients.get_mut(&player) {
                        client.state = ClientState::Idle;
                    }
                }
                return;
            }
        };

        let game_id = *next_id;
        *next_id += 1;
        games.insert(game_id, GameProcess{child, reader, writer, players: [player_one, player_two]});

        let seed = crate::parser::fetch_board_config().random_seed;
        for (index, player) in [player_one, player_two].into_iter().enumerate() {
            if let Some(client) = clients.get_mut(&player) {
                client.state = ClientState::InGame(game_id, index);
            }
            // same as the thread server
            Self::send_to(clients, player, ClientCmd::Gamestarted(index as u8, seed));
        }
    }

    // re-launches this executable as a game process and waits for it to connect back
    fn spawn_game_process() -> io::Result<(Child, BufReader<TcpStream>, BufWriter<TcpStream>)> {
        // port 0 = let the OS pick a free port. One listener per game, so games can't mix up connections.
        let control = TcpListener::bind("127.0.0.1:0")?;
        let port = control.local_addr()?.port();

        let mut child = Command::new(env::current_exe()?)
            .env(GAME_PORT_ENV, port.to_string())
            .stdin(Stdio::null())
            .spawn()?;

        // accept without blocking forever in case the child crashes before connecting
        control.set_nonblocking(true)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match control.accept() {
                Ok((stream, _)) => {
                    let (reader, writer) = split_stream(stream)?;
                    return Ok((child, reader, writer));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if child.try_wait()?.is_some() || Instant::now() > deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(Error::new(ErrorKind::TimedOut, "game process never connected"));
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e);
                }
            }
        }
    }

    // reads each game process's output: forwards FRAMEs to both players, finishes the game on RESULT
    fn poll_games(clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>) {
        let game_ids: Vec<usize> = games.keys().copied().collect(); // go through our game processes and loop through them (their current states states)

        for game_id in game_ids {
            let Some(game) = games.get_mut(&game_id) else { continue };
            let mut open = true;
            let mut result: Option<GameResult> = None;

            while result.is_none() && matches!(has_data(&game.reader), Ok(true)) {
                let Ok(line) = read_line(&mut game.reader) else {
                    open = false; // child closed the socket (crashed)
                    break;
                };
                let mut tokens = line.split_whitespace();
                match tokens.next() {
                    Some("FRAME") => {
                        let frame = tokens.next().and_then(|s| s.parse::<usize>().ok());
                        let move_one = tokens.next().and_then(|s| s.parse::<Move>().ok());
                        let move_two = tokens.next().and_then(|s| s.parse::<Move>().ok());
                        if let (Some(frame), Some(move_one), Some(move_two)) = (frame, move_one, move_two) {
                            for player in game.players {
                                Self::send_to(clients, player, ClientCmd::Frame(frame, move_one, move_two));
                            }
                        }
                    }
                    Some("RESULT") => {
                        let win = tokens.next().and_then(|s| s.parse::<i8>().ok());
                        let ticks = tokens.next().and_then(|s| s.parse::<usize>().ok());
                        if let (Some(win), Some(ticks)) = (win, ticks) {
                            result = Some(GameResult{win, ticks});
                        }
                    }
                    _ => {}
                }
            }

            // game is over once the child reports a result or its socket closes (it crashed)
            if result.is_none() && open {
                continue;
            }

            let Some(mut game) = games.remove(&game_id) else { continue };
            // reap the child so it doesn't stay around as a zombie
            let _ = game.child.wait();

            for (index, player) in game.players.into_iter().enumerate() {
                if let Some(client) = clients.get_mut(&player) {
                    if client.state == ClientState::InGame(game_id, index) {
                        client.state = ClientState::Idle;
                    }
                }
                let outcome = match &result {
                    Some(result) => outcome_for(result.win, index),
                    None => "ERR".to_string(),
                };
                Self::send_to(clients, player, ClientCmd::Gameover(outcome));
            }

            // TODO: update the leaderboard with `result` (update_leaderboard is still todo!() in the thread server too)
        }
    }

    // replaces the thread server's client_writer: format the command and write it to the client.
    // Write errors are ignored here; the disconnect is noticed on the next read.
    fn send_to(clients: &mut HashMap<usize, ClientConnection>, id: usize, cmd: ClientCmd) {
        if let Some(client) = clients.get_mut(&id) {
            let _ = send_line(&mut client.writer, &format_client_cmd(cmd));
        }
    }

    // listens on rx for commands to update the state of the server (match make, leaderboard)
    pub fn leaderboard_manager() -> io::Result<()>{
        todo!()
    }

    // update_leaderboard
    pub fn update_leaderboard(&self, result: GameResult){
        todo!()
    }

    /*      child process functionality        */ 
    

    // runs one game, talking only to the parent over a localhost socket. Same tick loop as the
    // thread server's simulate_game, but inputs come from the parent's socket instead of channels.
    fn game_process(port: u16) -> io::Result<()> {
        let (mut reader, mut writer) = split_stream(TcpStream::connect(("127.0.0.1", port))?)?;

        let mut frame: usize = 0;
        let seed = crate::parser::fetch_board_config().random_seed;
        let mut engines = [GameEngine::new_with_seed("", seed), GameEngine::new_with_seed("", seed)];
        let mut pending: [VecDeque<Move>; 2] = [VecDeque::new(), VecDeque::new()];
        let tick_duration = Duration::from_secs_f64(1.0 / 60.0);
        let mut next_tick = Instant::now();

        loop {
            // read only the inputs that have already arrived. If the parent is gone, read_line
            // returns an error and `?` ends the process: nobody is left to play for.
            while has_data(&reader)? {
                let line = read_line(&mut reader)?;
                let mut tokens = line.split_whitespace();
                if tokens.next() != Some("INPUT") {
                    continue;
                }
                let player = tokens.next().and_then(|s| s.parse::<usize>().ok());
                let action = tokens.next().and_then(|s| s.parse::<Move>().ok());
                if let (Some(player), Some(action)) = (player, action) {
                    if player < 2 {
                        pending[player].push_back(action);
                    }
                }
            }

            // one input per player per frame, like try_recv in the thread server
            let player_one_move = pending[0].pop_front().unwrap_or(Move::E);
            let player_two_move = pending[1].pop_front().unwrap_or(Move::E);

            game_engine::advance_multiplayer_frame(&mut engines, &[Some(player_one_move), Some(player_two_move)], frame);

            send_line(&mut writer, &format!("FRAME {} {:?} {:?}", frame, player_one_move, player_two_move))?;

            frame += 1;
            let over = game_engine::check_multiplayer_over(&mut engines);
            if over >= 0 {
                send_line(&mut writer, &format!("RESULT {} {}", over, frame))?;
                return Ok(());
            }

            next_tick += tick_duration;
            thread::sleep(next_tick.saturating_duration_since(Instant::now()));
        }
    }
}

// Lets the single-threaded loop use common's blocking read_line/parse_server_tcp without freezing:
// returns true only if a read won't sit waiting for a client that hasn't sent anything. Either the
// BufReader already holds bytes, or the socket has data (or was closed, which read_line then reports
// as an error). Assumes peers send whole lines at once, which our client and game process do.
fn has_data(reader: &BufReader<TcpStream>) -> io::Result<bool> {
    if !reader.buffer().is_empty() {
        return Ok(true);
    }
    let stream = reader.get_ref();
    stream.set_nonblocking(true)?;
    let peeked = stream.peek(&mut [0u8; 1]);
    stream.set_nonblocking(false)?;
    match peeked {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
        Err(e) => Err(e),
    }
}

// wraps one socket in the BufReader/BufWriter pair that common's helpers take
fn split_stream(stream: TcpStream) -> io::Result<(BufReader<TcpStream>, BufWriter<TcpStream>)> {
    // sockets accepted from a non-blocking listener can start out non-blocking on some systems
    stream.set_nonblocking(false)?;
    let writer = BufWriter::new(stream.try_clone()?);
    Ok((BufReader::new(stream), writer))
}

// same formatting as the thread server's client_writer
fn format_client_cmd(cmd: ClientCmd) -> String {
    match cmd {
        ClientCmd::Gameover(result) => format!("GAMEOVER {}", result),
        ClientCmd::Gamestarted(frame, seed) => format!("GAME_START {} {}", frame, format_seed(seed)),
        ClientCmd::Frame(frame, p1, p2) => format!("FRAME {} {:?} {:?}", frame, p1, p2),
        ClientCmd::Queueing => "QUEUING".to_string(),
        ClientCmd::Err => "ERR".to_string(),
        ClientCmd::OK => "OK".to_string(),
        ClientCmd::Leaderboard(board) => format!("LEADERBOARD {:?}", board),
    }
}

// win: 0 = draw, 1 = player one won, 2 = player two won (from check_multiplayer_over)
fn outcome_for(win: i8, player: usize) -> String {
    match win {
        0 => "DRAW",
        w if w as usize == player + 1 => "WIN",
        _ => "LOSS",
    }.to_string()
}
