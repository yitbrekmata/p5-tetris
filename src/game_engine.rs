
use crate::game_board::GameBoard;
use crate::randomizer::{BagRandomizer, RngAlgorithm};
use rand::SeedableRng;
use std::collections::VecDeque;
use crate::parser::{fetch_board_config, fetch_moves, fetch_tetrominoes, fetch_wall_kicks};
use crate::piece::{Piece, Tetromino, Point, KickType, KickOffsets};
use crate::piece::RotationCmd;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;
use std::fmt::Display;
const INIT_X : i32 = 4; 
const INIT_Y : i32 = 20; 

// config.json
#[derive(Debug, Clone, Deserialize)]
pub struct BoardConfig {
    pub width: usize,
    pub height: usize,
    pub gravity: u8,
    pub gravity_decrease: u8,
    pub lock_delay: u8,
    pub random_seed: [u8; 16],
    pub garbage_queue_time: i32, // must match the key name in config.json
}

pub type TetrominoTable = HashMap<String, Tetromino>; 

/// Contains information about the current game configuration, including 
/// settings for the game board, tetromino shapes, and wall kicks. 
pub struct GameConfig {
    pub board: BoardConfig,
    pub tetrominoes: TetrominoTable,
    pub wall_kicks: KickTable 
}

pub type KickTable = HashMap<KickType, KickOffsets>; 

impl GameConfig {
    pub fn new(board: BoardConfig, tetrominoes: TetrominoTable, wall_kicks: KickTable) -> Self {
        GameConfig{board, tetrominoes, wall_kicks}
    }

    /// Returns the information about the piece corresponding to the specified `piece_name`.
    pub fn piece(&self, piece_name: &str) -> &Tetromino {
        &self.tetrominoes[piece_name]
    }

    /// Returns the wall kick table for the specified  `piece`.
    pub fn kicks_for(&self, piece_name: &str) -> &KickOffsets {
        &self.wall_kicks[&self.piece(piece_name).wall_kick]
    }
}

/// Enumerates all of the possible input moves that a 
/// player can take during a Tetris game. 
/// 
/// Refer to project README for the semantics of move types.
#[derive(Debug, Clone, Copy)]
pub enum Move {
    C,
    W,
    L,
    R,
    D,
    H,
    E,
}

impl FromStr for Move {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "C" => Ok(Self::C),
            "W" => Ok(Self::W),
            "L" => Ok(Self::L),
            "R" => Ok(Self::R),
            "D" => Ok(Self::D),
            "H" => Ok(Self::H),
            "E" => Ok(Self::E),
            _ => Err(format!("Invalid move: {}", s)),
        }
    }
}

/// One line of pending garbage waiting in a player's queue.
///
/// The hole column isn't stored; it's rolled when the garbage is applied.
///
/// # Fields
/// * `timer` - Frames until this line can land. i32 so it can go below 0 safely
///   (timers keep counting down on frames where the player doesn't lock a piece).
/// * `block` - Id of the tick this line was sent on. Lines sent on the same tick
///   share a block id and get the same hole column.
#[derive(Debug, Clone, Copy)]
pub struct GarbageLine {
    pub timer: i32,
    pub block: usize,
}

/// Contains the main logic that updates the GameBoard on each frame based on user input
/// according to the rules in the project README.
/// 
/// # Fields 
/// * `board` - The current state of the game 
/// * `randomizer` - A bag of pieces that generates pieces randomly without replacement
/// * `parser` - An file input parser to read commands and config settings
/// * `last_lock` - a record on whether a piece locked this frame, if so, set to the number of lines cleared as a result
/// * `frame_count` - The number of frames since the currently falling piece has been updated.
/// * `garbage_queue` - Garbage sent to this player that hasn't landed yet, oldest at the front.
/// * `garbage_rng` - This player's own RNG for picking garbage hole columns. Lives for the
///   whole game so each block gets the next value in the sequence.
pub struct GameEngine {
    pub board: GameBoard,
    pub randomizer: BagRandomizer<Tetromino>,
    pub game_config: GameConfig,
    pub last_lock: Option<usize>,
    frame_count: u8,
    pub garbage_queue: VecDeque<GarbageLine>,
    pub garbage_rng: RngAlgorithm,
}


