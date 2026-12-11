use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::io;
use std::io::{BufReader, BufWriter, Error, ErrorKind};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread; // only used for thread::sleep, no threads are spawned
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::game_engine::{self, GameEngine, Move};
use crate::server_common::{read_line, send_line, parse_server_tcp, format_client_cmd,
    outcome_for, PlayerStats, register, update_elo, leaderboard_text, tick_stats_text,
    trace_text, serialize_leaderboard, deserialize_leaderboard, format_seed, parse_seed, EloMatchmaker, save_queue_time};
pub use crate::server_common::{ClientCmd, NetworkCmd, Leaderboard, GameResult};

// When this environment variable is set, main_server runs as a game child process instead of as
// the main server. The parent sets it when it re-launches its own executable for a game.
const GAME_PORT_ENV: &str = "TETRIS_GAME_PORT";
// "{server start time}-{game number}", names the trace / tick stats files (same as the async server)
const GAME_ID_ENV: &str = "TETRIS_GAME_ID";
const GAME_SEED_ENV: &str = "TETRIS_GAME_SEED";

pub struct ProcessServerConfig{
    pub silent: bool,
    pub leaderboard_file: PathBuf,
    pub port: u16,
    pub resources: String,
    pub trace_dir: Option<String>,
    pub tick_stats: Option<String>,
    pub max_game_ticks: usize,
}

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
    state: ClientState,
    username: Option<String> // who they matchmade as (async server's my_username)
}

// Parent's view of one running game. Replaces the thread server's simulate_game thread.
struct GameProcess{
    child: Child,
    reader: BufReader<TcpStream>, // control socket to the child
    writer: BufWriter<TcpStream>,
    players: [usize; 2], // client ids
    usernames: [String; 2] // for the elo update, even if a client disconnects mid game
}

// All the managerial state the parent owns. Same as the async server's ServerState, but no
// Mutex is needed: only the parent's single loop ever touches it.
struct Lobby{
    players: HashMap<String, PlayerStats>, // every registered bot
    leaderboard_dirty: bool,
    busy: HashSet<String>,                 // bots that are queued or in a game
    queue: EloMatchmaker<usize>,           // queued client ids, paired by elo
    next_id: usize,                        // ids for clients and games
    start_time: u64,
    game_count: usize,
    config: ProcessServerConfig,
    seed: u64,
}

