//! Interactive Star Browser, Solar System Browser, DSO Browser, Tour Guide, and
//! `favorites.cel` Bookmarks persistence (`FR-043`, `US-S11-03`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use alestia_engine::DsoType;
use alestia_util::{Parser, TokenType, Value, strnatcmp};

/// Filter mode for [`StarBrowser`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StarBrowserFilter {
    /// Sort ascending by distance from observer.
    #[default]
    Nearest,
    /// Sort ascending by apparent visual magnitude (brightest first).
    Brightest,
    /// Include only stars with known orbiting planetary systems.
    WithPlanets,
}

/// Summary row displayed in [`StarBrowser`].
#[derive(Clone, Debug, PartialEq)]
pub struct StarBrowserEntry {
    /// Display name (e.g. `"Sirius"`, `"Proxima Centauri"`).
    pub name: String,
    /// Distance from observer in light-years.
    pub distance_ly: f64,
    /// Apparent visual magnitude.
    pub apparent_mag: f32,
    /// Absolute visual magnitude.
    pub abs_mag: f32,
    /// Spectral classification string (e.g. `"G2V"`, `"A1V"`).
    pub spectral_type: String,
    /// Whether this star has planets in the loaded catalog.
    pub has_planets: bool,
}

/// Star Browser state managing Nearest / Brightest / With-Planets queries (`FR-043`).
#[derive(Clone, Debug, Default)]
pub struct StarBrowser {
    /// Active filter tab.
    pub filter: StarBrowserFilter,
    /// Maximum rows displayed (default `100`).
    pub max_results: usize,
    /// Complete source star rows.
    pub entries: Vec<StarBrowserEntry>,
    /// Currently selected row name.
    pub selected: Option<String>,
}

impl StarBrowser {
    /// Construct a [`StarBrowser`] with up to `max_results` visible rows.
    #[must_use]
    pub const fn new(entries: Vec<StarBrowserEntry>, max_results: usize) -> Self {
        Self {
            filter: StarBrowserFilter::Nearest,
            max_results,
            entries,
            selected: None,
        }
    }

    /// Compute the filtered, sorted star list for the active [`StarBrowserFilter`].
    #[must_use]
    pub fn visible_entries(&self) -> Vec<&StarBrowserEntry> {
        let mut list: Vec<&StarBrowserEntry> = self
            .entries
            .iter()
            .filter(|e| self.filter != StarBrowserFilter::WithPlanets || e.has_planets)
            .collect();

        match self.filter {
            StarBrowserFilter::Nearest | StarBrowserFilter::WithPlanets => {
                list.sort_by(|a, b| a.distance_ly.total_cmp(&b.distance_ly));
            }
            StarBrowserFilter::Brightest => {
                list.sort_by(|a, b| a.apparent_mag.total_cmp(&b.apparent_mag));
            }
        }
        list.truncate(self.max_results.max(1));
        list
    }
}

/// Tree node inside [`SolarSystemBrowser`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolarSystemNode {
    /// Display name (e.g. `"Earth"`, `"Moon"`).
    pub name: String,
    /// Canonical slash-delimited Celestia path (e.g. `"Sol/Earth/Moon"`).
    pub path: String,
    /// Object class label (`"Planet"`, `"Moon"`, `"Spacecraft"`, etc.).
    pub class_label: String,
    /// Child orbiting bodies.
    pub children: Vec<Self>,
}

/// Hierarchical Solar System tree browser (`FR-043`).
#[derive(Clone, Debug, Default)]
pub struct SolarSystemBrowser {
    /// Root star nodes.
    pub roots: Vec<SolarSystemNode>,
    /// Currently selected canonical path.
    pub selected_path: Option<String>,
}

impl SolarSystemBrowser {
    /// Build a hierarchical tree from `(parent_path, name, class_label)` tuples.
    #[must_use]
    pub fn from_flat(items: &[(&str, &str, &str)]) -> Self {
        fn build_children(
            parent_key: &str,
            map: &BTreeMap<String, Vec<(String, String, String)>>,
        ) -> Vec<SolarSystemNode> {
            let Some(children) = map.get(parent_key) else {
                return Vec::new();
            };
            children
                .iter()
                .map(|(name, path, class_label)| SolarSystemNode {
                    name: name.clone(),
                    path: path.clone(),
                    class_label: class_label.clone(),
                    children: build_children(path, map),
                })
                .collect()
        }

        let mut by_parent: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
        for &(parent, name, class_label) in items {
            let full_path = if parent.is_empty() {
                name.to_owned()
            } else {
                format!("{parent}/{name}")
            };
            by_parent.entry(parent.to_owned()).or_default().push((
                name.to_owned(),
                full_path,
                class_label.to_owned(),
            ));
        }

        Self {
            roots: build_children("", &by_parent),
            selected_path: None,
        }
    }