impl GameEngine  {
    // Instantiates a parser, gameboard, randomizer_bag
    pub fn new(file_name: &str) -> Self{
        let game_config = GameConfig::new(fetch_board_config(), fetch_tetrominoes(), fetch_wall_kicks()); 
        Self::from_config(game_config)
    }

    pub fn new_with_seed(_file_name: &str, seed: [u8; 16]) -> Self{
        let mut game_config = GameConfig::new(fetch_board_config(), fetch_tetrominoes(), fetch_wall_kicks());
        game_config.board.random_seed = seed;
        Self::from_config(game_config)
    }

    fn from_config(game_config: GameConfig) -> Self{
        let width = game_config.board.width;
        let height = game_config.board.height;

        let randomizer = BagRandomizer::from_parts(Self::make_bag(&game_config).into_iter(), game_config.board.random_seed);

        // Separate RNG just for garbage holes, seeded with the same config seed.
        let garbage_rng = RngAlgorithm::from_seed(game_config.board.random_seed);

        Self {
            // cur() returns &Shape; clone it to get an owned Shape. Spawn at col 4, row 20.
            // height + 4: extra hidden rows above the visible board for spawning.
            board: GameBoard::new(Piece::new(randomizer.cur().clone(), Point(INIT_X, INIT_Y)), game_config.board.random_seed, width, height),
            randomizer: randomizer, 
            game_config: game_config,
            last_lock: None,
            frame_count: 0,
            garbage_queue: VecDeque::new(),
            garbage_rng,
        }

    }

    // Returns the a vector of Tetrominoes which is the bag we shuffle through in our game engine
    pub fn make_bag(game_config: &GameConfig) -> Vec<Tetromino> {
        let mut bag = Vec::new(); 
        
        bag.push(game_config.tetrominoes["i"].clone()); 
        bag.push(game_config.tetrominoes["j"].clone()); 
        bag.push(game_config.tetrominoes["l"].clone()); 
        bag.push(game_config.tetrominoes["o"].clone()); 
        bag.push(game_config.tetrominoes["s"].clone()); 
        bag.push(game_config.tetrominoes["t"].clone()); 
        bag.push(game_config.tetrominoes["z"].clone()); 
        
        bag
    }

    /// Takes in a command from user (or a E/NULL command) for the current frame 
    /// and updates the game board according to the rules of Tetris. These rules 
    /// are specified in the project README in Part 1.  
    /// 
    /// # Arguments
    /// 
    /// * `cmd` - The Move command for the current frame
    pub fn advance_frame(&mut self, cmd: Move){
        self.last_lock = None;
        if self.board.is_terminated(){
            return; 
        }
        
        // The "D" command can temporarily decrease gravity by a set amount! 
        let mut gravity_decrease = 0; 
        
        match cmd{
            Move::C => {
                self.board.rotate_piece(RotationCmd::C, &self.game_config.wall_kicks);
            }
            Move::W => {
                self.board.rotate_piece(RotationCmd::W, &self.game_config.wall_kicks);
            } 
            Move::L => {
                self.board.move_left();
            } 
            Move::R => {
                self.board.move_right();
            }
            Move::D => {
                gravity_decrease = self.game_config.board.gravity_decrease; 
            }, 
            Move::H => {
                self.board.hard_down();
                
                self.randomizer.next();
                let shape = self.randomizer.cur().clone(); 

                self.last_lock = Some(self.board.lock_piece(Piece::new(shape, Point(INIT_X, INIT_Y))));
                self.frame_count = 0; 
                return; 
            }
            Move::E => ()
        }; 

        // Forcefully move down a row.
        self.frame_count += 1; 
        if self.board.can_move_down() && self.frame_count >= self.game_config.board.gravity - gravity_decrease {
            self.board.move_down(); 
            self.frame_count = 0;
        }
        else if !self.board.can_move_down() && self.frame_count >= self.game_config.board.lock_delay {
            self.randomizer.next(); 
            let shape = self.randomizer.cur().clone(); 

            // May terminate game if the piece goes over top row
            self.last_lock = Some(self.board.lock_piece(Piece::new(shape, Point(INIT_X, INIT_Y))));
            self.frame_count = 0;
        }
    }

