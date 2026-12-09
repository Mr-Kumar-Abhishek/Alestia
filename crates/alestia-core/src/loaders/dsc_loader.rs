//! Deep-sky catalog (`.dsc`), constellation asterisms (`asterisms.dat`), and
//! constellation boundaries (`boundaries.dat`) loaders (`FR-020`).
//!
//! Matches Celestia's `DSODatabaseBuilder`, `ReadAsterismList`, and `ReadBoundaries`.

use alestia_astro::{
    DEG_PER_HRA, KM_PER_LY, equatorial_to_celestial_cart, equatorial_to_celestial_cart_f32,
};
use alestia_engine::units::{get_angle, get_length, get_length_vec3};
use alestia_engine::{
    Asterism, AsterismChain, AsterismList, BOUNDARIES_DRAW_DISTANCE, BoundaryChain, CategoryObject,
    ConstellationBoundaries, DSO_DEFAULT_ABS_MAGNITUDE, DeepSkyObject, DsoDatabase, DsoDetails,
    DsoType, GalaxyType, StarDatabase, UserCategoryManager,
};
use alestia_math::{DVec3, Quat, Vec3, deg_to_rad_f32};
use alestia_util::{
    AssociativeArray, Parser, TokenType, Tokenizer, Value, replace_greek_letter_abbr,
};

use crate::loaders::{Diagnostic, LoaderError, apply_categories_from_hash, split_colon_names};

const MAX_DSO_NAMES: usize = 16;

/// Load deep-sky objects from a `.dsc` catalog into `dso_db` and `categories`.
///
/// Returns the number of deep-sky objects added.
///
/// # Errors
/// Returns [`LoaderError`] on fatal `.dsc` syntax errors.
pub fn load_dsc(
    input: &str,
    dso_db: &mut DsoDatabase,
    categories: &mut UserCategoryManager,
    diagnostics: &mut Vec<Diagnostic>,
    domain: &str,
) -> Result<usize, LoaderError> {
    let mut parser = Parser::from_str(input);
    let mut loaded = 0_usize;

    while parser.tokenizer_mut().next_token() != TokenType::End {
        let line = parser.tokenizer().line_number();
        let obj_type = parser
            .tokenizer()
            .name_value()
            .ok_or_else(|| {
                LoaderError::InvalidFormat(format!("line {line}: expected DSO type name"))
            })?
            .to_owned();

        parser.tokenizer_mut().next_token();
        let raw_name = parser
            .tokenizer()
            .string_value()
            .ok_or_else(|| {
                LoaderError::InvalidFormat(format!("line {line}: expected DSO name string"))
            })?
            .to_owned();

        let val = parser.read_value()?;
        let Value::Hash(params) = val else {
            return Err(LoaderError::InvalidFormat(format!(
                "line {line}: expected '{{ ... }}' block for DSO '{raw_name}'"
            )));
        };

        let Some(dso_type) = DsoType::parse(&obj_type) else {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                format!("unknown DSO type '{obj_type}' for '{raw_name}'"),
            ));
            continue;
        };

        let dso = build_dso(dso_type, &raw_name, &params);
        let id = dso_db.insert(dso);
        apply_categories_from_hash(&params, &CategoryObject::Dso(id), categories, domain);
        loaded += 1;
    }

    Ok(loaded)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "DSO visual parameters stored as f32 matching Celestia DeepSkyObject"
)]
fn build_dso(dso_type: DsoType, raw_name: &str, params: &AssociativeArray) -> DeepSkyObject {
    let position = if let Some(pos) = get_length_vec3(params, "Position", KM_PER_LY, KM_PER_LY) {
        DVec3::new(pos[0], pos[1], pos[2])
    } else {
        let distance = get_length(params, "Distance", KM_PER_LY, KM_PER_LY).unwrap_or(1.0);
        let ra = get_angle(params, "RA", DEG_PER_HRA, 1.0).unwrap_or(0.0);
        let dec = get_angle(params, "Dec", 1.0, 1.0).unwrap_or(0.0);
        equatorial_to_celestial_cart(ra, dec, distance)
    };

    let axis_arr = params.get_vec3("Axis").unwrap_or([1.0, 0.0, 0.0]);
    let axis_v = Vec3::new(axis_arr[0] as f32, axis_arr[1] as f32, axis_arr[2] as f32);
    let axis_unit = if axis_v.length_squared() > 0.0 {
        axis_v.normalize()
    } else {
        Vec3::X
    };
    let angle_rad = deg_to_rad_f32(get_angle(params, "Angle", 1.0, 1.0).unwrap_or(0.0) as f32);
    let orientation = Quat::from_axis_angle(axis_unit, angle_rad);

    let radius_ly = get_length(params, "Radius", KM_PER_LY, KM_PER_LY).unwrap_or(1.0) as f32;
    let abs_mag = params
        .get_number("AbsMag")
        .map_or(DSO_DEFAULT_ABS_MAGNITUDE, |v| v as f32);

    let details = match dso_type {
        DsoType::Galaxy => DsoDetails::Galaxy {
            galaxy_type: params
                .get_string("Type")
                .map_or(GalaxyType::Unknown, GalaxyType::parse),
            detail: params.get_number("Detail").unwrap_or(1.0) as f32,
        },
        DsoType::Globular => DsoDetails::Globular {
            core_radius: params.get_number("CoreRadius").unwrap_or(0.5) as f32,
            king_concentration: params.get_number("KingConcentration").unwrap_or(1.5) as f32,
            detail: params.get_number("Detail").unwrap_or(1.0) as f32,
        },
        DsoType::OpenCluster => DsoDetails::OpenCluster,
        DsoType::Nebula => DsoDetails::Nebula {
            mesh: params.get_string("Mesh").map(str::to_owned),
        },
    };

    DeepSkyObject {
        catalog_number: 0,
        names: split_colon_names(raw_name, MAX_DSO_NAMES),
        position,
        orientation,
        radius_ly,
        abs_mag,
        visible: params.get_bool("Visible").unwrap_or(true),
        clickable: params.get_bool("Clickable").unwrap_or(true),
        info_url: params.get_string("InfoURL").map(str::to_owned),
        details,
    }
}

