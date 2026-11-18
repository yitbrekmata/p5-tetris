
use crate::game_board::GameBoard;
use crate::randomizer::BagRandomizer;
use crate::parser::{fetch_board_config, fetch_moves, fetch_tetrominoes, fetch_wall_kicks};
use crate::piece::{Piece, Tetromino, Point, KickType, KickOffsets};
use crate::piece::RotationCmd;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

/// Contains the main logic that updates the GameBoard on each frame based on user input 
/// according to the rules in the project README.
/// 
/// # Fields 
/// * `board` - The current state of the game 
/// * `randomizer` - A bag of pieces that generates pieces randomly without replacement
/// * `parser` - An file input parser to read commands and config settings
/// * `frame_count` - The number of frames since the currently falling piece has been updated. 
pub struct GameEngine {
    pub board: GameBoard, 
    pub randomizer: BagRandomizer<Tetromino>, 
    pub game_config: GameConfig, 
    frame_count: u8
}


impl GameEngine  {
    // Instantiates a parser, gameboard, randomizer_bag
    pub fn new(file_name: &str) -> Self{
        let game_config = GameConfig::new(fetch_board_config(), fetch_tetrominoes(), fetch_wall_kicks()); 

        let width = game_config.board.width;
        let height = game_config.board.height;

        let randomizer = BagRandomizer::from_parts(Self::make_bag(&game_config).into_iter(), game_config.board.random_seed);

        Self {
            // cur() returns &Shape; clone it to get an owned Shape. Spawn at col 4, row 20.
            // height + 4: extra hidden rows above the visible board for spawning.
            board: GameBoard::new(Piece::new(randomizer.cur().clone(), Point(INIT_X, INIT_Y)), width, height),
            randomizer: randomizer, 
            game_config: game_config,
            frame_count: 0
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

                self.board.lock_piece(Piece::new(shape, Point(INIT_X, INIT_Y)));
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
            self.board.lock_piece(Piece::new(shape, Point(INIT_X, INIT_Y)));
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