use crate::parser::{Kicks, TetrominoData};

// (x, y) coordinates
pub struct Point(u8, u8); 

// (x, y) offsets
struct Offset(u8, u8);

// offset of each cell in shape from shape origin for a given rotation
struct Rotation(Offset, Offset, Offset, Offset);

// Clockwise, Counterclockwise
enum RotationCmd{C, W};

// @Kaleb in parser please use serde::json parse this, might have to edit format though
#[derive(Serialize, Deserialize)]
pub struct PieceDesc{
    pub rotations: TetrominoData, 
    pub wall_kick: Kicks
}

pub enum Shape {
    O(PieceDesc),
    I(PieceDesc),
    S(PieceDesc),
    Z(PieceDesc),
    L(PieceDesc),
    J(PieceDesc),
    T(PieceDesc)
}

pub struct Piece {
    shape: Shape,
    current_rotation: u8,
    origin: Point
}

impl Piece {
    pub fn new(piece_type: Shape, origin: Point) -> Self{
        Piece{
            shape : piece_type, 
            current_rotation: 0, 
            origin: origin
        }
    }

    // Moves piece down by specified amount of rows. 
    pub fn apply_gravity(&mut self, amount: u8){
        self.origin += amount;
    }

    // Internal kick logic
    fn kick(&mut self, test_number: u8){
        todo!()
    }

    // Internal rotation logic
    fn rotate(&mut self, rotation: RotationCmd){
        match rotation{
            RotationCmd::C => self.current_rotation = (self.current_rotation + 1) % 4,
            RotationCmd::W => self.current_rotation = (self.current_rotation - 1) % 4
        }
    }

    pub fn apply_gravity(&mut self, amount: u8){ 
        self.origin.1 += amount; // Assuming .1 is the y coordinate
    }

    fn kick(&mut self, test_number: u8){
        todo!()
    }
    
    // Apply kick, return copy of self. Copy lets board test if the kick resulted in valid, and replace 
    // current piece if and only if the kicked position works with the board. Otherwise it can discard it. 
    pub fn apply_kick(&mut self, rotation: RotationCmd, test_number: u8) -> Self{
        let copy = self.clone();  // we cannot just do this if we do not implement clone/copy

        copy.rotate(rotation);
        copy.kick(test_number);
        copy
    }

    // Returns coordinates of each cell in this piece
    pub fn get_cells(&self) -> [Point; 4]{
        let rotation: Rotation = shape.shape.rotations[self.current_rotation]; 
        [self.origin + rotation.0, self.origin + rotation.1, self.origin + rotation.2, self.origin + rotation.3]
    }
}