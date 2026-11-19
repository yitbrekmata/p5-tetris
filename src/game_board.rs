// import piece from here
use crate::piece::{Piece, Offset, NUM_CELLS};
use crate::game_engine::{Move, KickTable};
use crate::piece::{RotationCmd, KickType, KickOffsets, KickOffset};
use serde::{Deserialize, Serialize};
use crate::randomizer::RngAlgorithm;

//All similar imports as randomizer
use rand::seq::SliceRandom;      // gives Vec the .shuffle() method
use rand::{Rng, SeedableRng};           // gives from_seed() and the Seed type
use rand_xoshiro::Xoshiro128PlusPlus;



// Tunable weights for cost function
const HOLE_WEIGHT: usize = 5;
const FLATNESS_WEIGHT: usize = 1;
const HEIGHT_WEIGHT: usize = 2;

// Cut-off after push
const CUT_OFF_AFTER_PUSH: usize = 20;

/// Keeps track of the current 10x20 Tetris board state. 
/// 
/// Includes the currently falling piece, a matrix representation 
/// of locked pieces, and a flag that indicates if the game has ended. 
/// 
/// The board also exposes logic to move the currently falling piece, check if 
/// the game has ended, serialize the current board state, and check for game states. 
/// 
/// # Fields 
/// 
/// * `game_matrix` - The matrix representation of the game board. 
/// * `current_piece` - The currently falling piece.
/// * `is_over` - Flag indicating if game has ended (if there is a piece over the top row).
#[derive(Clone)]
pub struct GameBoard{
    pub game_matrix: Vec<Vec<u8>>, 
    pub current_piece: Piece,
    pub seed: <RngAlgorithm as SeedableRng>::Seed,
    pub is_over: bool
}

// Each grid in our game board can have three states (empty (0), locked block (1), or free block (2))

impl GameBoard {

    /// Initializes the game board. 
    /// 
    /// # Arguments 
    /// 
    /// * `first_piece` - The first falling piece of the game. 
    /// * `width` - Width of the board 
    /// * `height` - Height of the board
    /// 
    /// # Returns 
    /// 
    /// The newly initialized GameBoard with the specified configurations. 
    pub fn new(first_piece: Piece, seed: [u8; 16], width: usize, height: usize) -> Self {
        GameBoard {
            game_matrix: vec![vec![0u8; width]; height + 2], //10x22
            current_piece: first_piece,
            seed: seed,
            is_over: false,
        }
    }
    
    /// Checks if the specified row is full. 
    /// 
    /// # Arguments 
    /// * `row_idx` - The row to check for fullness 
    /// 
    /// Returns true if the row is filled, false otherwise. 
    pub fn is_filled(&self, row_idx: usize) -> bool {
        for col in 0..self.game_matrix[0].len() {
            if self.game_matrix[row_idx][col] != 1 { // All tiles in the row must be lcoked
                    return false;
            }
        }
        true
    }
    
    /// Locks the currently falling tetromino in place, removes rows that are made 
    /// to be full as a result of placement, and makes `next_piece` the new falling piece. 
    /// 
    /// # Arguments
    /// * `next_piece` - The next falling piece.
    /// 
    /// Returns how many lines were cleared as a result of the lock
    pub fn lock_piece(&mut self, next_piece: Piece) -> usize {
        let mut num_of_cleared_lines: usize = 0;

        // Fetches coordinates of the four cells current piece occupies
        // on the game board. Should be computed using origin and offset. 
        let cells = self.current_piece.cells();

        // We need to mark the cells of current piece as locked, check if a line has been filled, and go to next piece
        for i in 0..NUM_CELLS { // Mark the cells of current piece as locked
            let col = cells[i].0 as usize;
            let row = cells[i].1 as usize;
            self.game_matrix[row][col] = 1; // 1 signifies a locked piece
        }


        // I think spec said before you clear the lines, double check to make sure the next piece won't be going over all ready
        for i in 0..NUM_CELLS {
            if cells[i].1 >= 20 { 
                self.is_over = true;
                return 0;
            }
        }

        let mut new_game_matrix = vec![vec![0u8; self.game_matrix[0].len()]; self.game_matrix.len()];
        let mut new_row_idx = 0;
        for row in 0..self.game_matrix.len(){
            if !self.is_filled(row) {
                new_game_matrix[new_row_idx] = self.game_matrix[row].clone();
                new_row_idx += 1;
            } else {
                num_of_cleared_lines += 1;
            }
        }
        self.game_matrix = new_game_matrix;
        self.current_piece = next_piece;

        return num_of_cleared_lines;
    }
    
