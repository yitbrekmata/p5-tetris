use crate::game_board::{GameBoard, BotScoring};
use crate::game_engine::{Move, KickTable, BoardConfig};
use crate::piece::{Piece, RotationCmd};
use crate::randomizer::RngAlgorithm;
use rand::{Rng, SeedableRng};           // gives from_seed() and the Seed type
use std::collections::VecDeque;
use std::sync::{Mutex};
use std::thread;
use crate::piece::Point;
use crate::parser::fetch_board_config;
use std::path::Path;
use crate::game_engine::{GameEngine, advance_multiplayer_frame};
use std::str::FromStr;
use std::io;
use std::io::{Error, ErrorKind, Result};

/// A single Node to search in our tree, which has a board, and a depth, so we can record how deep to go
#[derive(Clone)]
struct Node {
    board: GameBoard,      // locked cells after the placements so far
    depth: usize,          // how many pieces have been placed to get here
    score: Option<i32>,
    move_sequence: Vec<Move>, // the keys/ctrl sequence we would press, to start to the path down to this node. Ev
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TetrominoType {
    I, J, L, O, S, Z, T
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TetrisAction {
    C, W, L, R, D, H, E
}

impl FromStr for TetrisAction {
    type Err = io::Error;

    fn from_str(s: &str) -> io::Result<Self> {
        match s {
            "C" => Ok(TetrisAction::C),
            "W" => Ok(TetrisAction::W),
            "L" => Ok(TetrisAction::L),
            "R" => Ok(TetrisAction::R),
            "D" => Ok(TetrisAction::D),
            "H" => Ok(TetrisAction::H),
            "E" => Ok(TetrisAction::E),
            other => Err(Error::new(
                ErrorKind::InvalidData,
                format!("unknown action: {other}"),
            )),
        }
    }
}

const ALL_ACTIONS: [TetrisAction; 7] = [
    TetrisAction::C,
    TetrisAction::W,
    TetrisAction::L,
    TetrisAction::R,
    TetrisAction::D,
    TetrisAction::H,
    TetrisAction::E,
];
// Soley for the random bot

#[derive(Clone, Copy)]
pub enum CellState {
    Filled, Empty
}

/// Which flavor of tree-search bot to run. Each type picks its own cost function and search depth.
/// To add a new bot: add a variant here, then add a match arm in `depth()` and `cost()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TreeSearchBotType {
    BasicGoodBot,
    DeepGoodBot,

    BasicAllRounder,
    DeepAllRounder,

    BasicLineHunter,
    DeepLineHunter,

    BasicSurvivor,
    DeepSurvivor,
}

/// The two search depths a bot can use
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SearchDepth {
    Basic,
    Deep,
}

impl SearchDepth {
    fn value(self) -> usize {
        match self {
            SearchDepth::Basic => SEARCH_DEPTH_BASIC,
            SearchDepth::Deep => SEARCH_DEPTH_DEEP,
        }
    }
}

impl TreeSearchBotType {
    /// How deep this bot type searches (pick Basic or Deep per bot)
    fn depth(self) -> usize {
        let depth = match self {
            TreeSearchBotType::BasicGoodBot => SearchDepth::Basic,
            TreeSearchBotType::DeepGoodBot => SearchDepth::Deep,

            TreeSearchBotType::BasicAllRounder => SearchDepth::Basic,
            TreeSearchBotType::DeepAllRounder => SearchDepth::Deep,

            TreeSearchBotType::BasicLineHunter => SearchDepth::Basic,
            TreeSearchBotType::DeepLineHunter => SearchDepth::Deep,

            TreeSearchBotType::BasicSurvivor => SearchDepth::Basic,
            TreeSearchBotType::DeepSurvivor => SearchDepth::Deep,
        };
        depth.value()
    }