// Architecture:
// Parent process: one loop that polls sockets. Each pass it accepts new clients,
// handles any complete lines from clients, and handles any complete lines from game processes.
// It owns all client sockets and all managerial state (matchmaking queue, leaderboard).
//
// Game child process: when two players are matched, the parent opens a private localhost
// TcpListener, re-launches its own executable, and the child
// connects back.
//
// parent -> child lines: "INPUT <player> <move>", "LEFT <player>" (that client disconnected)
// child -> parent lines: "FRAME <frame> <move1> <move2>", "RESULT <winner> <ticks>"
impl Server {
    /// The main server process handles registration, leaderboard and matchmaking. For every game, it spawns a new child process
    /// (for example with std::process::Command) which runs the game session. When the game ends, the child process will report the
    /// result back to the main server process so that the leaderboard can be updated. This is accomplished through TCP sockets.
    pub fn main_server(config: ProcessServerConfig) -> io::Result<()> {
        if config.max_game_ticks == 0{
            return Err(Error::new(ErrorKind::InvalidInput, "max-game-ticks must be greater than zero"));
        }
        // a re-launched copy of this executable: run one game and exit
        if let Ok(port) = env::var(GAME_PORT_ENV) {
            let port: u16 = port.parse().map_err(|_| Error::new(ErrorKind::InvalidInput, "bad game port"))?;
            let game_id = env::var(GAME_ID_ENV).unwrap_or_else(|_| format!("game-{port}"));
            return Self::game_process(port, &game_id, &config);
        }

        let game_config = crate::parser::fetch_game_config(&config.resources)?;
        if let Some(parent) = config.leaderboard_file.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let server_addr = format!("0.0.0.0:{}", config.port);
        let listener = TcpListener::bind(&server_addr)?;
        listener.set_nonblocking(true)?;

        // make the output folders now so games don't fail when writing later
        if let Some(dir) = &config.trace_dir{
            fs::create_dir_all(dir)?;
        }
        if let Some(dir) = &config.tick_stats{
            fs::create_dir_all(dir)?;
        }

        let mut clients: HashMap<usize, ClientConnection> = HashMap::new();
        let mut games: HashMap<usize, GameProcess> = HashMap::new();
        let mut lobby = Lobby{
            players: load_leaderboard(&config.leaderboard_file), // get the old leaderboard back (empty if there isn't one yet)
            leaderboard_dirty: false,
            busy: HashSet::new(),
            queue: EloMatchmaker::new(),
            next_id: 0,
            start_time: SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            game_count: 0,
            config,
            seed: crate::server_common::config_seed(game_config.board.random_seed),
        };
        if !lobby.config.silent {
            println!("multi-process server listening on {server_addr}");
        }

        let save_interval = Duration::from_secs(1);
        let mut next_save = Instant::now() + save_interval;
        loop {
            Self::accept_clients(&listener, &mut clients, &mut lobby);
            Self::poll_clients(&mut clients, &mut games, &mut lobby);
            Self::poll_games(&mut clients, &mut games, &mut lobby);
            Self::match_players(&mut clients, &mut games, &mut lobby);
            // Keep persistence in the parent process; no extra threads are needed.
            if Instant::now() >= next_save {
                if lobby.leaderboard_dirty {
                    match save_leaderboard(&lobby.players, &lobby.config.leaderboard_file) {
                        Ok(()) => lobby.leaderboard_dirty = false,
                        Err(error) => eprintln!("could not save leaderboard; will retry: {error}"),
                    }
                }
                next_save = Instant::now() + save_interval;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    /*      parent process functionality        */

    fn accept_clients(listener: &TcpListener, clients: &mut HashMap<usize, ClientConnection>, lobby: &mut Lobby) {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // client sockets stay blocking so common's read_line/send_line work on them;
                    // has_data() is what keeps the loop from freezing on a quiet client
                    let Ok((reader, writer)) = split_stream(stream) else { continue };
                    clients.insert(lobby.next_id, ClientConnection{reader, writer, state: ClientState::Idle, username: None});
                    lobby.next_id += 1;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) => { eprintln!("accept failed: {e}"); return; }
            }
        }
    }

    // handles every command each client has sent since the last pass
    fn poll_clients(clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        let ids: Vec<usize> = clients.keys().copied().collect(); // vector of all the client keys (we will use this to loop over them)

        for id in ids {
            loop {
                let Some(client) = clients.get_mut(&id) else { break };
                match has_data(&client.reader) {
                    Ok(true) => {}
                    Ok(false) => break,
                    // socket error (e.g. connection reset after we wrote to a closed client): they're gone
                    Err(_) => {
                        Self::drop_client(id, clients, games, lobby);
                        break;
                    }
                }
                match parse_server_tcp(&mut client.reader, lobby.config.silent) {
                    Ok(cmd) => Self::handle_client_cmd(id, cmd, clients, games, lobby),
                    // EOF or socket error: the client is gone
                    Err(_) => {
                        Self::drop_client(id, clients, games, lobby);
                        break;
                    }
                }
            }
        }
    }

    // same behaviour as the async server's client_manager ending
    fn drop_client(id: usize, clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        let Some(client) = clients.remove(&id) else { return };
        match client.state {
            // still waiting: take them out of the queue so they can matchmake again later
            ClientState::Queued => {
                if let Some(name) = &client.username {
                    lobby.queue.leave(name);
                    lobby.busy.remove(name);
                }
            }
            // in a game: tell the child, it ends the game as a forfeit on its next tick.
            // busy is cleared when the game's RESULT comes back
            ClientState::InGame(game_id, player) => {
                if let Some(game) = games.get_mut(&game_id) {
                    let _ = send_line(&mut game.writer, &format!("LEFT {}", player));
                }
            }
            ClientState::Idle => {}
        }
    }

