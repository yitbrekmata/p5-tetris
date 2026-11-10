// import piece from here
use Piece``

struct GameBoard{
    pub game_matrix: [[u8; 10]; 20], 
    pub current_piece: Piece,
    pub is_over: bool
}

// Each grid in our game board can have three states (empty (0), locked block (1), or free block (2))

impl GameBoard {

    pub fn new(){
        GameBoard{
            game_matrix: [[0; 10]; 20],
            current_piece: Piece::new(),
            is_over: false,
        }
    }
    
    /// Returns true if a row is filled
    pub fn is_filled(&self, row_idx: u8) -> bool {
        for(int i = 0; i < 10; i++){
            if(game_matrix[row_idx][i] != 1){ // All tiles in the row must be lcoked
                    false
                }
        }
        true
    }
    
    /// Adds newpiece as current falling piece
    /// and automatically replaces w/ new falling piece
    pub fn lock_piece(&mut self, next_piece: Piece){
        todo!();
    }
    
    // Returns true if a piece struct can be placed into a board, as it currently is
    pub fn is_valid_move(&self, piece : Piece) -> bool { 
        todo!();
    }
    
    /// Checks if the game is over <- A piece is locked on the 20th row
    pub fn is_terminated() -> bool{
        todo!()
    }

    // 
    pub fn move_down(&mut self){
        self.current_piece.origin.0 += 1; 
    }

    // Serializes the game state as JSON
    pub fn serialize() -> ???{
    
    }
}




