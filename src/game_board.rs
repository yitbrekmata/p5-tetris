// import piece from here

struct GameBoard{
    pub state: [[u8; 10]; 20], 
    pub current_piece: Piece,
    pub is_over: bool
}

impl GameBoard {

    pub fn new(){
        GameBoard{}
    }
    
    /// Returns true if a row is filled
    pub fn is_filled(&self, row_idx: u8) -> bool {
        todo!();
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




