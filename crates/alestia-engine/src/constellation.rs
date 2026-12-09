//! The 88 IAU constellations and case-insensitive prefix parser.
//!
//! Matches Celestia's `src/celengine/constellation.cpp` and `test/unit/constellation_test.cpp`.

/// Metadata for one of the 88 IAU constellations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Constellation {
    /// Nominative Latin name (e.g. `"Canis Major"`).
    pub name: &'static str,
    /// Genitive Latin form (e.g. `"Canis Majoris"`).
    pub genitive: &'static str,
    /// Standard 3-letter IAU abbreviation (e.g. `"CMa"`).
    pub abbrev: &'static str,
}

impl Constellation {
    /// Look up a constellation by its 3-letter IAU abbreviation (case-insensitive).
    #[must_use]
    pub fn by_abbrev(abbrev: &str) -> Option<&'static Self> {
        CONSTELLATIONS
            .iter()
            .find(|c| c.abbrev.eq_ignore_ascii_case(abbrev))
    }

    /// Look up a constellation by name, genitive, or abbreviation (exact, case-insensitive).
    #[must_use]
    pub fn by_name(name: &str) -> Option<&'static Self> {
        CONSTELLATIONS.iter().find(|c| {
            c.name.eq_ignore_ascii_case(name)
                || c.genitive.eq_ignore_ascii_case(name)
                || c.abbrev.eq_ignore_ascii_case(name)
        })
    }
}

