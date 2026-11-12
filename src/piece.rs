use crate::parser::{Kicks, TetrominoData};
use serde::Deserialize;

// (x, y) coordinates (i32 so moving below row 0 can't underflow)
#[derive(Clone, Copy, Debug)]
pub struct Point(pub i32, pub i32);

// (x, y) offsets
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)] // Deserialize reads a JSON [x, y] array
pub struct Offset(pub i32, pub i32);

// offset of each cell in shape from shape origin for a given rotation
struct Rotation(Offset, Offset, Offset, Offset);

// Clockwise, Counterclockwise
#[derive(Clone, Copy, PartialEq)]
pub enum RotationCmd{C, W}

pub const NUM_CELLS: usize = 4;

// @Kaleb in parser please use serde::json parse this, might have to edit format though
#[derive(Clone, Debug)] // not Copy: contains Vecs
pub struct PieceDesc{
    pub rotations: TetrominoData, 
    pub wall_kick: Kicks
}

#[derive(Clone, Debug)]
pub enum Shape {
    O(PieceDesc),
    I(PieceDesc),
    S(PieceDesc),
    Z(PieceDesc),
    L(PieceDesc),
    J(PieceDesc),
    T(PieceDesc)
}

#[derive(Clone, Debug)]
pub struct Piece {
    shape: Shape,
    current_rotation: u8,
    pub origin: Point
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
    pub fn apply_gravity(&mut self, amount: i32){
        self.origin.1 += amount // .1 is y; row 0 is the bottom, so "down" decreases y
    }

    // Internal kick logic
    fn kick(&mut self, test_number: u8){
        todo!()
    }

    // Internal rotation logic
    pub fn rotate(&mut self, rotation: RotationCmd){
        match rotation{
            RotationCmd::C => self.current_rotation = (self.current_rotation + 1) % 4,
            RotationCmd::W => self.current_rotation = (self.current_rotation + 3) % 4 // +3 == -1 mod 4, avoids u8 underflow
        }
    }

    // Apply kick, return copy of self. Copy lets board test if the kick resulted in valid, and replace 
    // current piece if and only if the kicked position works with the board. Otherwise it can discard it. 
    pub fn apply_kick(&self, rotation: RotationCmd, test_number: u8) -> Self{
        let mut copy = self.clone();

        copy.rotate(rotation);
        copy.kick(test_number);
        copy
    }

    fn desc(&self) -> &PieceDesc { // Description of the piece (i.e, its shape)
        match &self.shape {
            Shape::O(d) | Shape::I(d) | Shape::S(d) | Shape::Z(d)
            | Shape::L(d) | Shape::J(d) | Shape::T(d) => d,
        }
    }

    pub fn move_left(&mut self){
        self.origin.0 -= 1; 
    }

    pub fn move_right(&mut self){
        self.origin.0 += 1; 
    }

    /// Board (col, row) of each of the 4 cells for the current rotation.
    pub fn cells(&self) -> [(i32, i32); 4] {
        let state = self.desc().rotations.states[self.current_rotation as usize];
        state.map(|o| (self.origin.0 + o.0, self.origin.1 + o.1))
    }
}