    /// The cost function this bot type uses to score a board (lower = better)
    fn cost(self, board: &GameBoard) -> i32 {
        let scoring = match self {
            TreeSearchBotType::BasicGoodBot => BotScoring::Classic,
            TreeSearchBotType::DeepGoodBot => BotScoring::Classic,

            TreeSearchBotType::BasicAllRounder => BotScoring::Balanced,
            TreeSearchBotType::DeepAllRounder => BotScoring::Balanced,

            TreeSearchBotType::BasicLineHunter => BotScoring::TetrisBuilder,
            TreeSearchBotType::DeepLineHunter => BotScoring::TetrisBuilder,

            TreeSearchBotType::BasicSurvivor => BotScoring::Survivor,
            TreeSearchBotType::DeepSurvivor => BotScoring::Survivor,
        };
        board.cost(&scoring.weights())
    }
}

pub struct BoardState {
    pub tetromino_row: usize,
    pub tetromino_col: usize,
    pub tetromino_rotation: usize,
    pub tetromino: TetrominoType,
    pub board: [[CellState; 10]; 20],
}



// SHEHROZE: You need to implement this as it is. Please update! 
// I think we can start the bot with an empty board and as it makes moves it just updates
// its own internal board state? Not sure how they want it implemented but I think we need it 
// to pass their autograder. Added that bit in tests/bot_test.rs. 


pub trait SinglePlayerBot {
    /// Create a new bot given the path to the resources dir.
    fn new(config: &Path) -> Self;

    /// Gets an action to perform based on the board state. This should be called
    /// every frame.
    fn get_move(&self) -> TetrisAction;

    /// Updates the current bot state assuming the player plays a given action.
    /// If the bot is playing, this will likely be the result of
    /// `bot.get_move()`.
    fn update_with(&mut self, action: TetrisAction);
}

pub trait MultiPlayerBot {
    /// Create a new bot given the path to the resources dir.
    fn new(config: &Path) -> Self;

    fn start_game(&mut self, player_id: u8, seed: [u8; 16]);

    /// Gets an action to perform based on the board state. This should be called
    /// every frame.
    fn get_move(&self) -> TetrisAction;

