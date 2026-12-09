//! Stellar spectral and luminosity classification matching Celestia's `StellarClass`.
//!
//! Supports Morgan–Keenan normal stars (`O..M`), carbon/S stars (`C, R, N, S`),
//! Wolf–Rayet stars (`WC, WN, WO`), brown dwarfs (`L, T, Y`), white dwarfs (`DA..DX`),
//! neutron stars (`Q`), and black holes (`X`), together with `stars.dat` V1 (`0x0100`)
//! and V2 (`0x0200`) bit-packing formats.

use std::fmt;

/// Broad physical category of a stellar object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum StarType {
    /// Main-sequence, giant, supergiant, carbon, Wolf–Rayet, or brown-dwarf star.
    #[default]
    NormalStar = 0,
    /// Degenerate white dwarf remnant (`D*`).
    WhiteDwarf = 1,
    /// Neutron star / pulsar (`Q`).
    NeutronStar = 2,
    /// Stellar-mass or supermassive black hole (`X`).
    BlackHole = 3,
}

impl StarType {
    const fn from_u16(raw: u16) -> Option<Self> {
        match raw {
            0 => Some(Self::NormalStar),
            1 => Some(Self::WhiteDwarf),
            2 => Some(Self::NeutronStar),
            3 => Some(Self::BlackHole),
            _ => None,
        }
    }
}

/// Spectral class discriminant matching Celestia's `StellarClass::SpectralClass`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum SpectralClass {
    /// O-type blue star.
    O = 0,
    /// B-type blue-white star.
    B = 1,
    /// A-type white star.
    A = 2,
    /// F-type yellow-white star.
    F = 3,
    /// G-type yellow star (e.g. Sun).
    G = 4,
    /// K-type orange star.
    K = 5,
    /// M-type red star.
    M = 6,
    /// Legacy carbon star class R.
    R = 7,
    /// S-type zirconium-oxide giant.
    S = 8,
    /// Legacy carbon star class N.
    N = 9,
    /// Carbon-sequence Wolf–Rayet star.
    Wc = 10,
    /// Nitrogen-sequence Wolf–Rayet star.
    Wn = 11,
    /// Oxygen-sequence Wolf–Rayet star.
    Wo = 12,
    /// Unknown or unspecified spectral class.
    #[default]
    Unknown = 13,
    /// L-type brown dwarf.
    L = 14,
    /// T-type methane brown dwarf.
    T = 15,
    /// Y-type ultra-cool brown dwarf.
    Y = 16,
    /// Modern carbon star class C.
    C = 17,
    /// White dwarf with Balmer lines (`DA`).
    Da = 18,
    /// White dwarf with He I lines (`DB`).
    Db = 19,
    /// White dwarf with continuous spectrum (`DC`).
    Dc = 20,
    /// White dwarf with strong He II lines (`DO`).
    Do = 21,
    /// White dwarf with carbon features (`DQ`).
    Dq = 22,
    /// White dwarf with metal lines (`DZ`).
    Dz = 23,
    /// Generic white dwarf (`D`).
    D = 24,
    /// White dwarf with unclear features (`DX`).
    Dx = 25,
}

impl SpectralClass {
    /// Index of the first white-dwarf spectral class (`Da`).
    pub const FIRST_WD_CLASS: u8 = 18;
    /// Number of white-dwarf spectral classes (`Da..=Dx`).
    pub const WD_CLASS_COUNT: u8 = 8;
    /// Total number of spectral class variants.
    pub const COUNT: usize = 26;