/// All 88 IAU constellations in Celestia's canonical order.
pub const CONSTELLATIONS: [Constellation; 88] = [
    Constellation {
        name: "Aries",
        genitive: "Arietis",
        abbrev: "Ari",
    },
    Constellation {
        name: "Taurus",
        genitive: "Tauri",
        abbrev: "Tau",
    },
    Constellation {
        name: "Gemini",
        genitive: "Geminorum",
        abbrev: "Gem",
    },
    Constellation {
        name: "Cancer",
        genitive: "Cancri",
        abbrev: "Cnc",
    },
    Constellation {
        name: "Leo",
        genitive: "Leonis",
        abbrev: "Leo",
    },
    Constellation {
        name: "Virgo",
        genitive: "Virginis",
        abbrev: "Vir",
    },
    Constellation {
        name: "Libra",
        genitive: "Librae",
        abbrev: "Lib",
    },
    Constellation {
        name: "Scorpius",
        genitive: "Scorpii",
        abbrev: "Sco",
    },
    Constellation {
        name: "Sagittarius",
        genitive: "Sagittarii",
        abbrev: "Sgr",
    },
    Constellation {
        name: "Capricornus",
        genitive: "Capricorni",
        abbrev: "Cap",
    },
    Constellation {
        name: "Aquarius",
        genitive: "Aquarii",
        abbrev: "Aqr",
    },
    Constellation {
        name: "Pisces",
        genitive: "Piscium",
        abbrev: "Psc",
    },
    Constellation {
        name: "Ursa Major",
        genitive: "Ursae Majoris",
        abbrev: "UMa",
    },
    Constellation {
        name: "Ursa Minor",
        genitive: "Ursae Minoris",
        abbrev: "UMi",
    },
    Constellation {
        name: "Bootes",
        genitive: "Bootis",
        abbrev: "Boo",
    },
    Constellation {
        name: "Orion",
        genitive: "Orionis",
        abbrev: "Ori",
    },
    Constellation {
        name: "Canis Major",
        genitive: "Canis Majoris",
        abbrev: "CMa",
    },
    Constellation {
        name: "Canis Minor",
        genitive: "Canis Minoris",
        abbrev: "CMi",
    },
    Constellation {
        name: "Lepus",
        genitive: "Leporis",
        abbrev: "Lep",
    },
    Constellation {
        name: "Perseus",
        genitive: "Persei",
        abbrev: "Per",
    },
    Constellation {
        name: "Andromeda",
        genitive: "Andromedae",
        abbrev: "And",
    },
    Constellation {
        name: "Cassiopeia",
        genitive: "Cassiopeiae",
        abbrev: "Cas",
    },
    Constellation {
        name: "Cepheus",
        genitive: "Cephei",
        abbrev: "Cep",
    },
    Constellation {
        name: "Cetus",
        genitive: "Ceti",
        abbrev: "Cet",
    },
    Constellation {
        name: "Pegasus",
        genitive: "Pegasi",
        abbrev: "Peg",
    },
    Constellation {
        name: "Carina",
        genitive: "Carinae",
        abbrev: "Car",
    },
    Constellation {
        name: "Puppis",
        genitive: "Puppis",
        abbrev: "Pup",
    },
    Constellation {
        name: "Vela",
        genitive: "Velorum",
        abbrev: "Vel",
    },
    Constellation {
        name: "Hercules",
        genitive: "Herculis",
        abbrev: "Her",
    },
    Constellation {
        name: "Hydra",
        genitive: "Hydrae",
        abbrev: "Hya",
    },
    Constellation {
        name: "Centaurus",
        genitive: "Centauri",
        abbrev: "Cen",
    },
    Constellation {
        name: "Lupus",
        genitive: "Lupi",
        abbrev: "Lup",
    },
    Constellation {
        name: "Ara",
        genitive: "Arae",
        abbrev: "Ara",
    },
    Constellation {
        name: "Ophiuchus",
        genitive: "Ophiuchi",
        abbrev: "Oph",
    },
    Constellation {
        name: "Serpens",
        genitive: "Serpentis",
        abbrev: "Ser",
    },
    Constellation {
        name: "Aquila",
        genitive: "Aquilae",
        abbrev: "Aql",
    },
    Constellation {
        name: "Auriga",
        genitive: "Aurigae",
        abbrev: "Aur",
    },
    Constellation {
        name: "Corona Australis",
        genitive: "Coronae Australis",
        abbrev: "CrA",
    },
    Constellation {
        name: "Corona Borealis",
        genitive: "Coronae Borealis",
        abbrev: "CrB",
    },
    Constellation {
        name: "Corvus",
        genitive: "Corvi",
        abbrev: "Crv",
    },
    Constellation {
        name: "Crater",
        genitive: "Crateris",
        abbrev: "Crt",
    },
    Constellation {
        name: "Cygnus",
        genitive: "Cygni",
        abbrev: "Cyg",
    },
    Constellation {
        name: "Delphinus",
        genitive: "Delphini",
        abbrev: "Del",
    },
    Constellation {
        name: "Draco",
        genitive: "Draconis",
        abbrev: "Dra",
    },
    Constellation {
        name: "Equuleus",
        genitive: "Equulei",
        abbrev: "Equ",
    },
    Constellation {
        name: "Eridanus",
        genitive: "Eridani",
        abbrev: "Eri",
    },
    Constellation {
        name: "Lyra",
        genitive: "Lyrae",
        abbrev: "Lyr",
    },
    Constellation {
        name: "Piscis Austrinus",
        genitive: "Piscis Austrini",
        abbrev: "PsA",
    },
    Constellation {
        name: "Sagitta",
        genitive: "Sagittae",
        abbrev: "Sge",
    },
    Constellation {
        name: "Triangulum",
        genitive: "Trianguli",
        abbrev: "Tri",
    },
    Constellation {
        name: "Antlia",
        genitive: "Antliae",
        abbrev: "Ant",
    },
    Constellation {
        name: "Apus",
        genitive: "Apodis",
        abbrev: "Aps",
    },
    Constellation {
        name: "Caelum",
        genitive: "Caeli",
        abbrev: "Cae",
    },
    Constellation {
        name: "Camelopardalis",
        genitive: "Camelopardalis",
        abbrev: "Cam",
    },
    Constellation {
        name: "Canes Venatici",
        genitive: "Canum Venaticorum",
        abbrev: "CVn",
    },
    Constellation {
        name: "Chamaeleon",
        genitive: "Chamaeleontis",
        abbrev: "Cha",
    },
    Constellation {
        name: "Circinus",
        genitive: "Circini",
        abbrev: "Cir",
    },
    Constellation {
        name: "Columba",
        genitive: "Columbae",
        abbrev: "Col",
    },
    Constellation {
        name: "Coma Berenices",
        genitive: "Comae Berenices",
        abbrev: "Com",
    },
    Constellation {
        name: "Crux",
        genitive: "Crucis",
        abbrev: "Cru",
    },
    Constellation {
        name: "Dorado",
        genitive: "Doradus",
        abbrev: "Dor",
    },
    Constellation {
        name: "Fornax",
        genitive: "Fornacis",
        abbrev: "For",
    },
    Constellation {
        name: "Grus",
        genitive: "Gruis",
        abbrev: "Gru",
    },
    Constellation {
        name: "Horologium",
        genitive: "Horologii",
        abbrev: "Hor",
    },
    Constellation {
        name: "Hydrus",
        genitive: "Hydri",
        abbrev: "Hyi",
    },
    Constellation {
        name: "Indus",
        genitive: "Indi",
        abbrev: "Ind",
    },
    Constellation {
        name: "Lacerta",
        genitive: "Lacertae",
        abbrev: "Lac",
    },
    Constellation {
        name: "Leo Minor",
        genitive: "Leonis Minoris",
        abbrev: "LMi",
    },
    Constellation {
        name: "Lynx",
        genitive: "Lyncis",
        abbrev: "Lyn",
    },
    Constellation {
        name: "Microscopium",
        genitive: "Microscopii",
        abbrev: "Mic",
    },
    Constellation {
        name: "Monoceros",
        genitive: "Monocerotis",
        abbrev: "Mon",
    },
    Constellation {
        name: "Mensa",
        genitive: "Mensae",
        abbrev: "Men",
    },
    Constellation {
        name: "Musca",
        genitive: "Muscae",
        abbrev: "Mus",
    },
    Constellation {
        name: "Norma",
        genitive: "Normae",
        abbrev: "Nor",
    },
    Constellation {
        name: "Octans",
        genitive: "Octantis",
        abbrev: "Oct",
    },
    Constellation {
        name: "Pavo",
        genitive: "Pavonis",
        abbrev: "Pav",
    },
    Constellation {
        name: "Phoenix",
        genitive: "Phoenicis",
        abbrev: "Phe",
    },
    Constellation {
        name: "Pictor",
        genitive: "Pictoris",
        abbrev: "Pic",
    },
    Constellation {
        name: "Pyxis",
        genitive: "Pyxidis",
        abbrev: "Pyx",
    },
    Constellation {
        name: "Reticulum",
        genitive: "Reticuli",
        abbrev: "Ret",
    },
    Constellation {
        name: "Sculptor",
        genitive: "Sculptoris",
        abbrev: "Scl",
    },
    Constellation {
        name: "Scutum",
        genitive: "Scuti",
        abbrev: "Sct",
    },
    Constellation {
        name: "Sextans",
        genitive: "Sextantis",
        abbrev: "Sex",
    },
    Constellation {
        name: "Telescopium",
        genitive: "Telescopii",
        abbrev: "Tel",
    },
    Constellation {
        name: "Triangulum Australe",
        genitive: "Trianguli Australis",
        abbrev: "TrA",
    },
    Constellation {
        name: "Tucana",
        genitive: "Tucanae",
        abbrev: "Tuc",
    },
    Constellation {
        name: "Volans",
        genitive: "Volantis",
        abbrev: "Vol",
    },
    Constellation {
        name: "Vulpecula",
        genitive: "Vulpeculae",
        abbrev: "Vul",
    },
];