    /// Updates the current bot state assuming the player plays a given action.
    /// `p_actions[i]` is the action taken by player `i`. This should be called
    /// every frame.
    fn update_with(&mut self, p_actions: &[TetrisAction]);
}

/// Hard drops the piece, locks it, and returns the new board, also returns the keys/move sequence to get there
/// Returns None if the game is over, -> we are above row 20
/// move_sequence: list of moves pressed so far, to get to this sequence. 
fn drop_and_lock(mut board: GameBoard, mut move_sequence: Vec<Move>, next_piece: &Piece) -> Option<(GameBoard, Vec<Move>)> {
    board.hard_down();
    move_sequence.push(Move::H);
    board.lock_piece(next_piece.clone()); // next_piece becomes the new current piece, as we are expected to update it
    if board.is_over {
        return None;
    }
    Some((board, move_sequence))
}

/// return a list of {board, move_sequences}, where the list contains every possible combination of rotation and posistion
/// Only does rotations, slide/move, and harddrops. We don't do the realyl fancy moves (i.e a t-spin)
/// bot_type decides which cost function scores the leaf boards
fn placements(node: &Node, next_piece: &Piece, kicks: &KickTable, max_depth: usize, bot_type: TreeSearchBotType) -> Vec<Node> {
    // Pop from work queue? 
    let mut results = Vec::new();

    let rotation_options = [
        vec![],                 // no keys
        vec![Move::C],          // R: once cw
        vec![Move::C, Move::C], // 2: twice cw
        vec![Move::W],          // L: one ccw
    ];

    for rotation_keys in rotation_options { // go through every possible rotation potion
        // 1. rotate a copy of the board's piece
        let mut rotated = node.board.clone(); // copy the board
        let mut ok = true;
        for key in &rotation_keys {
            let cmd = match key { // have to convert moves to rotation command
                Move::C => RotationCmd::C,
                _ => RotationCmd::W,
            };
            if !rotated.rotate_piece(cmd, kicks) { // Check if the rotation actually happened
                ok = false; // rotation was blocked, skip this option
            }
        }

        if !ok {
            continue; // skip b/c rotation was blocked
        }

        // for all of these combinations, we pass in rotated.CLONE()

        // drop straight down from spawnpoint, so we don't move it
        if let Some(r) = drop_and_lock(rotated.clone(), rotation_keys.clone(), next_piece) {
            results.push(r);
        }

        // slide left one stpe at a time, and lock it each iteration
        let mut left = rotated.clone();
        let mut left_keys = rotation_keys.clone(); // how we record the sequence
        while left.move_left() {
            left_keys.push(Move::L);
            if let Some(cur_combination) = drop_and_lock(left.clone(), left_keys.clone(), next_piece) {
                results.push(cur_combination);
            }
        }

        //  same thing going right this time though
        let mut right = rotated.clone();
        let mut right_keys = rotation_keys.clone();
        while right.move_right() {
            right_keys.push(Move::R);
            if let Some(cur_combination) = drop_and_lock(right.clone(), right_keys.clone(), next_piece) {
                results.push(cur_combination);
            }
        }
    }

    let mut children = Vec::new(); // Vector of all the children nodes of root
    for (board, keys) in results { // iterate through every board in results
        let depth = node.depth + 1; // the depth is 1 plus node.depth

        // first level/row of nodes just copies the root nodes, lower level nodes hsould just copy the parents keys
        let move_sequence = 
        if node.depth == 0 {
            keys 
        } else { 
            node.move_sequence.clone() 
        };

        // only calc the score if the depth is what we want, no need to calculate it prematurely
        let score = if depth == max_depth { 
            Some(bot_type.cost(&board)) // cost function depends on the bot type
        } else { 
            None 
        };

        children.push(Node { board, depth, move_sequence, score });
    }
    return children;
}

// search max_depth pieces ahead and returns the move_sequence to play 
// max_depth and the cost function both come from bot_type
pub fn find_best_sequence(root: &GameBoard, next_pieces_list: &[Piece], kicks: &KickTable, bot_type: TreeSearchBotType, num_workers: usize) -> Option<Vec<Move>> {
    let max_depth = bot_type.depth();
    
    // a priotity queue preotected by a mutex, lock makes sure only one thread can acesss at once
    let work_queue: Mutex<VecDeque<Node>> = Mutex::new(VecDeque::new());
    // Add root state to work queue

    // Initialize threads to run `placements`

    // Wait until all threads are done processing the queue (until depth is achieved)

    // Return best scoring board

    // best : {score, move_Sequence} , lower score is better
    let best: Mutex<Option<(i32, Vec<Move>)>> = Mutex::new(None);

    // start the processes, by putting the first board into the queue
    let pending = Mutex::new(0usize); // boards waiting or being worked on
    *pending.lock().unwrap() += 1;   // count the root

    work_queue.lock().unwrap().push_back(Node {
        board: root.clone(),
        depth: 0,
        score: None,
        move_sequence: vec![],
    });
    
    // So far, find_best_sequence sets up the work queue, a counter for the number of boards being worked on
    // best; to keep track of the best board found so far
    // put the starting board inqueue

    // Start threads that build the tree from queue, and score the boards and keep the best
    thread::scope(|s| { // How we borrow local vars, kinda like thread manager
        for _ in 0..num_workers {
            // give each thread a pointer to the shared resources
            let work_queue = &work_queue;
            let pending = &pending;
            let best: &Mutex<Option<(i32, Vec<Move>)>> = &best;

            s.spawn(move || { // where a thread is created
                loop {
                    // step1 - grab a node from the queue.
                    let node = work_queue.lock().unwrap().pop_front();

                    let node = match node {
                        Some(n) => n,
                        None => {
                            // The queue is empty, and if nobody is working we're done so break
                            if *pending.lock().unwrap() == 0 {
                                break;
                            }
                            thread::yield_now(); // someone's still working, check again, i.e it is about to push its children so we will have work on the future
                            continue;
                        }
                    };

                    // s2. make its children
                    let next_piece = &next_pieces_list[node.depth + 1];
                    for child in placements(&node, next_piece, kicks, max_depth, bot_type) {
                        match child.score {
                            // 3a. check if the depth is enough, if it is, lets look at the score and see if it is better than best
                            Some(cur_score) => {
                                let mut best = best.lock().unwrap();
                                let is_better = match &*best {
                                    None => true,                                      // nothing saved yet
                                    Some((best_score, _)) => cur_score < *best_score, // lower = better
                                };

                                if is_better {
                                    *best = Some((cur_score, child.move_sequence)); // unwrap the mutex and set best = cur score
                                }
                            }
                            // not deep enough yet, push it back into the queue
                            None => {
                                *pending.lock().unwrap() += 1; // count  before adding it
                                work_queue.lock().unwrap().push_back(child);
                            }
                        }
                    }

                    // we are done with this node now
                    *pending.lock().unwrap() -= 1;
                }
            });
        }
    }); // WAIT TILL ALL THREADS ARE DONE

    // return the keys/sequence of the best out of it's mutex, do need to check if it is NONE
    match best.into_inner().unwrap() {
        Some((_, move_sequence)) => Some(move_sequence),
        None => None,
    }
}

const SEARCH_DEPTH_BASIC: usize = 2; // how many moves ahead to look for basic bot
const SEARCH_DEPTH_DEEP: usize = 3;  // how many moves ahead to look for deep bot
const NUM_WORKERS: usize = 4;  // number of threads

pub struct TreeSearchBot {
    engine: GameEngine, // bot's own copy of the game, now includes board, randimbag, kicktable
    planned_keys: VecDeque<Move>, // keys to press for curpiece
    bot_type: TreeSearchBotType,  // decides cost function + search depth
}

pub struct MultiTreeSearchBot {
    resources: String,
    player_id: usize,
    engines: Vec<GameEngine>,     // one copy of the game per player
    frame: usize,                 // used as the garbage block id
    planned_keys: VecDeque<Move>,
    bot_type: TreeSearchBotType,  // decides cost function + search depth
}

#[derive(Clone)]
pub struct MultiRandomBot { // bot that just does the random move....
    rng: RngAlgorithm,         // rng it uses to make a sill move
    next_action: TetrisAction, // piece it moves
}

// Need a translation method, between our own move types and pieces and the given codes types


// convert a TetrisAction THEIR TYPE to our own representation; Move type
pub fn to_move(action: TetrisAction) -> Move {
    let to_return = match action {
        TetrisAction::C => Move::C,
        TetrisAction::W => Move::W,
        TetrisAction::L => Move::L,
        TetrisAction::R => Move::R,
        TetrisAction::D => Move::D,
        TetrisAction::H => Move::H,
        TetrisAction::E => Move::E,
    };
    return to_return;
}


// TetrominoType converted to the name our piece table uses
fn piece_name(tetris_piece: &TetrominoType) -> &'static str {
    let to_return = match tetris_piece {
        TetrominoType::I => "i",
        TetrominoType::J => "j",
        TetrominoType::L => "l",
        TetrominoType::O => "o",
        TetrominoType::S => "s",
        TetrominoType::T => "t",
        TetrominoType::Z => "z",
    };
    return to_return;
}