    /// Convert a raw discriminant (`0..=25`) into a [`SpectralClass`].
    #[must_use]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::O),
            1 => Some(Self::B),
            2 => Some(Self::A),
            3 => Some(Self::F),
            4 => Some(Self::G),
            5 => Some(Self::K),
            6 => Some(Self::M),
            7 => Some(Self::R),
            8 => Some(Self::S),
            9 => Some(Self::N),
            10 => Some(Self::Wc),
            11 => Some(Self::Wn),
            12 => Some(Self::Wo),
            13 => Some(Self::Unknown),
            14 => Some(Self::L),
            15 => Some(Self::T),
            16 => Some(Self::Y),
            17 => Some(Self::C),
            18 => Some(Self::Da),
            19 => Some(Self::Db),
            20 => Some(Self::Dc),
            21 => Some(Self::Do),
            22 => Some(Self::Dq),
            23 => Some(Self::Dz),
            24 => Some(Self::D),
            25 => Some(Self::Dx),
            _ => None,
        }
    }

    /// Return the short spectral-class label (e.g. `"G"`, `"WC"`, `"DA"`, `"?"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::O => "O",
            Self::B => "B",
            Self::A => "A",
            Self::F => "F",
            Self::G => "G",
            Self::K => "K",
            Self::M => "M",
            Self::R => "R",
            Self::S => "S",
            Self::N => "N",
            Self::Wc => "WC",
            Self::Wn => "WN",
            Self::Wo => "WO",
            Self::Unknown => "?",
            Self::L => "L",
            Self::T => "T",
            Self::Y => "Y",
            Self::C => "C",
            Self::Da => "DA",
            Self::Db => "DB",
            Self::Dc => "DC",
            Self::Do => "DO",
            Self::Dq => "DQ",
            Self::Dz => "DZ",
            Self::D => "D",
            Self::Dx => "DX",
        }
    }
}

/// Yerkes / Morgan–Keenan luminosity class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LuminosityClass {
    /// Hypergiant (`Ia0` / `Ia+`).
    Ia0 = 0,
    /// Luminous supergiant (`Ia`).
    Ia = 1,
    /// Less-luminous supergiant (`Ib`).
    Ib = 2,
    /// Bright giant (`II`).
    Ii = 3,
    /// Normal giant (`III`).
    Iii = 4,
    /// Subgiant (`IV`).
    Iv = 5,
    /// Main-sequence dwarf (`V`).
    V = 6,
    /// Subdwarf (`VI` / `sd`).
    Vi = 7,
    /// Unknown or not applicable luminosity class.
    #[default]
    Unknown = 8,
}

impl LuminosityClass {
    const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Ia0),
            1 => Some(Self::Ia),
            2 => Some(Self::Ib),
            3 => Some(Self::Ii),
            4 => Some(Self::Iii),
            5 => Some(Self::Iv),
            6 => Some(Self::V),
            7 => Some(Self::Vi),
            8 => Some(Self::Unknown),
            _ => None,
        }
    }

    /// Return the Roman-numeral label for this luminosity class (empty for [`Self::Unknown`]).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ia0 => "Ia0",
            Self::Ia => "Ia",
            Self::Ib => "Ib",
            Self::Ii => "II",
            Self::Iii => "III",
            Self::Iv => "IV",
            Self::V => "V",
            Self::Vi => "VI",
            Self::Unknown => "",
        }
    }
}

/// Packed spectral/luminosity classification for a star.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StellarClass {
    star_type: StarType,
    spectral_class: SpectralClass,
    subclass: u8,
    luminosity_class: LuminosityClass,
}

impl Default for StellarClass {
    fn default() -> Self {
        Self::new(
            StarType::NormalStar,
            SpectralClass::Unknown,
            Self::SUBCLASS_UNKNOWN,
            LuminosityClass::Unknown,
        )
    }
}

impl StellarClass {
    /// Sentinel value indicating that the numeric subclass (`0..=9`) is unknown.
    pub const SUBCLASS_UNKNOWN: u8 = 10;

    /// Construct a [`StellarClass`] from its components.
    #[must_use]
    pub const fn new(
        star_type: StarType,
        spectral_class: SpectralClass,
        subclass: u8,
        luminosity_class: LuminosityClass,
    ) -> Self {
        Self {
            star_type,
            spectral_class,
            subclass,
            luminosity_class,
        }
    }

    /// Return the broad [`StarType`].
    #[must_use]
    pub const fn star_type(self) -> StarType {
        self.star_type
    }

    /// Return the [`SpectralClass`].
    #[must_use]
    pub const fn spectral_class(self) -> SpectralClass {
        self.spectral_class
    }

