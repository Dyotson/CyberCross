use std::ops::{BitOr, BitOrAssign};

macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $val:expr ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name {
            $( $(#[$vmeta])* $variant = $val ),+
        }

        impl $name {
            /// Converts a wire value, or `None` when it is not defined.
            pub fn from_wire(v: u8) -> Option<Self> {
                match v {
                    $( $val => Some(Self::$variant), )+
                    _ => None,
                }
            }

            /// The wire value.
            pub fn to_wire(self) -> u8 {
                self as u8
            }
        }
    };
}

macro_rules! flag_set {
    (
        $(#[$meta:meta])*
        $name:ident($ty:ty) {
            $( $(#[$cmeta:meta])* $konst:ident = $bit:expr ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub struct $name($ty);

        impl $name {
            $( $(#[$cmeta])* pub const $konst: Self = Self(1 << $bit); )+
            /// No flags set.
            pub const EMPTY: Self = Self(0);
            /// Every defined bit.
            pub const ALL: Self = Self(0 $( | (1 << $bit) )+);

            /// Builds a set from wire bits, or `None` if an undefined bit is set.
            pub fn from_bits(bits: $ty) -> Option<Self> {
                if bits & !Self::ALL.0 == 0 { Some(Self(bits)) } else { None }
            }

            /// Builds a set from wire bits, dropping undefined bits.
            pub fn from_bits_truncate(bits: $ty) -> Self {
                Self(bits & Self::ALL.0)
            }

            /// The wire bits.
            pub fn bits(self) -> $ty {
                self.0
            }

            /// True when every bit of `other` is set.
            pub fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Sets the bits of `other`.
            pub fn insert(&mut self, other: Self) {
                self.0 |= other.0;
            }

            /// Clears the bits of `other`.
            pub fn remove(&mut self, other: Self) {
                self.0 &= !other.0;
            }

            /// Sets or clears the bits of `other`.
            pub fn set(&mut self, other: Self, on: bool) {
                if on { self.insert(other) } else { self.remove(other) }
            }
        }

        impl BitOr for $name {
            type Output = Self;
            fn bitor(self, rhs: Self) -> Self {
                Self(self.0 | rhs.0)
            }
        }

        impl BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: Self) {
                self.0 |= rhs.0;
            }
        }
    };
}

wire_enum! {
    /// The platform a player runs the game on.
    Platform {
        /// Windows.
        Windows = 1,
        /// Linux, the Windows game under Proton.
        Linux = 2,
        /// Native macOS.
        MacOs = 3,
        /// A tool without a game.
        Headless = 4,
    }
}

wire_enum! {
    /// Whether a player can act.
    HealthState {
        /// Alive.
        Alive = 0,
        /// Downed, can be revived.
        Downed = 1,
        /// Dead.
        Dead = 2,
    }
}

wire_enum! {
    /// Locomotion state carried in `PlayerState`.
    MoveState {
        /// Standing still.
        Idle = 0,
        /// Walking.
        Walk = 1,
        /// Jogging.
        Jog = 2,
        /// Sprinting.
        Sprint = 3,
        /// Walking while crouched.
        CrouchWalk = 4,
        /// Sliding.
        Slide = 5,
        /// Climbing.
        Climb = 6,
        /// Falling.
        Fall = 7,
    }
}

wire_enum! {
    /// Why a connection ended.
    CloseReason {
        /// Orderly close.
        Normal = 0,
        /// Nothing valid arrived in time.
        Timeout = 1,
        /// The peer broke the protocol.
        ProtocolError = 2,
        /// Removed by the host.
        Kicked = 3,
        /// The host ended the session.
        SessionEnded = 4,
        /// Too much queued data.
        Overflow = 5,
    }
}

wire_enum! {
    /// Outcome of a join attempt, the first byte of `Welcome`.
    WelcomeStatus {
        /// Welcome aboard.
        Accepted = 0,
        /// Wire version not supported.
        WireVersion = 1,
        /// Different game patch.
        GamePatch = 2,
        /// Session full.
        Full = 3,
        /// Kicked from this session earlier.
        Kicked = 4,
        /// Name rejected.
        NameRejected = 5,
    }
}

wire_enum! {
    /// Body type a player wants to be shown with.
    BodyType {
        /// Not stated.
        Unknown = 0,
        /// Masculine.
        Masculine = 1,
        /// Feminine.
        Feminine = 2,
    }
}

flag_set! {
    /// `Hit.flags`.
    HitFlags(u8) {
        /// The hit landed on the head.
        HEADSHOT = 0,
        /// A melee hit.
        MELEE = 1,
        /// An explosion.
        EXPLOSIVE = 2,
    }
}

flag_set! {
    /// Host settings carried in `Settings` and `Welcome`.
    SettingsFlags(u32) {
        /// Players can hurt each other.
        FRIENDLY_FIRE = 0,
        /// Everyone follows the host's clock.
        HOST_CLOCK = 1,
    }
}

flag_set! {
    /// `PlayerState.flags`.
    PlayerFlags(u16) {
        /// In a vehicle.
        IN_VEHICLE = 0,
        /// Crouching.
        CROUCHING = 1,
        /// Sprinting.
        SPRINTING = 2,
        /// Aiming.
        AIMING = 3,
        /// Weapon drawn.
        WEAPON_DRAWN = 4,
        /// In the air.
        IN_AIR = 5,
        /// Swimming.
        SWIMMING = 6,
        /// Downed.
        DOWNED = 7,
        /// Dead.
        DEAD = 8,
        /// Driving the vehicle.
        DRIVING = 9,
        /// In combat.
        IN_COMBAT = 10,
        /// In a menu.
        IN_MENU = 11,
        /// In a scene.
        IN_SCENE = 12,
        /// The receiver must snap instead of interpolating.
        TELEPORTED = 13,
    }
}