    /// Flatten all canonical paths in depth-first traversal order.
    #[must_use]
    pub fn flatten_paths(&self) -> Vec<&str> {
        fn walk<'a>(nodes: &'a [SolarSystemNode], out: &mut Vec<&'a str>) {
            for n in nodes {
                out.push(n.path.as_str());
                walk(&n.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.roots, &mut out);
        out
    }
}

/// Row displayed in [`DsoBrowser`].
#[derive(Clone, Debug, PartialEq)]
pub struct DsoBrowserEntry {
    /// Primary catalog name (e.g. `"M 31"`, `"NGC 1976"`).
    pub name: String,
    /// DSO category.
    pub kind: DsoType,
    /// Distance in light-years.
    pub distance_ly: f64,
    /// Apparent magnitude.
    pub apparent_mag: f32,
}

/// Deep-Sky Object browser supporting category filtering and natural sorting (`FR-043`).
#[derive(Clone, Debug, Default)]
pub struct DsoBrowser {
    /// Optional DSO type filter (`None` shows all DSOs).
    pub filter_type: Option<DsoType>,
    /// Case-insensitive substring filter.
    pub query: String,
    /// Source DSO entries.
    pub entries: Vec<DsoBrowserEntry>,
    /// Selected DSO name.
    pub selected: Option<String>,
}

impl DsoBrowser {
    /// Return matching DSOs sorted naturally by name (`M 2` before `M 10` before `M 31`).
    #[must_use]
    pub fn visible_entries(&self) -> Vec<&DsoBrowserEntry> {
        let q = self.query.to_ascii_lowercase();
        let mut out: Vec<&DsoBrowserEntry> = self
            .entries
            .iter()
            .filter(|e| self.filter_type.is_none_or(|t| e.kind == t))
            .filter(|e| q.is_empty() || e.name.to_ascii_lowercase().contains(&q))
            .collect();
        out.sort_by(|a, b| strnatcmp(&a.name, &b.name));
        out
    }
}

/// Single destination entry in Celestia's Tour Guide (`guide.cel`).
#[derive(Clone, Debug, PartialEq)]
pub struct TourDestination {
    /// Display title.
    pub name: String,
    /// Target object path (e.g. `"Sol/Saturn"`).
    pub target: String,
    /// Arrival distance in km.
    pub distance_km: f64,
    /// Short educational description.
    pub description: String,
}

/// Tour Guide browser state (`guide.cel`, `FR-043`).
#[derive(Clone, Debug, Default)]
pub struct TourGuide {
    /// Ordered tour destinations.
    pub destinations: Vec<TourDestination>,
    /// Selected destination index.
    pub selected_index: usize,
}

impl TourGuide {
    /// Return the currently selected destination, if any.
    #[must_use]
    pub fn current(&self) -> Option<&TourDestination> {
        self.destinations.get(self.selected_index)
    }
}

/// Single Celestia bookmark stored in `favorites.cel` (`US-S11-03`, `FR-043`).
#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    /// User-visible bookmark title.
    pub name: String,
    /// Optional parent folder name.
    pub parent_folder: String,
    /// `true` if this entry represents a bookmark folder rather than a location.
    pub is_folder: bool,
    /// Base coordinate frame (`"follow"`, `"sync"`, `"chase"`, `"lock"`, `"universal"`).
    pub coordinate_system: String,
    /// Target selection path (e.g. `"Sol/Earth"`).
    pub selection: String,
    /// Julian Date TDB timestamp.
    pub time_jd: f64,
    /// Complete `cel://` URI snapshot.
    pub url: String,
}

/// Parse Celestia `favorites.cel` bookmarks file text into a [`Vec<Bookmark>`].
#[must_use]
pub fn parse_favorites_cel(input: &str) -> Vec<Bookmark> {
    let mut parser = Parser::from_str(input);
    let mut bookmarks = Vec::new();

    loop {
        let tok = parser.tokenizer_mut().next_token();
        if tok == TokenType::End {
            break;
        }
        if tok != TokenType::String {
            continue;
        }
        let name = parser.tokenizer().string_value().unwrap_or("").to_owned();
        let Ok(Value::Hash(props)) = parser.read_value() else {
            continue;
        };

        bookmarks.push(Bookmark {
            name,
            parent_folder: props.get_string("parentFolder").unwrap_or("").to_owned(),
            is_folder: props.get_bool("isFolder").unwrap_or(false),
            coordinate_system: props.get_string("base").unwrap_or("follow").to_owned(),
            selection: props.get_string("selection").unwrap_or("").to_owned(),
            time_jd: props.get_number("time").unwrap_or(2_451_545.0),
            url: props.get_string("url").unwrap_or("").to_owned(),
        });
    }

    bookmarks
}