    // moves everything up a row, checks for game state, if over, and adds a hole in a random section of the newly added lines
    pub fn apply_garbage(&mut self, num_rows: usize, rng: &mut RngAlgorithm) {
        if self.is_over || num_rows == 0 {
            return;
        }
    
        let total_rows = self.game_matrix.len();
        let width = self.game_matrix[0].len();
        let num_rows = num_rows.min(total_rows);
    
        // Check whether any filled cell is about to be pushed off the top.
        let mut pushed_off = false;
        for row in (total_rows - num_rows)..total_rows {
            for col in 0..width {
                if self.game_matrix[row][col] != 0 {
                    pushed_off = true;
                }
            }
        }
    
        // Shift every row up by `num_rows`, starting from the top so we don't
        // overwrite rows before copying them.
        for row in (num_rows..total_rows).rev() {
            for col in 0..width {
                self.game_matrix[row][col] = self.game_matrix[row - num_rows][col];
            }
        }
        // One hole column shared by every garbage row in this batch.
        // Uses the player's long-lived rng passed in (engine.garbage_rng), NOT a fresh
        // one from the seed, or every block would get the same hole.
        let hole = rng.next_u32() as usize % width; 
    
        // Fill the new bottom rows with garbage.
        for row in 0..num_rows {
            for col in 0..width {
                if col == hole {
                    self.game_matrix[row][col] = 0;
                } else {
                    self.game_matrix[row][col] = 1; 
                }
            }
        }
    
        // check if anything is at or above the 20 block mark area, if so then thats it.
        let mut in_buffer = false;
        for row in CUT_OFF_AFTER_PUSH..total_rows {
            for col in 0..width {
                if self.game_matrix[row][col] != 0 {
                    in_buffer = true;
                }
            }
        }
    
        if pushed_off || in_buffer {
            self.is_over = true;
        }
    }
    

    /// Checks if the specified `piece` can be placed on the board without 
    /// overlapping with locked pieces or going out of bounds. 
    /// 
    /// Returns true if the placement is possible, false otherwise. 
    pub fn is_valid_move(&self, piece : &Piece) -> bool { 
        let cells = piece.cells();

        for i in 0..NUM_CELLS {
            let col = cells[i].0; // current column of cur block
            let row = cells[i].1; // current row of cur block
            if row < 0 || row >= self.game_matrix.len() as i32 || col < 0 || col >= self.game_matrix[0].len() as i32 { 
                return false; // not on the board
            }
            if self.game_matrix[row as usize][col as usize] == 1 {
                return false; // in contact with a tetrionmino that is already locked, invalid
            }
        }
        true // valid placement
    }
    
    /// A getter method that checks if player has "topped out" and the game is over. 
    /// 
    /// Returns true if the game is over, false otherwise. 
    pub fn is_terminated(&mut self) -> bool{
        return self.is_over;
    }

    /// Forces the currently moving piece down by one unit 
    /// if there is space below it.  
    /// 
    /// Returns true if the move was applied, false otherwise.  
    pub fn move_down(&mut self) -> bool{
        let mut potential_piece = self.current_piece.clone(); 
        potential_piece.apply_gravity(1);
        
        if self.is_valid_move(&potential_piece) {
            self.current_piece.apply_gravity(1); 
            return true;
        }

        return false;
    }

    /// Checks if the currently falling piece has space to 
    /// be forced down. 
    /// 
    /// Returns true if the piece has room to fall, false otherwise. 
    pub fn can_move_down(&self) -> bool{
        let mut potential_piece = self.current_piece.clone(); 
        potential_piece.apply_gravity(1);

        self.is_valid_move(&potential_piece)
    }

    /// Forces the currently falling tetromino as far down the board as possible. 
    /// 
    /// Returns true if the piece was moved at least one unit, false otherwise. 
    pub fn hard_down(&mut self) -> bool{
        if !self.move_down(){
            return false; 
        }

        loop{
            if !self.move_down(){
                break; 
            }
        }

        true
    }

    /// Forces the currently moving piece right by one unit 
    /// if there is space. 
    /// 
    /// Returns true if the move was applied, false otherwise.  
    pub fn move_right(&mut self) -> bool{
        let mut potential_piece = self.current_piece.clone(); 
        potential_piece.move_right(); 

        if self.is_valid_move(&potential_piece){
            self.current_piece.move_right(); 
            return true; 
        }

        return false;
    }