    /// Return the numeric subclass (`0..=9`), or [`Self::SUBCLASS_UNKNOWN`] (`10`).
    #[must_use]
    pub const fn subclass(self) -> u8 {
        self.subclass
    }

    /// Return the [`LuminosityClass`].
    #[must_use]
    pub const fn luminosity_class(self) -> LuminosityClass {
        self.luminosity_class
    }

    /// Pack into the 16-bit `stars.dat` V1 (`0x0100`) representation.
    ///
    /// Matches Celestia's `StellarClass::packV1()` (`Spectral_WO` and `Spectral_Y`
    /// are mapped to `Spectral_Unknown` in V1).
    #[must_use]
    pub const fn pack_v1(self) -> u16 {
        let raw_sc = self.spectral_class as u16;
        let sc = if raw_sc > SpectralClass::Y as u16 {
            raw_sc - 2
        } else if raw_sc == SpectralClass::Y as u16 {
            SpectralClass::Wo as u16
        } else if raw_sc > SpectralClass::Wo as u16 {
            raw_sc - 1
        } else {
            raw_sc
        };

        ((self.star_type as u16) << 12)
            | ((sc & 0x0f) << 8)
            | (((self.subclass as u16) & 0x0f) << 4)
            | ((self.luminosity_class as u16) & 0x0f)
    }

    /// Pack into the 16-bit `stars.dat` V2 (`0x0200`) representation.
    ///
    /// Matches Celestia's `StellarClass::packV2()`.
    #[must_use]
    pub const fn pack_v2(self) -> u16 {
        let raw_sc = self.spectral_class as u16;
        let sc = if matches!(self.star_type, StarType::WhiteDwarf) {
            raw_sc.saturating_sub(2)
        } else {
            raw_sc
        };

        ((self.star_type as u16) << 13)
            | ((sc & 0x1f) << 8)
            | (((self.subclass as u16) & 0x0f) << 4)
            | ((self.luminosity_class as u16) & 0x0f)
    }

    /// Unpack a 16-bit `stars.dat` V1 (`0x0100`) code.
    ///
    /// Returns `None` if the packed star type, spectral class, or luminosity class is invalid.
    #[must_use]
    pub const fn unpack_v1(packed: u16) -> Option<Self> {
        let Some(star_type) = StarType::from_u16(packed >> 12) else {
            return None;
        };

        match star_type {
            StarType::NormalStar => {
                let raw_sc = ((packed >> 8) & 0x0f) as u8;
                let spectral_class = match raw_sc {
                    12 => SpectralClass::Unknown,
                    13 => SpectralClass::L,
                    14 => SpectralClass::T,
                    15 => SpectralClass::C,
                    other => match SpectralClass::from_u8(other) {
                        Some(sc) => sc,
                        None => return None,
                    },
                };
                let subclass = ((packed >> 4) & 0x0f) as u8;
                let Some(luminosity_class) = LuminosityClass::from_u8((packed & 0x0f) as u8) else {
                    return None;
                };
                Some(Self::new(
                    star_type,
                    spectral_class,
                    subclass,
                    luminosity_class,
                ))
            }
            StarType::WhiteDwarf => {
                let wd_offset = ((packed >> 8) & 0x0f) as u8;
                if wd_offset >= SpectralClass::WD_CLASS_COUNT {
                    return None;
                }
                let Some(spectral_class) =
                    SpectralClass::from_u8(wd_offset + SpectralClass::FIRST_WD_CLASS)
                else {
                    return None;
                };
                let subclass = ((packed >> 4) & 0x0f) as u8;
                Some(Self::new(
                    star_type,
                    spectral_class,
                    subclass,
                    LuminosityClass::Unknown,
                ))
            }
            StarType::NeutronStar | StarType::BlackHole => Some(Self::new(
                star_type,
                SpectralClass::Unknown,
                Self::SUBCLASS_UNKNOWN,
                LuminosityClass::Unknown,
            )),
        }
    }