/// Parse an `asterisms.dat` file, resolving star names against `star_db`.
///
/// Matches Celestia's `ReadAsterismList` (`src/celengine/asterism.cpp`), skipping chains with
/// fewer than two resolved stars and emitting warnings for unresolved star names.
///
/// # Errors
/// Returns [`LoaderError`] if the top-level array syntax is malformed.
pub fn load_asterisms(
    input: &str,
    star_db: &StarDatabase,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<AsterismList, LoaderError> {
    let mut tokenizer = Tokenizer::from_str(input);
    let mut asterisms = AsterismList::new();

    while tokenizer.next_token() != TokenType::End {
        let line = tokenizer.line_number();
        let Some(ast_name) = tokenizer.string_value().map(str::to_owned) else {
            return Err(LoaderError::InvalidFormat(format!(
                "asterisms.dat line {line}: expected asterism name string"
            )));
        };

        if tokenizer.next_token() != TokenType::BeginArray {
            return Err(LoaderError::InvalidFormat(format!(
                "asterisms.dat line {}: expected '[' for asterism '{ast_name}'",
                tokenizer.line_number()
            )));
        }

        let chains = read_asterism_chains(&mut tokenizer, star_db, &ast_name, diagnostics)?;
        if chains.is_empty() {
            diagnostics.push(Diagnostic::warning(
                Some(line),
                format!("no valid chains found for asterism '{ast_name}'"),
            ));
        } else {
            asterisms.push(Asterism::new(ast_name, chains));
        }
    }

    Ok(asterisms)
}

fn read_asterism_chains(
    tokenizer: &mut Tokenizer<'_>,
    star_db: &StarDatabase,
    ast_name: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<AsterismChain>, LoaderError> {
    let mut chains = Vec::new();
    loop {
        let tok = tokenizer.next_token();
        if tok == TokenType::EndArray {
            break;
        }
        if tok != TokenType::BeginArray {
            return Err(LoaderError::InvalidFormat(format!(
                "asterisms.dat line {}: expected '[' for chain in '{ast_name}'",
                tokenizer.line_number()
            )));
        }

        let mut chain = AsterismChain::new();
        loop {
            let item_tok = tokenizer.next_token();
            if item_tok == TokenType::EndArray {
                break;
            }
            let Some(star_name) = tokenizer.string_value().map(str::to_owned) else {
                return Err(LoaderError::InvalidFormat(format!(
                    "asterisms.dat line {}: expected star name string in '{ast_name}'",
                    tokenizer.line_number()
                )));
            };

            let star = star_db.find_by_name(&star_name).or_else(|| {
                let expanded = replace_greek_letter_abbr(&star_name);
                star_db.find_by_name(&expanded)
            });

            if let Some(found) = star {
                chain.push(found.position());
            } else {
                diagnostics.push(Diagnostic::warning(
                    Some(tokenizer.line_number()),
                    format!("star '{star_name}' not found for asterism '{ast_name}'"),
                ));
            }
        }

        if chain.len() > 1 {
            chains.push(chain);
        } else {
            diagnostics.push(Diagnostic::warning(
                Some(tokenizer.line_number()),
                format!("skipping chain with < 2 stars in asterism '{ast_name}'"),
            ));
        }
    }
    Ok(chains)
}

/// Parse IAU constellation boundary polylines from `boundaries.dat`.
///
/// Format: whitespace-separated `<RA_hours> <Dec_deg> <3-letter-abbrev> [unused]` per line,
/// with `#` comments and optional `"XXX"` terminator sentinel.
#[must_use]
pub fn load_boundaries(input: &str) -> ConstellationBoundaries {
    let mut chains: Vec<BoundaryChain> = Vec::new();
    let mut current_chain: BoundaryChain = Vec::new();
    let mut last_constellation = String::new();

    for raw_line in input.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(ra_str) = fields.next() else {
            break;
        };
        let Some(dec_str) = fields.next() else {
            break;
        };
        let Some(constellation) = fields.next() else {
            break;
        };

        let Ok(ra) = ra_str.parse::<f32>() else {
            break;
        };
        let Ok(dec) = dec_str.parse::<f32>() else {
            break;
        };
        if constellation == "XXX" {
            break;
        }

        if constellation != last_constellation {
            if current_chain.len() > 1 {
                chains.push(std::mem::take(&mut current_chain));
            } else {
                current_chain.clear();
            }
            last_constellation.clear();
            last_constellation.push_str(constellation);
        }

        let point = equatorial_to_celestial_cart_f32(ra, dec, BOUNDARIES_DRAW_DISTANCE);
        current_chain.push(point);
    }

    if current_chain.len() > 1 {
        chains.push(current_chain);
    }

    ConstellationBoundaries::new(chains)
}

#[cfg(test)]
mod tests {
    use alestia_engine::{Star, StarDetails, StellarClass};

    use super::*;

    #[test]
    fn loads_dsc_galaxies_globulars_open_clusters_and_nebulae() -> Result<(), String> {
        let dsc = r#"
        Galaxy "M 31:NGC 224:Andromeda Galaxy"
        {
            RA 0.7123
            Dec 41.269
            Distance 2.537e6
            Radius 110000
            AbsMag -21.5
            Axis [ 0.69 0.72 0.0 ]
            Angle 77.0
            Type "Sb"
            Category "Local Group"
        }

        Globular "M 13:NGC 6205"
        {
            RA 16.695
            Dec 36.46
            Distance 25100
            Radius 84
            CoreRadius 0.62
            KingConcentration 1.53
        }

        OpenCluster "M 45:Pleiades"
        {
            RA 3.79
            Dec 24.1167
            Distance 444
            Radius 17.5
        }

        Nebula "M 42:Orion Nebula"
        {
            RA 5.588
            Dec -5.391
            Distance 1344
            Radius 12
            Mesh "m42.cmod"
        }
        "#;

        let mut db = DsoDatabase::new();
        let mut cats = UserCategoryManager::new();
        let mut diags = Vec::new();
        let loaded =
            load_dsc(dsc, &mut db, &mut cats, &mut diags, "dsc").map_err(|e| e.to_string())?;
        assert_eq!(loaded, 4);
        assert!(diags.is_empty());

        let m31 = db
            .find_by_name("Andromeda Galaxy")
            .ok_or("missing Andromeda")?;
        assert_eq!(m31.primary_name(), "M 31");
        assert_eq!(
            m31.details,
            DsoDetails::Galaxy {
                galaxy_type: GalaxyType::Sb,
                detail: 1.0
            }
        );

        let m42 = db.find_by_name("M 42").ok_or("missing M 42")?;
        assert_eq!(
            m42.details,
            DsoDetails::Nebula {
                mesh: Some(String::from("m42.cmod"))
            }
        );

        let lg = cats.find("Local Group");
        assert!(cats.is_in_category(&CategoryObject::Dso(m31.catalog_number), lg));
        Ok(())
    }

    #[test]
    fn loads_asterisms_and_boundaries() -> Result<(), String> {
        let mut star_db = StarDatabase::new();
        let details = StarDetails::for_spectral_class(StellarClass::parse("B8Ia"));
        star_db.insert(Star::new(
            24436,
            Vec3::new(10.0, 20.0, 30.0),
            -6.7,
            details.clone(),
        ));
        star_db.insert(Star::new(27989, Vec3::new(15.0, 25.0, 35.0), -5.8, details));
        star_db.names_mut().add(24436, "Rigel");
        star_db.names_mut().add(27989, "ALF Ori");

        let asterisms_txt = r#"
        "Orion"
        [
            [ "Rigel" "Alpha Ori" ]
            [ "Missing Star" ]
        ]
        "#;
        let mut diags = Vec::new();
        let list =
            load_asterisms(asterisms_txt, &star_db, &mut diags).map_err(|e| e.to_string())?;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name(), "Orion");
        assert_eq!(list[0].chains().len(), 1);
        assert_eq!(list[0].chains()[0].len(), 2);
        assert!(!diags.is_empty());

        let boundaries_txt = "\
# IAU Boundaries sample
0.000000 +20.000000 AND O
1.000000 +20.000000 AND O
1.000000 +30.000000 AND O
5.000000 -10.000000 ORI O
6.000000 -10.000000 ORI O
0.000000 +0.000000 XXX O
";
        let bounds = load_boundaries(boundaries_txt);
        assert_eq!(bounds.len(), 2);
        assert_eq!(bounds.chains()[0].len(), 3);
        assert_eq!(bounds.chains()[1].len(), 2);
        assert!((bounds.chains()[0][0].length() - BOUNDARIES_DRAW_DISTANCE).abs() < 1.0);
        Ok(())
    }
}
