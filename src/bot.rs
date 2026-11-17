use crate::game_board::GameBoard;
use crate::game_engine::{Move, KickTable};
use crate::piece::{Piece, RotationCmd};
use std::collections::VecDeque;
use std::sync::{Mutex, mpsc};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// A single Node to search in our tree, which has a board, and a depth, so we can record how deep to go
#[derive(Clone)]
struct Node {
    board: GameBoard,      // locked cells after the placements so far
    depth: usize,          // how many pieces have been placed to get here
    move_sequence: Vec<Move>, // the keys/ctrl sequence we would press, to start to the path down to this node. Ev
}
pub enum TetrominoType {
    I, J, L, O, S, Z, T
}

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
fn placements(board: &GameBoard, next_piece: &Piece, kicks: &KickTable) -> Vec<(GameBoard, Vec<Move>)> {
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
        let mut rotated = board.clone(); // copy the board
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

    if results.len() > depth{
        // Compute score for each produced board 
        // Stop thread 
    }
    else{
        // Push everything we did to the work queue, loop back
    }


    return results;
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

    // finished boards go here to get scored
    // eval_sender is how we send a finished board, we can have several
    // eval_reciever is how we recieve the finished boards, only 1, so a mutex aorund it
    let (eval_sender, eval_reciever) = mpsc::channel::<Node>();
    let eval_reciever = Mutex::new(eval_reciever); // a receiver can't be shared between threads, so wrap it

    // start the processes, by putting the first board into the queue
    let pending = Mutex::new(0usize); // boards waiting or being worked on
    *pending.lock().unwrap() += 1;   // count the root

    work_queue.lock().unwrap().push_back(Node {
        board: root.clone(),
        depth: 0,
        move_sequence: vec![],
    });

    
    // So far, find_best_sequence sets up the work queue, a counter for the number of boards being worked on
    // best; to keep track of the best board found so far
    // evaluation pipe with eval_sender and eval_receiver
    // put the starting board inqueue
    // TODO HERE
    // Start threads that build the tree from queue
    // Start threads that score the boards and keep the best
    // Make the bot use that answer to press keys.
}
    // TODO 
    /// WORK THREADS: BUILD THE TREE
    // EVAL THREAD, SCORE EACH NODE IN THE TREE
    // BOT SEARCH METHOD, i.e get_move()