    /// Unpack a 16-bit `stars.dat` V2 (`0x0200`) code.
    ///
    /// Returns `None` if the packed star type, spectral class, or luminosity class is invalid.
    #[must_use]
    pub const fn unpack_v2(packed: u16) -> Option<Self> {
        let Some(star_type) = StarType::from_u16(packed >> 13) else {
            return None;
        };

        match star_type {
            StarType::NormalStar => {
                let Some(spectral_class) = SpectralClass::from_u8(((packed >> 8) & 0x1f) as u8)
                else {
                    return None;
                };
                let subclass = ((packed >> 4) & 0x0f) as u8;
                let Some(luminosity_class) = LuminosityClass::from_u8((packed & 0x0f) as u8) else {
                    return None;
                };
                Some(Self::new(
                    star_type,
                    spectral_class,
                    subclass,
                    luminosity_class,
                ))
            }
            StarType::WhiteDwarf => {
                let wd_offset = ((packed >> 8) & 0x0f) as u8;
                if wd_offset >= SpectralClass::WD_CLASS_COUNT {
                    return None;
                }
                let Some(spectral_class) =
                    SpectralClass::from_u8(wd_offset + SpectralClass::FIRST_WD_CLASS)
                else {
                    return None;
                };
                let subclass = ((packed >> 4) & 0x0f) as u8;
                Some(Self::new(
                    star_type,
                    spectral_class,
                    subclass,
                    LuminosityClass::Unknown,
                ))
            }
            StarType::NeutronStar | StarType::BlackHole => Some(Self::new(
                star_type,
                SpectralClass::Unknown,
                Self::SUBCLASS_UNKNOWN,
                LuminosityClass::Unknown,
            )),
        }
    }

    /// Parse a spectral type string (e.g. `"G2V"`, `"M3Ia0"`, `"DA2"`, `"Q"`, `"X"`, `"sdB5"`).
    ///
    /// Mirrors Celestia's forgiving state-machine parser in `src/celengine/stellarclass.cpp`.
    #[must_use]
    pub fn parse(input: &str) -> Self {
        let mut parser = SpectralParser::new(input.as_bytes());
        parser.run()
    }
}

