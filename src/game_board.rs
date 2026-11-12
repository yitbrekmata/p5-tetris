// import piece from here
use crate::piece::{Piece, NUM_CELLS};

pub struct GameBoard{
    pub game_matrix: Vec<Vec<u8>>, 
    pub current_piece: Piece,
    pub is_over: bool
}

// Each grid in our game board can have three states (empty (0), locked block (1), or free block (2))

impl GameBoard {

    pub fn new(first_piece: Piece, width: usize, height: usize) -> Self {

        GameBoard {
            game_matrix: vec![vec![0u8; width]; height],
            current_piece: first_piece,
            is_over: false,
        }
    }
    
    /// Returns true if a row is filled
    pub fn is_filled(&self, row_idx: usize) -> bool {
        for i in 0..self.game_matrix[0].len() {
            if self.game_matrix[row_idx][i] != 1 { // All tiles in the row must be lcoked
                    return false;
                }
        }
        true
    }
    
    /// Adds newpiece as current falling piece
    /// and automatically replaces w/ new falling piece
    pub fn lock_piece(&mut self, next_piece: Piece){
        let cells = self.current_piece.cells();
        // We need to mark the cells of current piece as locked, check if a line has been filled, and go to next piece

        for i in 0..NUM_CELLS { // Mark the cells of current piece as locked
            let col = cells[i].0 as usize;
            let row = cells[i].1 as usize;
            self.game_matrix[row][col] = 1; // 1 signifies a locked piece
        }


        // I think spec said before you clear the lines, double check to make sure the next piece won't be going over all ready
        for i in 0..NUM_CELLS {
            if cells[i].1 >= self.game_matrix.len() as i32 {
                self.is_over = true;
                return;
            }
        }
        // TODO : Put into a helper?
        let mut new_game_matrix = vec![vec![0u8; self.game_matrix.len()]; self.game_matrix[0].len()];
        let mut new_row_idx = self.game_matrix[0].len();
        for row in 0..self.game_matrix[0].len() {
            if !self.is_filled(row) {
                new_game_matrix[new_row_idx] = self.game_matrix[row].clone();
                new_row_idx += 1;
            }
        }
        self.game_matrix = new_game_matrix;
        self.current_piece = next_piece;

    }
    
    // Returns true if a piece struct can be placed into a board, as it currently is
    pub fn is_valid_move(&self, piece : &Piece) -> bool { 
        let cells = piece.cells();

        for i in 0..NUM_CELLS {
            let col = cells[i].0; // current column of cur block
            let row = cells[i].1; // current row of cur block
            if col < 0 || col >= self.game_matrix.len() as i32 || row < 0 || row >= self.game_matrix[0].len() as i32 { 
                return false; // not on the board
            }
            if self.game_matrix[row as usize][col as usize] == 1 {
                return false; // in contact with a tetrionmino that is already locked, invalid
            }
        }
        true // valid placement
    }
    
    /// Checks if the game is over <- A piece is locked on the 20th row
    pub fn is_terminated(&self) -> bool{
        return self.is_over;
    }

    // returns true if moved down, false if it was unable to and reverts the move
    pub fn move_down(&mut self) -> bool{
        self.current_piece.origin.1 -= 1; 
        if self.is_valid_move(&self.current_piece) {
            return true;
        }
        // didn't fit
        self.current_piece.origin.1 += 1; // Move back up
        return false;

    }

    // Serializes the game state as JSON
    // TODO: also draw current_piece once Piece exposes its cells.
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for row in (0..(self.game_matrix.len() + 2)).rev() {
            for col in 0..self.game_matrix[0].len() {
                out.push(if self.game_matrix[row][col] == 1 { 'o' } else { '.' });
            }
            out.push('\n');
        }
        out
    }
}