    // same behaviour as the match in the async server's client_manager
    fn handle_client_cmd(id: usize, cmd: NetworkCmd, clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        match cmd {
            NetworkCmd::Matchmake(username) => {
                // has to be registered, and can't already be queued or playing (async's try_mark_busy)
                let idle = clients.get(&id).map(|c| c.state) == Some(ClientState::Idle);
                if !idle || !lobby.players.contains_key(&username) || lobby.busy.contains(&username) {
                    Self::send_to(clients, id, ClientCmd::Err);
                    return;
                }
                lobby.busy.insert(username.clone());
                let elo = lobby.players[&username].elo;
                lobby.queue.join(id, &username, elo);
                if let Some(client) = clients.get_mut(&id) {
                    client.username = Some(username);
                    client.state = ClientState::Queued;
                }
                Self::send_to(clients, id, ClientCmd::Queueing);
                // pairing happens in match_players, called every pass of the main loop
            }
            NetworkCmd::Input(action) => {
                if let Some(ClientState::InGame(game_id, player)) = clients.get(&id).map(|c| c.state) {
                    if let Some(game) = games.get_mut(&game_id) {
                        let _ = send_line(&mut game.writer, &format!("INPUT {} {:?}", player, action));
                    }
                }
            }
            NetworkCmd::Leaderboard => {
                let text = leaderboard_text(&lobby.players);
                Self::send_raw(clients, id, &text);
            }
            NetworkCmd::Register(username) => {
                if register(&mut lobby.players, &username) != "OK"{
                    Self::send_to(clients, id, ClientCmd::Err);
                    return;
                }
                lobby.leaderboard_dirty = true;
                Self::send_to(clients, id, ClientCmd::OK);
            }
            NetworkCmd::Ignore => {
                if !matches!(clients.get(&id).map(|c| c.state), Some(ClientState::InGame(_, _))) {
                    Self::send_to(clients, id, ClientCmd::Err);
                }
            }
        }
    }

    // start a game for every pair the elo matchmaker can make right now.
    // runs every loop pass (not just on MATCHMAKE) because the elo windows widen over time
    fn match_players(clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        while let Some(pair) = lobby.queue.next_match() {
            if let Some(dir) = &lobby.config.tick_stats {
                save_queue_time(dir, &pair);
            }
            Self::start_game(pair.player_one.handle, pair.player_two.handle, clients, games, lobby);
        }
    }

    // replaces spawning the simulate_game thread: start a child process for the game
    fn start_game(player_one: usize, player_two: usize, clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        let name_of = |id: usize| clients.get(&id).and_then(|c| c.username.clone()).unwrap_or_default();
        let usernames = [name_of(player_one), name_of(player_two)];

        lobby.game_count += 1;
        let game_name = format!("{}-{}", lobby.start_time, lobby.game_count);

        let (child, reader, writer) = match Self::spawn_game_process(&game_name, &lobby.config, lobby.seed) {
            Ok(started) => started,
            Err(e) => {
                eprintln!("failed to start game: {e}");
                for (player, name) in [player_one, player_two].into_iter().zip(&usernames) {
                    Self::send_to(clients, player, ClientCmd::Err);
                    if let Some(client) = clients.get_mut(&player) {
                        client.state = ClientState::Idle;
                    }
                    lobby.busy.remove(name);
                }
                return;
            }
        };

        let game_id = lobby.next_id;
        lobby.next_id += 1;
        games.insert(game_id, GameProcess{child, reader, writer, players: [player_one, player_two], usernames});

        let seed = lobby.seed;
        for (index, player) in [player_one, player_two].into_iter().enumerate() {
            if let Some(client) = clients.get_mut(&player) {
                client.state = ClientState::InGame(game_id, index);
            }
            // same as the thread server
            Self::send_to(clients, player, ClientCmd::Gamestarted(index as u8, seed));
        }
    }