impl fmt::Display for StellarClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.star_type {
            StarType::NeutronStar => write!(f, "Q"),
            StarType::BlackHole => write!(f, "X"),
            StarType::WhiteDwarf => {
                write!(f, "{}", self.spectral_class.as_str())?;
                if self.subclass < Self::SUBCLASS_UNKNOWN {
                    write!(f, "{}", self.subclass)?;
                }
                Ok(())
            }
            StarType::NormalStar => {
                write!(f, "{}", self.spectral_class.as_str())?;
                if self.subclass < Self::SUBCLASS_UNKNOWN {
                    write!(f, "{}", self.subclass)?;
                }
                write!(f, "{}", self.luminosity_class.as_str())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParseState {
    Begin,
    End,
    WolfRayetType,
    NormalStarClass,
    NormalStarSubclass,
    NormalStarSubclassDecimal,
    NormalStarSubclassFinal,
    LumClassBegin,
    LumClassI,
    LumClassIi,
    LumClassV,
    LumClassIdash,
    LumClassIa,
    LumClassIdasha,
    WdType,
    WdExtendedType,
    WdSubclass,
    SubdwarfPrefix,
}

struct SpectralParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    state: ParseState,
    star_type: StarType,
    spectral_class: SpectralClass,
    luminosity_class: LuminosityClass,
    subclass: u8,
}

impl<'a> SpectralParser<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            state: ParseState::Begin,
            star_type: StarType::NormalStar,
            spectral_class: SpectralClass::Unknown,
            luminosity_class: LuminosityClass::Unknown,
            subclass: StellarClass::SUBCLASS_UNKNOWN,
        }
    }

    fn run(&mut self) -> StellarClass {
        while self.state != ParseState::End {
            let ch = self.bytes.get(self.pos).copied().unwrap_or(0);
            match self.state {
                ParseState::Begin => self.step_begin(ch),
                ParseState::WolfRayetType => self.step_wolf_rayet(ch),
                ParseState::SubdwarfPrefix => self.step_subdwarf(ch),
                ParseState::NormalStarClass => self.step_normal_class(ch),
                ParseState::NormalStarSubclass => self.step_normal_subclass(ch),
                ParseState::NormalStarSubclassDecimal => self.step_subclass_decimal(ch),
                ParseState::NormalStarSubclassFinal => self.step_subclass_final(ch),
                ParseState::LumClassBegin
                | ParseState::LumClassI
                | ParseState::LumClassIi
                | ParseState::LumClassIdash
                | ParseState::LumClassIa
                | ParseState::LumClassIdasha
                | ParseState::LumClassV => self.step_luminosity(ch),
                ParseState::WdType | ParseState::WdExtendedType | ParseState::WdSubclass => {
                    self.step_white_dwarf(ch);
                }
                ParseState::End => {}
            }
        }

        StellarClass::new(
            self.star_type,
            self.spectral_class,
            self.subclass,
            self.luminosity_class,
        )
    }

    fn step_begin(&mut self, ch: u8) {
        match ch {
            b'Q' => {
                self.star_type = StarType::NeutronStar;
                self.state = ParseState::End;
            }
            b'X' => {
                self.star_type = StarType::BlackHole;
                self.state = ParseState::End;
            }
            b'D' => {
                self.star_type = StarType::WhiteDwarf;
                self.spectral_class = SpectralClass::D;
                self.state = ParseState::WdType;
                self.pos += 1;
            }
            b's' => {
                self.state = ParseState::SubdwarfPrefix;
                self.pos += 1;
            }
            b'?' => self.state = ParseState::End,
            _ => self.state = ParseState::NormalStarClass,
        }
    }

    fn step_wolf_rayet(&mut self, ch: u8) {
        match ch {
            b'C' => {
                self.spectral_class = SpectralClass::Wc;
                self.pos += 1;
            }
            b'N' => {
                self.spectral_class = SpectralClass::Wn;
                self.pos += 1;
            }
            b'O' => {
                self.spectral_class = SpectralClass::Wo;
                self.pos += 1;
            }
            _ => {
                self.spectral_class = SpectralClass::Wc;
            }
        }
        self.state = ParseState::NormalStarSubclass;
    }

    fn step_subdwarf(&mut self, ch: u8) {
        if ch == b'd' {
            self.luminosity_class = LuminosityClass::Vi;
            self.state = ParseState::NormalStarClass;
            self.pos += 1;
        } else {
            self.state = ParseState::End;
        }
    }

    fn step_normal_class(&mut self, ch: u8) {
        let next = match ch {
            b'W' => {
                self.state = ParseState::WolfRayetType;
                self.pos += 1;
                return;
            }
            b'O' => Some(SpectralClass::O),
            b'B' => Some(SpectralClass::B),
            b'A' => Some(SpectralClass::A),
            b'F' => Some(SpectralClass::F),
            b'G' => Some(SpectralClass::G),
            b'K' => Some(SpectralClass::K),
            b'M' => Some(SpectralClass::M),
            b'R' => Some(SpectralClass::R),
            b'S' => Some(SpectralClass::S),
            b'N' => Some(SpectralClass::N),
            b'L' => Some(SpectralClass::L),
            b'T' => Some(SpectralClass::T),
            b'Y' => Some(SpectralClass::Y),
            b'C' => Some(SpectralClass::C),
            _ => None,
        };
        if let Some(sc) = next {
            self.spectral_class = sc;
            self.state = ParseState::NormalStarSubclass;
        } else {
            self.state = ParseState::End;
        }
        self.pos += 1;
    }

    fn step_normal_subclass(&mut self, ch: u8) {
        if ch.is_ascii_digit() {
            self.subclass = ch - b'0';
            self.state = ParseState::NormalStarSubclassDecimal;
            self.pos += 1;
        } else {
            self.state = ParseState::LumClassBegin;
        }
    }

    fn step_subclass_decimal(&mut self, ch: u8) {
        if ch == b'.' {
            self.state = ParseState::NormalStarSubclassFinal;
            self.pos += 1;
        } else {
            self.state = ParseState::LumClassBegin;
        }
    }

    fn step_subclass_final(&mut self, ch: u8) {
        self.state = if ch.is_ascii_digit() {
            ParseState::LumClassBegin
        } else {
            ParseState::End
        };
        self.pos += 1;
    }

    fn step_luminosity(&mut self, ch: u8) {
        match self.state {
            ParseState::LumClassBegin => {
                match ch {
                    b'I' => self.state = ParseState::LumClassI,
                    b'V' => self.state = ParseState::LumClassV,
                    b' ' => {}
                    _ => self.state = ParseState::End,
                }
                self.pos += 1;
            }
            ParseState::LumClassI => {
                match ch {
                    b'I' => self.state = ParseState::LumClassIi,
                    b'V' => {
                        self.luminosity_class = LuminosityClass::Iv;
                        self.state = ParseState::End;
                    }
                    b'a' => self.state = ParseState::LumClassIa,
                    b'-' => self.state = ParseState::LumClassIdash,
                    _ => {
                        self.luminosity_class = LuminosityClass::Ib;
                        self.state = ParseState::End;
                    }
                }
                self.pos += 1;
            }
            ParseState::LumClassIi => {
                self.luminosity_class = if ch == b'I' {
                    LuminosityClass::Iii
                } else {
                    LuminosityClass::Ii
                };
                self.state = ParseState::End;
            }
            ParseState::LumClassIdash => {
                if ch == b'a' {
                    self.state = ParseState::LumClassIdasha;
                    self.pos += 1;
                } else {
                    self.luminosity_class = LuminosityClass::Ib;
                    self.state = ParseState::End;
                }
            }
            ParseState::LumClassIa => match ch {
                b'0' => {
                    self.luminosity_class = LuminosityClass::Ia0;
                    self.state = ParseState::End;
                }
                b'-' => {
                    self.state = ParseState::LumClassIdasha;
                    self.pos += 1;
                }
                _ => {
                    self.luminosity_class = LuminosityClass::Ia;
                    self.state = ParseState::End;
                }
            },
            ParseState::LumClassIdasha => {
                self.luminosity_class = if ch == b'0' {
                    LuminosityClass::Ia0
                } else {
                    LuminosityClass::Ia
                };
                self.state = ParseState::End;
            }
            ParseState::LumClassV => {
                self.luminosity_class = if ch == b'I' {
                    LuminosityClass::Vi
                } else {
                    LuminosityClass::V
                };
                self.state = ParseState::End;
            }
            _ => self.state = ParseState::End,
        }
    }

    fn step_white_dwarf(&mut self, ch: u8) {
        match self.state {
            ParseState::WdType => {
                let matched = match ch {
                    b'A' => Some(SpectralClass::Da),
                    b'B' => Some(SpectralClass::Db),
                    b'C' => Some(SpectralClass::Dc),
                    b'O' => Some(SpectralClass::Do),
                    b'Q' => Some(SpectralClass::Dq),
                    b'X' => Some(SpectralClass::Dx),
                    b'Z' => Some(SpectralClass::Dz),
                    _ => None,
                };
                if let Some(sc) = matched {
                    self.spectral_class = sc;
                    self.pos += 1;
                } else {
                    self.spectral_class = SpectralClass::D;
                }
                self.state = ParseState::WdExtendedType;
            }
            ParseState::WdExtendedType => {
                if matches!(
                    ch,
                    b'A' | b'B' | b'C' | b'O' | b'Q' | b'Z' | b'X' | b'V' | b'P' | b'H' | b'E'
                ) {
                    self.pos += 1;
                } else {
                    self.state = ParseState::WdSubclass;
                }
            }
            ParseState::WdSubclass => {
                if ch.is_ascii_digit() {
                    self.subclass = ch - b'0';
                    self.pos += 1;
                }
                self.state = ParseState::End;
            }
            _ => self.state = ParseState::End,
        }
    }
}