    /// Forces the currently moving piece left by one unit 
    /// if there is space. 
    /// 
    /// Returns true if the move was applied, false otherwise.  
    pub fn move_left(&mut self) -> bool{
        let mut potential_piece = self.current_piece.clone(); 
        potential_piece.move_left(); 

        if self.is_valid_move(&potential_piece){
            self.current_piece.move_left(); 
            return true; 
        }

        return false;
    }

    /// If possible, rotates the currently moving piece by the specified `rotation`. Checks 
    /// the possible kicks for this piece as well, selects the first one that fits the board.
    /// 
    /// Returns true if the rotation was applied, false otherwise.  
    pub fn rotate_piece(&mut self, rotation: RotationCmd, kick_table: &KickTable) -> bool{
        let mut rotated_piece = self.current_piece.clone(); 
        rotated_piece.rotate(rotation.clone()); 

        let rotations_to_kicks = &kick_table[&rotated_piece.tetromino.wall_kick];
        
        let start_kicks = match self.current_piece.current_rotation{
            0 => &rotations_to_kicks.o, 
            1 => &rotations_to_kicks.r, 
            2 => &rotations_to_kicks.t, 
            3 => &rotations_to_kicks.l, 
            _ => &vec![]
        };

        let end = match rotated_piece.current_rotation{
            0 => &rotations_to_kicks.o, 
            1 => &rotations_to_kicks.r, 
            2 => &rotations_to_kicks.t, 
            3 => &rotations_to_kicks.l, 
            _ => &vec![]
        };

        let kicks = start_kicks.iter().zip(end.iter()).map(|(st, end)| Offset(st.0 - end.0, st.1 - end.1));
        
        for kick in kicks{
            let mut potential_piece=  rotated_piece.clone();
            potential_piece.apply_kick(kick.clone());
            if self.is_valid_move(&potential_piece){
                self.current_piece.rotate(rotation); 
                self.current_piece.apply_kick(kick.clone()); 

                return true; 
            }
        }

        return false;
    }

    /// Converts the pieces on the game board into a String. 
    /// Can be printed out or sent over the network. 
    /// 
    /// Returns the serialized game board as a String. 
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for row in (0..self.game_matrix.len()).rev() {
            for col in 0..self.game_matrix[0].len() {
                out.push(if self.game_matrix[row][col] == 1 || self.current_piece.cells().contains(&(col as i32, row as i32)){ 'o' } else { '.' });
            }
            out.push('\n');
        }
        out
    }

    /// LOWER = BETTER
    /// Evaluates the current state of the board to a cost value that is 
    /// the boards rating on how 'bad' the position is.
    /// 
    /// Returns the cost of the game board as an usize. 
    /// Evaluates the current state of the board to a cost value that is
    /// the board's rating on how 'bad' the position is.
    /// lower is better; 0 is a perfect board.
    ///
    /// Returns the cost of the game board as an i32.
    pub fn cost(&self) -> i32 {
        let rows = self.game_matrix.len();
        let cols = self.game_matrix[0].len();

        // Height of each column (0 = empty column) and count of covered holes.
        let mut heights = vec![0usize; cols];
        let mut holes = 0;

        for col in 0..cols { // Iterate through columns at highest level, easier to keep track of blocks that are above us
            let mut seen_block = false;
            for row in (0..rows).rev() {
                if self.game_matrix[row][col] == 1 {
                    if !seen_block {
                        heights[col] = row + 1; // How high did we see the block ( like what row in height )
                        seen_block = true;
                    }
                } else if seen_block {
                    // Empty cell with a block somewhere above it.
                    holes += 1; // Get the number of cells we got
                }
            }
        }

        let max_height = heights.iter().max().unwrap(); 
        // Now we have the number of holes in our board and we know how high the highest block is

        // Find the index of the deepest well.
        // Recall, having one deep well isnt bad, because we can get an I piece that would slot in 
        // to that deep well, actually helping us.
        let mut index_of_deepest_well = 0; 
        let mut min_height = &self.game_matrix.len(); // set to max possible height 
        for (index, height) in heights.iter().enumerate() {
            if  min_height > height {
                min_height = height;
                index_of_deepest_well = index;
            }
        }

        // Cells needed to bring every other column up to the tallest one. Excluding the deepest well as we 
        // can fill it with an I piece
        let mut fill_needed = 0;
        for (jndex, height) in heights.iter().enumerate() {
            if max_height > height && jndex != index_of_deepest_well {
                fill_needed += max_height - height;
            }
        }

        let cost = fill_needed * FLATNESS_WEIGHT
            + holes * HOLE_WEIGHT
            + max_height * HEIGHT_WEIGHT;

        cost as i32
    }
}




