// (x, y) coordinates
struct Point(u8, u8); 

enum Piece_Type {
    O,
    I,
    S,
    Z,
    L,
    J,
    T
}

enum Rotation {
    Zero,
    R,
    Two,
    L,
}

struct Piece {
    piece_type: Piece_Type,
    rotation: Rotation,
    origin: Point
}

impl Piece {

}