/// Compute the empirical bolometric correction from effective temperature (Kelvin).
///
/// Uses Flower (1996) / Torres (2010) polynomial fits matching Celestia's `stardbbuilder.cpp`.
/// Returns `None` outside the valid range `3.6 < log10(T) < 4.7`.
#[must_use]
pub fn bolometric_correction_from_temperature(temperature_k: f64) -> Option<f32> {
    if !temperature_k.is_finite() || temperature_k <= 0.0 {
        return None;
    }
    let log_t = temperature_k.log10();
    if log_t <= 3.6 || log_t >= 4.7 {
        return None;
    }
    let bc = if log_t > 3.9 {
        -118_115.450_538_963
            + log_t
                * (137_145.973_583_929
                    + log_t
                        * (-63_623.381_210_022_5
                            + log_t
                                * (14_741.292_356_264_6
                                    + log_t
                                        * (-1_705.872_784_068_72
                                            + log_t * 78.873_172_180_499_0))))
    } else if log_t > 3.7 {
        -37_051.020_380_901_5
            + log_t
                * (38_567.262_996_580_4
                    + log_t
                        * (-15_065.148_631_602_5
                            + log_t * (2_617.246_371_194_16 + log_t * -170.623_810_323_864)))
    } else {
        -19_053.729_149_645_6
            + log_t
                * (15_514.486_676_441_2
                    + log_t * (-4_212.788_193_017_17 + log_t * 381.476_328_422_343))
    };

    #[expect(
        clippy::cast_possible_truncation,
        reason = "bolometric correction fits comfortably in f32 matching Celestia"
    )]
    Some(bc as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_normal_star(u: StellarClass, expected: SpectralClass) {
        assert_eq!(u.star_type(), StarType::NormalStar);
        assert_eq!(u.spectral_class(), expected);
        assert_eq!(u.subclass(), 5);
        assert_eq!(u.luminosity_class(), LuminosityClass::Ia0);
    }

    fn assert_white_dwarf(u: StellarClass, expected: SpectralClass) {
        assert_eq!(u.star_type(), StarType::WhiteDwarf);
        assert_eq!(u.spectral_class(), expected);
        assert_eq!(u.subclass(), 5);
        assert_eq!(u.luminosity_class(), LuminosityClass::Unknown);
    }

    #[test]
    fn pack_and_unpack_v1_v2_parity() -> Result<(), String> {
        let cases = [
            (
                SpectralClass::Wo,
                SpectralClass::Unknown,
                SpectralClass::Wo,
            ),
            (SpectralClass::Y, SpectralClass::Unknown, SpectralClass::Y),
            (
                SpectralClass::Unknown,
                SpectralClass::Unknown,
                SpectralClass::Unknown,
            ),
            (SpectralClass::C, SpectralClass::C, SpectralClass::C),
            (SpectralClass::L, SpectralClass::L, SpectralClass::L),
            (SpectralClass::T, SpectralClass::T, SpectralClass::T),
        ];

        for (input_sc, expected_v1, expected_v2) in cases {
            let sc = StellarClass::new(StarType::NormalStar, input_sc, 5, LuminosityClass::Ia0);
            let u1 = StellarClass::unpack_v1(sc.pack_v1()).ok_or("unpack_v1 failed")?;
            assert_normal_star(u1, expected_v1);
            let u2 = StellarClass::unpack_v2(sc.pack_v2()).ok_or("unpack_v2 failed")?;
            assert_normal_star(u2, expected_v2);
        }

        let wd = StellarClass::new(
            StarType::WhiteDwarf,
            SpectralClass::Do,
            5,
            LuminosityClass::Ia0,
        );
        let wd1 = StellarClass::unpack_v1(wd.pack_v1()).ok_or("wd unpack_v1 failed")?;
        assert_white_dwarf(wd1, SpectralClass::Do);
        let wd2 = StellarClass::unpack_v2(wd.pack_v2()).ok_or("wd unpack_v2 failed")?;
        assert_white_dwarf(wd2, SpectralClass::Do);

        // NeutronStar and BlackHole
        let ns = StellarClass::parse("Q");
        assert_eq!(
            StellarClass::unpack_v1(ns.pack_v1()),
            Some(StellarClass::new(
                StarType::NeutronStar,
                SpectralClass::Unknown,
                StellarClass::SUBCLASS_UNKNOWN,
                LuminosityClass::Unknown
            ))
        );
        let bh = StellarClass::parse("X");
        assert_eq!(
            StellarClass::unpack_v2(bh.pack_v2()),
            Some(StellarClass::new(
                StarType::BlackHole,
                SpectralClass::Unknown,
                StellarClass::SUBCLASS_UNKNOWN,
                LuminosityClass::Unknown
            ))
        );

        // Invalid white dwarf spectral offset rejected
        assert_eq!(StellarClass::unpack_v1((1_u16 << 12) | (9_u16 << 8)), None);
        assert_eq!(StellarClass::unpack_v2((1_u16 << 13) | (9_u16 << 8)), None);
        Ok(())
    }

    #[test]
    fn parses_upstream_luminosity_and_spectral_cases() {
        let cases = [
            ("A9I-a0", SpectralClass::A, 9, LuminosityClass::Ia0),
            (
                "K Ia-0",
                SpectralClass::K,
                StellarClass::SUBCLASS_UNKNOWN,
                LuminosityClass::Ia0,
            ),
            ("M3Ia0", SpectralClass::M, 3, LuminosityClass::Ia0),
            ("F7Ia", SpectralClass::F, 7, LuminosityClass::Ia),
            ("G4 I-a", SpectralClass::G, 4, LuminosityClass::Ia),
            ("B6 Ib", SpectralClass::B, 6, LuminosityClass::Ib),
            ("O5I-b", SpectralClass::O, 5, LuminosityClass::Ib),
            ("G2V", SpectralClass::G, 2, LuminosityClass::V),
            ("M5.5V", SpectralClass::M, 5, LuminosityClass::V),
            ("sdB2", SpectralClass::B, 2, LuminosityClass::Vi),
            ("WO3", SpectralClass::Wo, 3, LuminosityClass::Unknown),
            ("WN7", SpectralClass::Wn, 7, LuminosityClass::Unknown),
            ("WC4", SpectralClass::Wc, 4, LuminosityClass::Unknown),
            ("L4V", SpectralClass::L, 4, LuminosityClass::V),
            ("T8", SpectralClass::T, 8, LuminosityClass::Unknown),
            ("Y0", SpectralClass::Y, 0, LuminosityClass::Unknown),
            ("C5II", SpectralClass::C, 5, LuminosityClass::Ii),
        ];

        for (text, spec, sub, lum) in cases {
            let parsed = StellarClass::parse(text);
            assert_eq!(parsed.star_type(), StarType::NormalStar, "input={text}");
            assert_eq!(parsed.spectral_class(), spec, "input={text}");
            assert_eq!(parsed.subclass(), sub, "input={text}");
            assert_eq!(parsed.luminosity_class(), lum, "input={text}");
        }

        let wd = StellarClass::parse("DAV4");
        assert_eq!(wd.star_type(), StarType::WhiteDwarf);
        assert_eq!(wd.spectral_class(), SpectralClass::Da);
        assert_eq!(wd.subclass(), 4);
        assert_eq!(wd.to_string(), "DA4");

        assert_eq!(StellarClass::parse("G2V").to_string(), "G2V");
        assert_eq!(StellarClass::parse("Q").to_string(), "Q");
        assert_eq!(StellarClass::parse("X").to_string(), "X");
    }

    #[test]
    fn bolometric_correction_matches_solar_scale() -> Result<(), String> {
        let sun_bc = bolometric_correction_from_temperature(5778.0).ok_or("missing solar BC")?;
        assert!((sun_bc - (-0.085)).abs() < 0.05, "sun_bc={sun_bc}");
        assert!(bolometric_correction_from_temperature(0.0).is_none());
        assert!(bolometric_correction_from_temperature(100_000.0).is_none());
        Ok(())
    }
}