// convert an enum Move type (our representation) to a TetrisAction
fn to_action(move_cmd: Move) -> TetrisAction {
    let to_return = match move_cmd {
        Move::C => TetrisAction::C,
        Move::W => TetrisAction::W,
        Move::L => TetrisAction::L,
        Move::R => TetrisAction::R,
        Move::D => TetrisAction::D,
        Move::H => TetrisAction::H,
        Move::E => TetrisAction::E,
    };
    return to_return;
}

/// Runs the tree search on `engine`'s current board and returns the keys to press
/// for the current piece. Shared by the single-player and multiplayer bots.
fn plan_for(engine: &GameEngine, bot_type: TreeSearchBotType) -> VecDeque<Move> {
    let board = &engine.board;
    let search_depth = bot_type.depth();

    // buildthe next_pieces_list: [current, next, next-next, ...]
    let mut next_pieces_list = vec![board.current_piece.clone()];
    let mut peek = engine.randomizer.clone(); // clone so peeking doesn't move the real one
    for _ in 0..search_depth {
        peek.next();
        // Push the next piece ot the list at the spawnpoint
        next_pieces_list.push(Piece::new(peek.cur().clone(), Point(4, 20)));
    }

    match find_best_sequence(board, &next_pieces_list, &engine.game_config.wall_kicks, bot_type, NUM_WORKERS) {
        Some(keys) => keys.into_iter().collect(),
        None => VecDeque::from([Move::H]), // everything was invalid, everything hit the top, so just drop it cannot do anything else
    }
}


