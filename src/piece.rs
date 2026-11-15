use std::collections::HashMap;

use serde::Deserialize;

// (x, y) coordinates (i32 so moving below row 0 can't underflow)
#[derive(Clone, Copy, Debug)]
pub struct Point(pub i32, pub i32);

// (x, y) offsets
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)] // Deserialize reads a JSON [x, y] array
pub struct Offset(pub i32, pub i32);

type Rotation = [Offset; 4]; 

// Clockwise, Counterclockwise
#[derive(Clone, Copy, PartialEq)]
pub enum RotationCmd{C, W}

pub const NUM_CELLS: usize = 4;

/// For a given tetromino, specifies the four possible rotations that 
/// are possible and the type of wall kicks that are enabled for this piece. 
/// 
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Tetromino {
    pub states: Vec<Rotation>,
    pub wall_kick: KickType
}

impl Tetromino{
    pub fn new(states: Vec<Rotation>, wall_kick: KickType) -> Self{
        Tetromino{ 
            states: states, 
            wall_kick: wall_kick, 
        }
    }
}

/// Specifies the classes of wall kicks that are possible. 
/// 
/// Refer to Super Rotation System for Tetris. 
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum KickType {
    Normal,
    I,
    O,
}

type KickOffset = Vec<Offset>;

/// Each kick describes an offset for the origin to experience
/// for a "kick" to occur. Each index in the vector corresponds to a
/// test number. 
/// 
/// Refer to Super Rotation System for Tetris. 
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct KickOffsets {
    pub o: KickOffset,
    pub r: KickOffset,
    pub t: KickOffset,
    pub l: KickOffset,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub tetromino: Tetromino,
    pub current_rotation: u8,
    pub origin: Point
}

impl Piece {
    pub fn new(tetromino: Tetromino, origin: Point) -> Self{
        Piece{
            tetromino: tetromino,
            current_rotation: 0, 
            origin: origin,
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

    pub fn move_left(&mut self){
        self.origin.0 -= 1; 
    }

    pub fn move_right(&mut self){
        self.origin.0 += 1; 
    }

    /// Board (col, row) of each of the 4 cells for the current rotation.
    pub fn cells(&self) -> [(i32, i32); 4] {
        let state = self.tetromino.states[self.current_rotation as usize];
        state.map(|o| (self.origin.0 + o.0, self.origin.1 + o.1))
    }
}