/// Parse a leading constellation name, genitive, or 3-letter abbreviation (case-insensitive).
///
/// Returns `(canonical_abbrev, remaining_suffix)`. When multiple entries share a prefix
/// (such as `"Leo"` vs `"Leo Minor"` or `"Triangulum"` vs `"Triangulum Australe"`),
/// the longest matching prefix wins. If nothing matches, returns `("", input)`.
#[must_use]
pub fn parse_constellation(input: &str) -> (&'static str, &str) {
    let mut best_len = 0_usize;
    let mut best_abbrev = "";

    for c in &CONSTELLATIONS {
        for candidate in [c.name, c.genitive, c.abbrev] {
            let len = candidate.len();
            if len > best_len
                && input
                    .get(..len)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(candidate))
            {
                best_len = len;
                best_abbrev = c.abbrev;
            }
        }
    }

    if best_len == 0 {
        ("", input)
    } else {
        (best_abbrev, &input[best_len..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_constellation_names() {
        for c in &CONSTELLATIONS {
            assert_eq!(parse_constellation(c.name), (c.abbrev, ""));
            assert_eq!(
                parse_constellation(&c.name.to_ascii_uppercase()),
                (c.abbrev, "")
            );
            assert_eq!(
                parse_constellation(&c.name.to_ascii_lowercase()),
                (c.abbrev, "")
            );
            let suffixed = format!("{}xyz", c.name);
            assert_eq!(parse_constellation(&suffixed), (c.abbrev, "xyz"));
        }
    }

    #[test]
    fn parse_all_constellation_genitives() {
        for c in &CONSTELLATIONS {
            assert_eq!(parse_constellation(c.genitive), (c.abbrev, ""));
            assert_eq!(
                parse_constellation(&c.genitive.to_ascii_uppercase()),
                (c.abbrev, "")
            );
            assert_eq!(
                parse_constellation(&c.genitive.to_ascii_lowercase()),
                (c.abbrev, "")
            );
            let suffixed = format!("{}xyz", c.genitive);
            assert_eq!(parse_constellation(&suffixed), (c.abbrev, "xyz"));
        }
    }

    #[test]
    fn parse_all_constellation_abbreviations() {
        for c in &CONSTELLATIONS {
            assert_eq!(parse_constellation(c.abbrev), (c.abbrev, ""));
            assert_eq!(
                parse_constellation(&c.abbrev.to_ascii_uppercase()),
                (c.abbrev, "")
            );
            assert_eq!(
                parse_constellation(&c.abbrev.to_ascii_lowercase()),
                (c.abbrev, "")
            );
            let suffixed = format!("{} A", c.abbrev);
            assert_eq!(parse_constellation(&suffixed), (c.abbrev, " A"));
        }
    }

    #[test]
    fn parse_invalid_and_prefix_cases() {
        assert_eq!(parse_constellation("xyz"), ("", "xyz"));
        assert_eq!(parse_constellation("pyxies"), ("Pyx", "ies"));
        assert_eq!(
            Constellation::by_abbrev("cma").map(|c| c.name),
            Some("Canis Major")
        );
        assert_eq!(
            Constellation::by_name("ursae majoris").map(|c| c.abbrev),
            Some("UMa")
        );
    }
}