impl TreeSearchBot {
    // need some sort of method, that takes that gameboard struct they give us, and convert it into our representation
    // fn game_board_from_state(&self, state: &BoardState) -> GameBoard {
    //     let cur_tetromino = self.tetrominoes[piece_name(&state.tetromino)].clone();
    //     let origin_point = Point(state.tetromino_col as i32, state.tetromino_row as i32);
    //     let mut piece = Piece::new(cur_tetromino, origin_point);
    //     piece.current_rotation = state.tetromino_rotation as u8;

    //     let mut cur_game_board = GameBoard::new(piece, 10, 20); // Default filled with zeros
    //     for row in 0..20 {
    //         for col in 0..10 {
    //             if let CellState::Filled = state.board[row][col] {
    //                 cur_game_board.game_matrix[row][col] = 1;
    //             }
    //         }
    //     }
    //     return cur_game_board

    // }
    // need a method that lets us call the game_board_from_state, run find_best_seq, return the erm key. Check if our board is still up to date

    /// Runs the search and saves the winning keys into planned_keys
    fn plan_upcoming_moves(&mut self) {
        self.planned_keys = plan_for(&self.engine, self.bot_type);
    }

    /// Create a single-player bot of a specific type. `SinglePlayerBot::new` uses BasicGoodBot.
    pub fn with_type(config: &Path, bot_type: TreeSearchBotType) -> Self {
        let engine = GameEngine::new(config.to_str().unwrap());
        let mut bot_to_return = TreeSearchBot { engine, planned_keys: VecDeque::new(), bot_type };
        bot_to_return.plan_upcoming_moves();
        bot_to_return
    }
}

impl MultiTreeSearchBot {
    /// Create a multiplayer bot of a specific type. `MultiPlayerBot::new` uses BasicGoodBot.
    pub fn with_type(config: &Path, bot_type: TreeSearchBotType) -> Self {
        let config = config.to_str().unwrap();
        let engines = vec![GameEngine::new(config), GameEngine::new(config)];

        let planned_keys: VecDeque<Move> = plan_for(&engines[0], bot_type); // plan the first piece right away
        MultiTreeSearchBot { resources: config.to_string(), player_id: 0, engines, frame: 0, planned_keys, bot_type }
    }
}

impl MultiRandomBot {
    fn random_action(rng: &mut RngAlgorithm) -> TetrisAction {
        let index = rng.next_u32() as usize % ALL_ACTIONS.len();
        ALL_ACTIONS[index]
    }
}


// IDEA:
// Good bot uses tree search
// bad bot does random move
impl MultiPlayerBot for MultiTreeSearchBot {
    // The bot keeps its OWN copy of the whole 2-player game (both boards + garbage queues).
    // It never sees the real boards, only everyone's actions, so it replays them through
    // the same advance_multiplayer_frame the CLI uses to know what its board looks like.
    //
    fn new(config: &Path) -> Self {
        Self::with_type(config, TreeSearchBotType::BasicGoodBot)
    }