    /// Read-only access to the underlying game board (used by bot tests to
    /// build a `BoardState` and to check whether the game is over).
    pub fn board(&self) -> &GameBoard {
        &self.board
    }

    /// Returns the serialization of the current board state.
    pub fn board_state(&self) -> String{
        self.board.serialize()
    }
}

/// Advances every player by one frame, then exchanges and applies garbage
/// Shared by players and bots alike
///
/// # Arguments
/// * `engines` - One engine per player (index 0 = player 1).
/// * `moves` - This frame's move for each player; `None` = that player doesn't advance
///   (e.g. their input file ran out).
/// * `frame` - The current frame number, used as the garbage block id.
pub fn advance_multiplayer_frame(engines: &mut [GameEngine], moves: &[Option<Move>], frame: usize) {
    for (engine, command) in engines.iter_mut().zip(moves) {
        if let Some(command) = command {
            engine.advance_frame(*command);
        }
    }

    // queue sizes before this frame, and how much each player sends
    let pending = [engines[0].garbage_queue.len(), engines[1].garbage_queue.len()];
    let sent = [
        engines[0].last_lock.unwrap_or(0).saturating_sub(1), // doesnt underflow if 0, thx to saturating_sub call
        engines[1].last_lock.unwrap_or(0).saturating_sub(1),
    ];

    // cancel your own oldest pending garbage first, send the rest
    for sender in 0..2 {
        let receiver = 1 - sender; // if sender is 0, then reciever is 1 vice versa
        let cancelled = sent[sender].min(pending[sender]);
        engines[sender].garbage_queue.drain(..cancelled);

        let timer = engines[receiver].game_config.board.garbage_queue_time;
        let block = frame ; // same frame = same hole
        for _ in 0..(sent[sender] - cancelled) {
            engines[receiver].garbage_queue.push_back(GarbageLine { timer/* timer is init to whtv is in game.config */, block });
        }
    }

    for engine in engines.iter_mut() {
        // only on a lock; apply ready blocks oldest first, one hole per block
        if engine.last_lock.is_some() && !engine.board.is_over {
            while let Some(front) = engine.garbage_queue.front().copied() { // runs once per frame group, ie. groups that are ready to go where a group is all the garbage lines queued on the same frame
                if front.timer > 0 {  // we do not add yet
                    break;
                }
                let mut rows = 0;
                while engine.garbage_queue.front().is_some_and(|line| line.block == front.block) { // compare which frame the consecutive blocks were added, continue until they do not equal
                    engine.garbage_queue.pop_front();
                    rows += 1;
                }
                // applying garbage handled inside apply_garbage (sets is_over)
                engine.board.apply_garbage(rows, &mut engine.garbage_rng);
            }
        }
        // every pending line gets one frame closer
        for line in engine.garbage_queue.iter_mut() {
            line.timer -= 1;
        }
    }
}

// -1 means still going, 0 means draw, 1 means player 1 win, 2 means player 2 win
pub fn check_multiplayer_over(engines: &mut[GameEngine; 2]) -> i8{
    let mut result = 0; 

    if engines[0].board().is_over && engines[1].board().is_over{
        return 0; 
    }

    if !engines[0].board().is_over && engines[1].board().is_over{
        return 1;
    }

    if engines[0].board().is_over && !engines[1].board().is_over{
        return 2; 
    }

    return -1; 
}