/// Serialize a slice of [`Bookmark`]s into Celestia's `favorites.cel` text format.
#[must_use]
pub fn write_favorites_cel(bookmarks: &[Bookmark]) -> String {
    let mut out = String::new();
    for bm in bookmarks {
        out.push('"');
        out.push_str(&bm.name.replace('"', "\\\""));
        out.push_str("\" {\n");
        if bm.is_folder {
            out.push_str("\tisFolder true\n");
        }
        if !bm.parent_folder.is_empty() {
            let _ = writeln!(
                out,
                "\tparentFolder \"{}\"",
                bm.parent_folder.replace('"', "\\\"")
            );
        }
        if !bm.is_folder {
            let _ = writeln!(out, "\tbase \"{}\"", bm.coordinate_system);
            let _ = writeln!(out, "\tselection \"{}\"", bm.selection.replace('"', "\\\""));
            let _ = writeln!(out, "\ttime {:.6}", bm.time_jd);
            let _ = writeln!(out, "\turl \"{}\"", bm.url.replace('"', "\\\""));
        }
        out.push_str("}\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "end-to-end test covering star, solar-system, DSO browsers, and cel:// favorites"
    )]
    fn star_solar_system_dso_browsers_and_favorites_cel_roundtrip() {
        // Star Browser: Nearest, Brightest, WithPlanets
        let mut sb = StarBrowser::new(
            vec![
                StarBrowserEntry {
                    name: String::from("Sirius"),
                    distance_ly: 8.6,
                    apparent_mag: -1.46,
                    abs_mag: 1.42,
                    spectral_type: String::from("A1V"),
                    has_planets: false,
                },
                StarBrowserEntry {
                    name: String::from("Proxima Centauri"),
                    distance_ly: 4.24,
                    apparent_mag: 11.13,
                    abs_mag: 15.5,
                    spectral_type: String::from("M5.5V"),
                    has_planets: true,
                },
                StarBrowserEntry {
                    name: String::from("51 Pegasi"),
                    distance_ly: 50.6,
                    apparent_mag: 5.46,
                    abs_mag: 4.51,
                    spectral_type: String::from("G2V"),
                    has_planets: true,
                },
            ],
            100,
        );
        assert_eq!(sb.visible_entries()[0].name, "Proxima Centauri");
        sb.filter = StarBrowserFilter::Brightest;
        assert_eq!(sb.visible_entries()[0].name, "Sirius");
        sb.filter = StarBrowserFilter::WithPlanets;
        assert_eq!(sb.visible_entries().len(), 2);

        // Solar System Browser hierarchy
        let ssb = SolarSystemBrowser::from_flat(&[
            ("", "Sol", "Star"),
            ("Sol", "Earth", "Planet"),
            ("Sol/Earth", "Moon", "Moon"),
            ("Sol", "Saturn", "Planet"),
            ("Sol/Saturn", "Titan", "Moon"),
        ]);
        let flat = ssb.flatten_paths();
        assert_eq!(
            flat,
            vec![
                "Sol",
                "Sol/Earth",
                "Sol/Earth/Moon",
                "Sol/Saturn",
                "Sol/Saturn/Titan"
            ]
        );

        // DSO Browser filtering + natural sort
        let db = DsoBrowser {
            filter_type: Some(DsoType::Galaxy),
            query: String::from("m "),
            entries: vec![
                DsoBrowserEntry {
                    name: String::from("M 31"),
                    kind: DsoType::Galaxy,
                    distance_ly: 2.5e6,
                    apparent_mag: 3.4,
                },
                DsoBrowserEntry {
                    name: String::from("M 3"),
                    kind: DsoType::Globular,
                    distance_ly: 33_900.0,
                    apparent_mag: 6.2,
                },
                DsoBrowserEntry {
                    name: String::from("M 8"),
                    kind: DsoType::Nebula,
                    distance_ly: 4_100.0,
                    apparent_mag: 6.0,
                },
                DsoBrowserEntry {
                    name: String::from("M 4"),
                    kind: DsoType::Galaxy,
                    distance_ly: 1.0e6,
                    apparent_mag: 8.0,
                },
            ],
            selected: None,
        };
        let names: Vec<&str> = db
            .visible_entries()
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, vec!["M 4", "M 31"]);

        // favorites.cel persistence round-trip
        let bookmarks = vec![
            Bookmark {
                name: String::from("Solar System"),
                parent_folder: String::new(),
                is_folder: true,
                coordinate_system: String::from("follow"),
                selection: String::new(),
                time_jd: 2_451_545.0,
                url: String::new(),
            },
            Bookmark {
                name: String::from("Saturn Rings"),
                parent_folder: String::from("Solar System"),
                is_folder: false,
                coordinate_system: String::from("follow"),
                selection: String::from("Sol/Saturn"),
                time_jd: 2_460_409.261_99,
                url: String::from("cel://Follow/Sol:Saturn/2024-04-08T18:17:16Z?fov=45"),
            },
        ];
        let serialized = write_favorites_cel(&bookmarks);
        let parsed = parse_favorites_cel(&serialized);
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_folder);
        assert_eq!(parsed[1].name, "Saturn Rings");
        assert_eq!(parsed[1].parent_folder, "Solar System");
        assert_eq!(parsed[1].selection, "Sol/Saturn");
        assert_eq!(parsed[1].url, bookmarks[1].url);
    }
}