    // re-launches this executable as a game process and waits for it to connect back
    fn spawn_game_process(game_name: &str, config: &ProcessServerConfig, seed: u64) -> io::Result<(Child, BufReader<TcpStream>, BufWriter<TcpStream>)> {
        // port 0 = let the OS pick a free port. One listener per game, so games can't mix up connections.
        let control = TcpListener::bind("127.0.0.1:0")?;
        let port = control.local_addr()?.port();

        let mut command = Command::new(env::current_exe()?);
        command
            .arg("--mode")
            .arg("multi-process")
            .arg("--port").arg(config.port.to_string())
            .arg("--resources").arg(&config.resources)
            .arg("--max-game-ticks").arg(config.max_game_ticks.to_string())
            .env(GAME_PORT_ENV, port.to_string())
            .env(GAME_ID_ENV, game_name)
            .env(GAME_SEED_ENV, format_seed(seed))
            .stdin(Stdio::null());
        if let Some(dir) = &config.trace_dir{
            command.arg("--trace-dir").arg(dir);
        }
        if let Some(dir) = &config.tick_stats{
            command.arg("--tick-stats").arg(dir);
        }
        if config.silent {
            command.arg("--silent");
        }
        let mut child = command.spawn()?;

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
    fn poll_games(clients: &mut HashMap<usize, ClientConnection>, games: &mut HashMap<usize, GameProcess>, lobby: &mut Lobby) {
        let game_ids: Vec<usize> = games.keys().copied().collect(); // go through our game processes and loop through them (their current states states)

        for game_id in game_ids {
            let Some(game) = games.get_mut(&game_id) else { continue };
            let mut open = true;
            let mut result: Option<GameResult> = None;

            while result.is_none() {
                match has_data(&game.reader) {
                    Ok(true) => {}
                    Ok(false) => break,
                    // socket error (e.g. reset): the child is gone, stop waiting on it
                    Err(_) => {
                        open = false;
                        break;
                    }
                }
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

            let Some(game) = games.remove(&game_id) else { continue };
            let GameProcess{ mut child, reader, writer, players, usernames } = game;
            // close our end of the control socket first: the child waits for this before it
            // exits (see the end of game_process), so waiting before closing would deadlock
            drop(reader);
            drop(writer);
            // reap the child so it doesn't stay around as a zombie
            let _ = child.wait();

            for (index, player) in players.into_iter().enumerate() {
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

            // update both elos (a crashed game doesn't count), then let both players queue again
            let [name_one, name_two] = &usernames;
            if let Some(result) = &result {
                update_elo(&mut lobby.players, name_one, name_two, result.win);
                lobby.leaderboard_dirty = true;
            }
            lobby.busy.remove(name_one);
            lobby.busy.remove(name_two);
        }
    }

    // replaces the thread server's client_writer: format the command and write it to the client.
    // Write errors are ignored here; the disconnect is noticed on the next read.
    fn send_to(clients: &mut HashMap<usize, ClientConnection>, id: usize, cmd: ClientCmd) {
        Self::send_raw(clients, id, &format_client_cmd(cmd));
    }

    // writes an already formatted line (or lines, for LEADERBOARD) to the client
    fn send_raw(clients: &mut HashMap<usize, ClientConnection>, id: usize, text: &str) {
        if let Some(client) = clients.get_mut(&id) {
            let _ = send_line(&mut client.writer, text);
        }
    }

    /*      child process functionality        */


    // runs one game, talking only to the parent over a localhost socket. Same tick loop as the
    // async server's simulate_game, but inputs come from the parent's socket instead of channels.
    fn game_process(port: u16, game_id: &str, config: &ProcessServerConfig) -> io::Result<()> {
        let (mut reader, mut writer) = split_stream(TcpStream::connect(("127.0.0.1", port))?)?;

        let mut frame: usize = 0;
        let seed_text = env::var(GAME_SEED_ENV).map_err(io::Error::other)?;
        let wire_seed: u64 = seed_text.parse().map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
        let seed = parse_seed(&seed_text)?;
        let mut engines = [
            GameEngine::new_with_seed(&config.resources, seed),
            GameEngine::new_with_seed(&config.resources, seed),
        ];
        let mut pending: [Option<Move>; 2] = [None, None];
        let mut left = [false, false]; // set when the parent says that player disconnected
        let mut traces = [String::new(), String::new()]; // every applied move, for the trace file
        let mut tick_times: Vec<Instant> = Vec::new(); // kept in memory, only written at the end
        let tick_duration = Duration::from_secs_f64(1.0 / 60.0);
        let mut next_tick = Instant::now();

        // 0 = draw, 1 = player one won, 2 = player two won (same as check_multiplayer_over)
        let winner: i8 = loop {
            let tick_time = Instant::now();

            // read only the inputs that have already arrived. If the parent is gone, read_line
            // returns an error and `?` ends the process: nobody is left to play for.
            while has_data(&reader)? {
                let line = read_line(&mut reader)?;
                let mut tokens = line.split_whitespace();
                let command = tokens.next();
                let player = tokens.next().and_then(|s| s.parse::<usize>().ok()).filter(|p| *p < 2);
                match (command, player) {
                    (Some("INPUT"), Some(player)) => {
                        if let Some(action) = tokens.next().and_then(|s| s.parse::<Move>().ok()) {
                            // Like the thread server's capacity-one channel, keep the first
                            // input and discard extras until the tick empties the slot.
                            if pending[player].is_none() {
                                pending[player] = Some(action);
                            }
                        }
                    }
                    (Some("LEFT"), Some(player)) => left[player] = true,
                    _ => {}
                }
            }

            // disconnected = LOSE, both disconnected = DRAW (same as the async server)
            match left {
                [true, true] => break 0,
                [true, false] => break 2,
                [false, true] => break 1,
                _ => {}
            }

            // one input per player per frame, like try_recv in the thread server
            let player_one_move = pending[0].take().unwrap_or(Move::E);
            let player_two_move = pending[1].take().unwrap_or(Move::E);

            if config.tick_stats.is_some(){
                tick_times.push(tick_time);
            }
            game_engine::advance_multiplayer_frame(&mut engines, &[Some(player_one_move), Some(player_two_move)], frame);
            if config.trace_dir.is_some(){
                traces[0] += &format!("{:?}", player_one_move);
                traces[1] += &format!("{:?}", player_two_move);
            }

            send_line(&mut writer, &format!("FRAME {} {:?} {:?}", frame, player_one_move, player_two_move))?;

            frame += 1;
            let over = game_engine::check_multiplayer_over(&mut engines);
            if over >= 0 {
                break over;
            }
            // ran out of time = draw
            if frame >= config.max_game_ticks {
                break 0;
            }

            next_tick += tick_duration;
            thread::sleep(next_tick.saturating_duration_since(Instant::now()));
        };

        // Trace: wire seed, player zero's applied moves, player one's applied moves.
        if let Some(dir) = &config.trace_dir{
            let path = format!("{}/{}.txt", dir, game_id);
            if let Err(error) = fs::write(path, trace_text(wire_seed, &traces[0], &traces[1])){
                eprintln!("could not save game trace: {error}");
            }
        }
        if let Some(dir) = &config.tick_stats{
            let path = format!("{}/{}.txt", dir, game_id);
            let text = tick_stats_text(&tick_times, tick_duration);
            if let Err(error) = fs::write(path, text){
                eprintln!("could not save tick stats: {error}");
            }
        }

        send_line(&mut writer, &format!("RESULT {} {}", winner, frame))?;
        // Don't exit yet. If we close while the parent's late INPUT lines are still unread,
        // the OS resets the connection and the parent can lose RESULT. So stop writing, then
        // read and throw away input until the parent closes its end after reading RESULT.
        let _ = writer.get_ref().shutdown(Shutdown::Write);
        while read_line(&mut reader).is_ok() {}
        Ok(())
    }
}

// reads the leaderboard back from disk, empty if there's no file yet (same as the async server)
fn load_leaderboard(path: &Path) -> HashMap<String, PlayerStats> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| deserialize_leaderboard(&text).ok())
        .unwrap_or_default()
}

// write to a temp file, then rename over the real one so a crash can't leave a half written file
fn save_leaderboard(players: &HashMap<String, PlayerStats>, path: &Path) -> io::Result<()> {
    let json = serialize_leaderboard(players)?;
    let temp_path = path.with_extension("json.process.tmp");
    fs::write(&temp_path, json)?;
    fs::rename(&temp_path, path)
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
