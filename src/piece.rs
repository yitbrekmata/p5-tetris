
// (x, y) coordinates
struct Point(u8, u8); 

// (x, y) offsets
struct Offset(u8, u8);

// offset of each cell in shape from shape origin for a given rotation
struct Rotation(Offset, Offset, Offset, Offset);

// Clockwise, Counterclockwise
enum RotationCmd{C, W};

#[derive(Serialize, Deserialize)]
enum WallKick{
    Normal, 
    I, 
    O
}

// @Kaleb in parser please use serde::json parse this, might have to edit format though
#[derive(Serialize, Deserialize)]
struct PieceDesc{
    rotations: [Rotation; 4], // rotations[0] -> 0, rotations[1] -> R, rotations[2] -> 2, rotations[3] -> L 
    wall_kick: WallKick
}

enum Shape {
    O(PieceDesc),
    I(PieceDesc),
    S(PieceDesc),
    Z(PieceDesc),
    L(PieceDesc),
    J(PieceDesc),
    T(PieceDesc)
}

struct Piece {
    shape: Shape,
    current_rotation: u8,
    origin: Point
}

impl Piece {
    pub fn new(piece_type: Shape, origin: Point) -> Self{
        Piece{
            piece_type : piece_type, 
            current_rotation = 0, 
            origin: origin
        }
    }

    pub fn rotate(&mut self, rotation: RotationCmd){
        match rotation{
            RotationCmd::C => self.current_rotation = (self.current_rotation + 1) % 4,
            Rotation::W => self.current_rotation = (self.current_rotation - 1) % 4
        }
    }

    pub fn apply_gravity(&mut self, amount: u8){
        self.origin += amount;
    }

    fn kick(&mut self, test_number: u8){
        todo!()
    }
    
    // Apply kick, return copy of self. Copy lets board test if the kick resulted in valid, and replace 
    // current piece if and only if the kicked position works with the board. Otherwise it can discard it. 
    pub fn apply_kick(&mut self, rotation: RotationCmd, test_number: u8) -> Self{
        let copy = self.clone(); 

        copy.rotate(rotation);
        copy.kick()
    }
}