    fn start_game(&mut self, player_id: u8, seed: [u8; 16]){
        self.player_id = player_id as usize;
        self.engines = vec![GameEngine::new_with_seed(&self.resources, seed), GameEngine::new_with_seed(&self.resources, seed)];
        self.frame = 0;
        self.planned_keys = plan_for(&self.engines[self.player_id], self.bot_type);
    }

    // Runs every frame
    // If there are no keys/moves left a new piece showed up so redo the search, fillup planned_keys
    // Take the key of the front of planned_keys, that is our cur move
    // if empty somehow use H
    // If the key is H, then also increment the randomizer bag, as we need the next piece.
    // return as the spec defiend tetrisAction

    // Same as with single player bot
    fn get_move(&self) -> TetrisAction {
        match self.planned_keys.front() {
            Some(key) => to_action(*key),
            None => TetrisAction::H,
        }
    }

    fn update_with(&mut self, p_actions: &[TetrisAction]) { // refers to engine
        // ACTIONS to MOVES (Some = every player advances this frame)
        let moves: Vec<Option<Move>> = p_actions.iter()
                             .map(|&action| Some(to_move(action)))
                             .collect();

        // play the frame for BOTH players on our copy of the game, garbage included
        advance_multiplayer_frame(&mut self.engines, &moves, self.frame);
        self.frame += 1;

        // planned key? cross it off, otherwise delete the plan and make a new one bellow
        let my_action = p_actions[self.player_id];
        if self.planned_keys.front().map(|k| to_action(*k)) == Some(my_action) {
            self.planned_keys.pop_front();
        } else {
            self.planned_keys.clear();
        }

        // make a new plan, since a new piece showed up. Garbage only lands when a piece
        // locks, which is exactly when we replan, so the new plan sees any new garbage.
        if self.planned_keys.is_empty() && !self.engines[self.player_id].board.is_over {
            self.planned_keys = plan_for(&self.engines[self.player_id], self.bot_type);
        }
    }
}

impl MultiPlayerBot for MultiRandomBot {
    fn new(_config: &Path) -> Self {
        let _ = _config.to_str().unwrap(); // lowk not even used
        let board_config: BoardConfig = fetch_board_config();

        let mut rng = RngAlgorithm::from_seed(board_config.random_seed);
        
        let next_action = Self::random_action(&mut rng);
        MultiRandomBot { rng, next_action }
    }

    fn start_game(&mut self, _player_id: u8, seed: [u8; 16]){
        self.rng = RngAlgorithm::from_seed(seed);
        self.next_action = Self::random_action(&mut self.rng);
    }

    fn get_move(&self) -> TetrisAction {
        self.next_action
    }

    fn update_with(&mut self, _p_actions: &[TetrisAction]) {
        // The random bot doesn't care what anyone did; just roll a new action.
        self.next_action = Self::random_action(&mut self.rng);
    }
}

impl SinglePlayerBot for TreeSearchBot {
    fn new(config: &Path) -> Self {
        Self::with_type(config, TreeSearchBotType::BasicGoodBot)
    }

    // Runs every frame
    // If there are no keys/moves left a new piece showed up so redo the search, fillup planned_keys
    // Take the key of the front of planned_keys, that is our cur move
    // if empty somehow use H
    // If the key is H, then also increment the randomizer bag, as we need the next piece.
    // return as the spec defiend tetrisAction

    fn get_move(&self) -> TetrisAction {
        match self.planned_keys.front() {
            Some(key) => to_action(*key),
            None => TetrisAction::H,
        }
    }

    fn update_with(&mut self, action: TetrisAction) {
        self.engine.advance_frame(to_move(action)); // play it on our copy of the game

        // planned key? cross it off, otherwise delete the plan and make a new one bellow
        if self.planned_keys.front().map(|k| to_action(*k)) == Some(action) {
            self.planned_keys.pop_front();
        } else {
            self.planned_keys.clear();
        }

        // make a new plan, since a new piece showed up
        if self.planned_keys.is_empty() && !self.engine.board.is_over {
            self.plan_upcoming_moves();
        }
    }
    
}
