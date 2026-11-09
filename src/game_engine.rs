
pub struct GameEngine{
    board: GameBoard, 
    randomizer: BagRandomizer<Piece>, 
    parser: Parser, 
    frame_count: u8, 
    config: // Insert Type
    is_valid: 
}


impl GameEngine{
    // Instantiates a parser, gameboard, randomizer_bag
    pub fn new() -> Self{
        todo!()
    }

    // ADVANCE FRAME METHOD?
    pub fn advance_frame(&self){
        self.frame_count += 1;
        if self.frame_count >= 20 { // activate gravity
            self.board.move_down();
            self.frame_count = 0;
        } else if self.frame_count >= 15 { // activate lock
            self.board.lock_piece();
        } 
    }
}