//! Cardinal directions and axis types — maps to `net.minecraft.core.Direction`.

use serde::{Deserialize, Serialize};

use crate::math::Vec3i;

/// The six cardinal directions in Minecraft's coordinate system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl Direction {
    /// All six directions in enum ordinal order.
    pub const ALL: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    /// Unit vector offset for this direction.
    pub const fn normal(self) -> Vec3i {
        match self {
            Direction::Down => Vec3i::new(0, -1, 0),
            Direction::Up => Vec3i::new(0, 1, 0),
            Direction::North => Vec3i::new(0, 0, -1),
            Direction::South => Vec3i::new(0, 0, 1),
            Direction::West => Vec3i::new(-1, 0, 0),
            Direction::East => Vec3i::new(1, 0, 0),
        }
    }

    /// The four horizontal directions in MC's `Plane.HORIZONTAL` order.
    pub const HORIZONTAL: [Direction; 4] = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];

    pub const fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }

    /// MC's `getClockWise` (horizontal only): N→E, E→S, S→W, W→N.
    pub const fn clock_wise(self) -> Direction {
        match self {
            Direction::North => Direction::East,
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
            _ => self,
        }
    }

    /// MC's `getCounterClockWise` (horizontal only): N→W, W→S, S→E, E→N.
    pub const fn counter_clock_wise(self) -> Direction {
        match self {
            Direction::North => Direction::West,
            Direction::West => Direction::South,
            Direction::South => Direction::East,
            Direction::East => Direction::North,
            _ => self,
        }
    }

    pub const fn is_horizontal(self) -> bool {
        matches!(self, Direction::North | Direction::South | Direction::West | Direction::East)
    }

    /// Raw index into the 4-value `facing` property (north,south,west,east).
    pub const fn h_raw(self) -> u8 {
        match self {
            Direction::North => 0,
            Direction::South => 1,
            Direction::West => 2,
            Direction::East => 3,
            _ => 0,
        }
    }

    /// Direction from a raw index of the 4-value `facing` property.
    pub const fn from_h_raw(raw: u8) -> Direction {
        match raw {
            0 => Direction::North,
            1 => Direction::South,
            2 => Direction::West,
            _ => Direction::East,
        }
    }

    /// MC's `getAxis` as an ordinal: 0 = X, 1 = Y, 2 = Z.
    pub const fn axis(self) -> u8 {
        match self {
            Direction::Down | Direction::Up => 1,
            Direction::North | Direction::South => 2,
            Direction::West | Direction::East => 0,
        }
    }
}
