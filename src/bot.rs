use crate::game_board::GameBoard;
use crate::game_engine::{Move, KickTable};
use crate::piece::{Piece, RotationCmd};
use std::collections::VecDeque;
use std::sync::{Mutex};
use std::thread;
use crate::parser::{fetch_board_config, fetch_tetrominoes, fetch_wall_kicks};
use crate::piece::{Tetromino, Point};
use crate::randomizer::BagRandomizer;
use crate::game_engine::{TetrominoTable, GameConfig, GameEngine};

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

#[derive(Clone, Copy)]
pub enum CellState {
    Filled, Empty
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


// pub trait SinglePlayerBot {
//     /// Create a new bot given the path to the resources dir.
//     fn new(config: &Path) -> Self;

//     /// Gets an action to perform based on the board state. This should be called
//     /// every frame.
//     fn get_move(&self) -> TetrisAction;

//     /// Updates the current bot state assuming the player plays a given action.
//     /// If the bot is playing, this will likely be the result of
//     /// `bot.get_move()`.
//     fn update_with(&mut self, action: TetrisAction);
// }


pub trait SinglePlayerBot {
    /// Create a new bot.
    fn new() -> Self;

    /// Gets an action to perform based on the board state. This should be called
    /// every frame.
    fn get_move(&mut self, board_state: &BoardState) -> TetrisAction;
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
fn placements(node: &Node, next_piece: &Piece, kicks: &KickTable, max_depth: usize) -> Vec<Node> {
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
            Some(node.board.cost()) 
        } else { 
            None 
        };

        children.push(Node { board, depth, move_sequence, score });
    }
    return children;
}

// search max_depth pieces ahead and returns the move_sequence to play 
pub fn find_best_sequence(root: &GameBoard, next_pieces_list: &[Piece], kicks: &KickTable, max_depth: usize, num_workers: usize) -> Option<Vec<Move>> {
    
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
                    for child in placements(&node, next_piece, kicks, max_depth) {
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

const SEARCH_DEPTH: usize = 2; // how many moves ahead to look
const NUM_WORKERS: usize = 4;  // number of threads

pub struct TreeSearchBot {
    tetrominoes: TetrominoTable,  // need a copy of tetromino table and kicktable
    kicks: KickTable,                     
    randomizer: BagRandomizer<Tetromino>, // need to have our own copy of the bag to know the upcoming pieces
    planned_keys: VecDeque<Move>,         // keys to press for curpiece
}

// Need a translation method, between our own move types and pieces and the given codes types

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

impl TreeSearchBot {
    // need some sort of method, that takes that gameboard struct they give us, and convert it into our representation
    fn game_board_from_state(&self, state: &BoardState) -> GameBoard {
        let cur_tetromino = self.tetrominoes[piece_name(&state.tetromino)].clone();
        let origin_point = Point(state.tetromino_col as i32, state.tetromino_row as i32);
        let mut piece = Piece::new(cur_tetromino, origin_point);
        piece.current_rotation = state.tetromino_rotation as u8;

        let mut cur_game_board = GameBoard::new(piece, 10, 20); // Default filled with zeros
        for row in 0..20 {
            for col in 0..10 {
                if let CellState::Filled = state.board[row][col] {
                    cur_game_board.game_matrix[row][col] = 1;
                }
            }
        }
        return cur_game_board

    }
    // need a method that lets us call the game_board_from_state, run find_best_seq, return the erm key. Check if our board is still up to date

    /// Runs the search and saves the winning keys into planned_keys
    fn plan_upcoming_moves(&mut self, state: &BoardState) {
        let board = self.game_board_from_state(state);

        // is our bag copy still matching the real game?
        let is_upto_date = *self.randomizer.cur() == self.tetrominoes[piece_name(&state.tetromino)];

        // buildthe next_pieces_list: [current, next, next-next, ...]
        let mut next_pieces_list = vec![board.current_piece.clone()];
        let mut peek = self.randomizer.clone(); // clone so peeking doesn't move the real one
        for _ in 0..SEARCH_DEPTH {
            peek.next();
            // Push the next piece ot the list at the spawnpoint
            next_pieces_list.push(Piece::new(peek.cur().clone(), Point(4, 20))); 
        }

        // out of date = our guesses about upcoming pieces are wrong, so only look 1 deep
        let depth = if is_upto_date { SEARCH_DEPTH } else { 1 };

        match find_best_sequence(&board, &next_pieces_list, &self.kicks, depth, NUM_WORKERS) {
            Some(keys) => self.planned_keys = keys.into_iter().collect(),
            None => self.planned_keys = VecDeque::from([Move::H]), // everything was invalid, everything hit the top, so just drop it cannot do anything else
        }
    }
}

impl SinglePlayerBot for TreeSearchBot {
    fn new() -> Self {
        let game_config = GameConfig::new(fetch_board_config(), fetch_tetrominoes(), fetch_wall_kicks());

        // same bag as the game, built by the game's own function
        let bag = GameEngine::make_bag(&game_config);
        let randomizer = BagRandomizer::from_parts(bag.into_iter(), game_config.board.random_seed);

        TreeSearchBot { // Build the bot, based on the game_config 
            tetrominoes: game_config.tetrominoes,
            kicks: game_config.wall_kicks,
            randomizer,
            planned_keys: VecDeque::new(),
        }
    }

    // Runs every frame
    // If there are no keys/moves left a new piece showed up so redo the search, fillup planned_keys
    // Take the key of the front of planned_keys, that is our cur move
    // if empty somehow use H
    // If the key is H, then also increment the randomizer bag, as we need the next piece.
    // return as the spec defiend tetrisAction

    fn get_move(&mut self, board_state: &BoardState) -> TetrisAction {
        // if we're out of keys -> a new piece just spawned, so search for a move_seq
        if self.planned_keys.is_empty() {
            self.plan_upcoming_moves(board_state);
        }

        // press the next key in  plan_upcoming_moves
        let key = self.planned_keys.pop_front().unwrap_or(Move::H);

        if let Move::H = key { // need to go to the next piece if it was H, as H locks our piece
            self.randomizer.next();
        }
        return to_action(key);
    }
}