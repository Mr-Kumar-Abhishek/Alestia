//! Shared script execution host state bridging `.cel` and `.celx` scripts to `alestia-engine`.

use std::collections::BTreeMap;

use alestia_astro::J2000;
use alestia_engine::{
    Atmosphere, CategoryObject, CoordinateSystem, Simulation, UniversalCoord, UserCategoryId,
    UserCategoryManager,
};
use glam::{DQuat, DVec3, Mat4, Vec2, Vec3, Vec4};

/// Object category exposed to `.cel` and `.celx` scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptObjectKind {
    /// Star or stellar barycenter.
    Star,
    /// Planet, moon, dwarf planet, asteroid, comet, or spacecraft.
    Body,
    /// Deep-sky object (galaxy, globular cluster, open cluster, nebula).
    DeepSky,
    /// Named surface location.
    Location,
}

impl ScriptObjectKind {
    /// Canonical Celestia `.celx` `object:type()` lowercase string.
    #[must_use]
    pub const fn as_celx_str(self) -> &'static str {
        match self {
            Self::Star => "star",
            Self::Body => "planet",
            Self::DeepSky => "galaxy",
            Self::Location => "location",
        }
    }
}

/// Visual marker attached to a [`ScriptObject`] by `mark` / `object:mark(...)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptMarker {
    /// Color name or `#rrggbb` string.
    pub color: String,
    /// Symbol name (`"diamond"`, `"disk"`, `"square"`, `"plus"`, `"x"`, etc.).
    pub symbol: String,
    /// Marker diameter in pixels.
    pub size_px: f32,
    /// Opacity in `[0.0, 1.0]`.
    pub alpha: f32,
}

/// Phase span metadata exposed by `.celx` `object:phases()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScriptPhase {
    /// Phase start Julian Date TDB (`f64::NEG_INFINITY` if unbounded).
    pub start_jd: f64,
    /// Phase end Julian Date TDB (`f64::INFINITY` if unbounded).
    pub end_jd: f64,
    /// Orbit frame coordinate system.
    pub orbit_frame: CoordinateSystem,
    /// Body frame coordinate system.
    pub body_frame: CoordinateSystem,
}

/// Catalog object addressable by `.cel` (`select { object "..." }`) and `.celx` (`celestia:find`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptObject {
    /// Unique numeric object identifier.
    pub id: u64,
    /// Short display name (e.g. `"Earth"`, `"M 31"`).
    pub name: String,
    /// Full hierarchical Celestia path (e.g. `"Sol/Earth"`).
    pub path: String,
    /// Object classification.
    pub kind: ScriptObjectKind,
    /// Position in high-precision [`UniversalCoord`].
    pub position: UniversalCoord,
    /// Physical radius in km.
    pub radius_km: f64,
    /// Absolute visual magnitude.
    pub abs_mag: f32,
    /// Optional atmospheric parameters (mutable via `object:setatmosphere(t)`).
    pub atmosphere: Option<Atmosphere>,
    /// Optional active marker attached to this object.
    pub marker: Option<ScriptMarker>,
    /// Optional timeline phases.
    pub phases: Vec<ScriptPhase>,
}

/// Printed HUD message recorded by `.cel` `print` or `.celx` `celestia:print`.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintedMessage {
    /// Message text.
    pub text: String,
    /// Display duration in seconds.
    pub duration: f64,
    /// Horizontal screen alignment (`-1`, `0`, `1` or origin string).
    pub origin: String,
    /// Row offset.
    pub row: i32,
    /// Column offset.
    pub column: i32,
}

/// Safe 2D overlay primitive command emitted by `celx_gl` (`FR-041`, `US-S10-04`).
///
/// Maps directly onto `alestia-render` 2D overlay draws without raw OpenGL pointers.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptOverlayCommand {
    /// Draw a 2D line segment `(p0, p1)` with color and line width.
    Line {
        /// Start point in screen/NDC coordinates.
        p0: Vec2,
        /// End point in screen/NDC coordinates.
        p1: Vec2,
        /// RGBA color.
        color: Vec4,
        /// Line width in pixels.
        width: f32,
    },
    /// Draw a filled 2D triangle `(p0, p1, p2)` with vertex colors.
    Triangle {
        /// First vertex.
        p0: Vec2,
        /// Second vertex.
        p1: Vec2,
        /// Third vertex.
        p2: Vec2,
        /// RGBA color.
        color: Vec4,
    },
    /// Draw a 2D point sprite at `pos`.
    Point {
        /// Center point.
        pos: Vec2,
        /// RGBA color.
        color: Vec4,
        /// Point size in pixels.
        size: f32,
    },
    /// Set an orthographic 2D projection rectangle `(left, right, bottom, top)`.
    Ortho {
        /// Left bound.
        left: f32,
        /// Right bound.
        right: f32,
        /// Bottom bound.
        bottom: f32,
        /// Top bound.
        top: f32,
    },
}

/// Safe immediate-mode 2D state machine backing `celx_gl` (`FR-041`).
#[derive(Clone, Debug)]
pub struct SafeGlState {
    /// Active immediate-mode primitive (`gl.POINTS`, `gl.LINES`, `gl.TRIANGLES`, `gl.QUADS`, etc.).
    pub active_primitive: Option<u32>,
    /// Current RGBA color (`gl.Color`).
    pub current_color: Vec4,
    /// Current line width (`gl.LineWidth`).
    pub line_width: f32,
    /// Current point size (`gl.PointSize`).
    pub point_size: f32,
    /// Modelview transform stack (`gl.PushMatrix` / `gl.PopMatrix`).
    pub matrix_stack: Vec<Mat4>,
    /// Current top-of-stack transform matrix.
    pub current_matrix: Mat4,
    /// Accumulated vertices between `gl.Begin` and `gl.End`.
    pub pending_vertices: Vec<(Vec2, Vec4)>,
    /// Recorded safe overlay draw commands.
    pub commands: Vec<ScriptOverlayCommand>,
}

impl Default for SafeGlState {
    fn default() -> Self {
        Self {
            active_primitive: None,
            current_color: Vec4::ONE,
            line_width: 1.0,
            point_size: 1.0,
            matrix_stack: Vec::new(),
            current_matrix: Mat4::IDENTITY,
            pending_vertices: Vec::new(),
            commands: Vec::new(),
        }
    }
}

impl SafeGlState {
    /// Transform a 2D vertex by `current_matrix` and buffer it for the active primitive.
    pub fn push_vertex(&mut self, x: f32, y: f32) {
        let p = self.current_matrix.transform_point3(Vec3::new(x, y, 0.0));
        self.pending_vertices
            .push((Vec2::new(p.x, p.y), self.current_color));
    }

    /// Flush buffered vertices into [`ScriptOverlayCommand`]s according to `active_primitive`.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatches all 8 OpenGL primitive topologies into overlay commands in one cohesive match"
    )]
    pub fn flush_primitive(&mut self) {
        let Some(prim) = self.active_primitive.take() else {
            self.pending_vertices.clear();
            return;
        };
        let verts = std::mem::take(&mut self.pending_vertices);
        match prim {
            // GL_POINTS = 0
            0 => {
                for (pos, color) in verts {
                    self.commands.push(ScriptOverlayCommand::Point {
                        pos,
                        color,
                        size: self.point_size,
                    });
                }
            }
            // GL_LINES = 1
            1 => {
                let (pairs, _) = verts.as_chunks::<2>();
                for pair in pairs {
                    self.commands.push(ScriptOverlayCommand::Line {
                        p0: pair[0].0,
                        p1: pair[1].0,
                        color: pair[0].1,
                        width: self.line_width,
                    });
                }
            }
            // GL_LINE_LOOP = 2
            2 => {
                for pair in verts.windows(2) {
                    self.commands.push(ScriptOverlayCommand::Line {
                        p0: pair[0].0,
                        p1: pair[1].0,
                        color: pair[0].1,
                        width: self.line_width,
                    });
                }
                if verts.len() >= 2
                    && let (Some(last), Some(first)) = (verts.last(), verts.first())
                {
                    self.commands.push(ScriptOverlayCommand::Line {
                        p0: last.0,
                        p1: first.0,
                        color: last.1,
                        width: self.line_width,
                    });
                }
            }
            // GL_LINE_STRIP = 3
            3 => {
                for pair in verts.windows(2) {
                    self.commands.push(ScriptOverlayCommand::Line {
                        p0: pair[0].0,
                        p1: pair[1].0,
                        color: pair[0].1,
                        width: self.line_width,
                    });
                }
            }
            // GL_TRIANGLES = 4
            4 => {
                let (tris, _) = verts.as_chunks::<3>();
                for tri in tris {
                    self.commands.push(ScriptOverlayCommand::Triangle {
                        p0: tri[0].0,
                        p1: tri[1].0,
                        p2: tri[2].0,
                        color: tri[0].1,
                    });
                }
            }
            // GL_TRIANGLE_STRIP = 5
            5 => {
                for i in 0..verts.len().saturating_sub(2) {
                    self.commands.push(ScriptOverlayCommand::Triangle {
                        p0: verts[i].0,
                        p1: verts[i + 1].0,
                        p2: verts[i + 2].0,
                        color: verts[i].1,
                    });
                }
            }
            // GL_TRIANGLE_FAN = 6
            6 => {
                if let Some(&(pivot, col)) = verts.first() {
                    for pair in verts.get(1..).unwrap_or(&[]).windows(2) {
                        self.commands.push(ScriptOverlayCommand::Triangle {
                            p0: pivot,
                            p1: pair[0].0,
                            p2: pair[1].0,
                            color: col,
                        });
                    }
                }
            }
            // GL_QUADS = 7
            7 => {
                let (quads, _) = verts.as_chunks::<4>();
                for quad in quads {
                    self.commands.push(ScriptOverlayCommand::Triangle {
                        p0: quad[0].0,
                        p1: quad[1].0,
                        p2: quad[2].0,
                        color: quad[0].1,
                    });
                    self.commands.push(ScriptOverlayCommand::Triangle {
                        p0: quad[0].0,
                        p1: quad[2].0,
                        p2: quad[3].0,
                        color: quad[0].1,
                    });
                }
            }
            _ => {}
        }
    }
}

/// Complete mutable host environment driven by `.cel` and `.celx` scripts.
#[derive(Clone, Debug)]
pub struct ScriptHost {
    /// Core simulation clock and observer pose.
    pub simulation: Simulation,
    /// Addressable catalog objects (stars, solar system bodies, DSOs).
    pub objects: Vec<ScriptObject>,
    /// Currently selected object ID (`None` if empty selection).
    pub selection_id: Option<u64>,
    /// Hierarchical category manager.
    pub categories: UserCategoryManager,
    /// Named render flags (`"planetrings"`, `"markers"`, `"galaxies"`, etc.).
    pub render_flags: BTreeMap<String, bool>,
    /// Named label flags (`"stars"`, `"planets"`, `"constellations"`, etc.).
    pub label_flags: BTreeMap<String, bool>,
    /// Active star color table setting (`"classic"`, `"blackbody"`, `"enhanced"`, `"true"`, `"false"`).
    pub star_color: String,
    /// HUD telemetry verbosity level (`0..=3`, default `2`).
    pub verbosity: u8,
    /// Whether split-view window borders are visible.
    pub window_borders_visible: bool,
    /// Active split-view pane count (`>= 1`).
    pub view_count: usize,
    /// Active split-view pane index (`0..view_count`).
    pub active_view: usize,
    /// Per-constellation RGB color overrides (`0..=255`).
    pub constellation_colors: BTreeMap<String, [u8; 3]>,
    /// Dynamic catalog fragments loaded via `loadfragment(type, fragment)`.
    pub loaded_fragments: Vec<(String, String)>,
    /// Printed HUD messages from `print` / `celestia:print`.
    pub printed_messages: Vec<PrintedMessage>,
    /// Flash HUD messages from `celestia:flash`.
    pub flash_messages: Vec<String>,
    /// Standard log/stdout lines from Lua `print(...)`.
    pub log_output: Vec<String>,
    /// Active screen dimensions `(width, height)`.
    pub screen_dimensions: (u32, u32),
    /// Safe 2D `celx_gl` overlay state and command buffer.
    pub gl_state: SafeGlState,
    /// Active observer surface name (`observer:setsurface`).
    pub active_surface: String,
    /// Whether the script requested application exit.
    pub exit_requested: bool,
}

impl Default for ScriptHost {
    fn default() -> Self {
        Self::with_standard_universe()
    }
}

impl ScriptHost {
    /// Construct a [`ScriptHost`] pre-populated with standard Solar System, star, and
    /// Local Group DSO fixtures used across upstream `.cel` / `.celx` scripts.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "populates the standard upstream Celestia Solar System, star, and Local Group fixture table"
    )]
    pub fn with_standard_universe() -> Self {
        let mut render_flags = BTreeMap::new();
        for flag in [
            "stars",
            "planets",
            "planetrings",
            "ringshadows",
            "atmospheres",
            "clouds",
            "cloudshadows",
            "nightmaps",
            "eclipseshadows",
            "comettails",
            "galaxies",
            "globulars",
            "openclusters",
            "nebulae",
        ] {
            render_flags.insert(String::from(flag), true);
        }
        for flag in [
            "orbits",
            "constellations",
            "boundaries",
            "markers",
            "grid",
            "eclipticgrid",
            "galacticgrid",
            "horizontalgrid",
            "ecliptic",
        ] {
            render_flags.insert(String::from(flag), false);
        }

        let objects = vec![
            ScriptObject {
                id: 1,
                name: String::from("Sol"),
                path: String::from("Sol"),
                kind: ScriptObjectKind::Star,
                position: UniversalCoord::ZERO,
                radius_km: 696_340.0,
                abs_mag: 4.83,
                atmosphere: None,
                marker: None,
                phases: vec![ScriptPhase {
                    start_jd: f64::NEG_INFINITY,
                    end_jd: f64::INFINITY,
                    orbit_frame: CoordinateSystem::Universal,
                    body_frame: CoordinateSystem::Equatorial,
                }],
            },
            ScriptObject {
                id: 2,
                name: String::from("Earth"),
                path: String::from("Sol/Earth"),
                kind: ScriptObjectKind::Body,
                position: UniversalCoord::from_au(DVec3::new(1.0, 0.0, 0.0)),
                radius_km: 6378.137,
                abs_mag: -3.86,
                atmosphere: Some(Atmosphere {
                    height_km: 60.0,
                    ..Atmosphere::default()
                }),
                marker: None,
                phases: vec![ScriptPhase {
                    start_jd: f64::NEG_INFINITY,
                    end_jd: f64::INFINITY,
                    orbit_frame: CoordinateSystem::Ecliptic,
                    body_frame: CoordinateSystem::Equatorial,
                }],
            },
            ScriptObject {
                id: 3,
                name: String::from("Mars"),
                path: String::from("Sol/Mars"),
                kind: ScriptObjectKind::Body,
                position: UniversalCoord::from_au(DVec3::new(1.524, 0.0, 0.0)),
                radius_km: 3396.2,
                abs_mag: -1.52,
                atmosphere: Some(Atmosphere {
                    height_km: 40.0,
                    ..Atmosphere::default()
                }),
                marker: None,
                phases: vec![ScriptPhase {
                    start_jd: f64::NEG_INFINITY,
                    end_jd: f64::INFINITY,
                    orbit_frame: CoordinateSystem::Ecliptic,
                    body_frame: CoordinateSystem::Equatorial,
                }],
            },
            ScriptObject {
                id: 4,
                name: String::from("Saturn"),
                path: String::from("Sol/Saturn"),
                kind: ScriptObjectKind::Body,
                position: UniversalCoord::from_au(DVec3::new(9.537, 0.0, 0.0)),
                radius_km: 60_268.0,
                abs_mag: -8.88,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
            ScriptObject {
                id: 5,
                name: String::from("Sirius"),
                path: String::from("Sirius"),
                kind: ScriptObjectKind::Star,
                position: UniversalCoord::from_ly(DVec3::new(-1.61, -8.08, -2.47)),
                radius_km: 1_190_000.0,
                abs_mag: 1.42,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
            ScriptObject {
                id: 6,
                name: String::from("Milky Way"),
                path: String::from("Milky Way"),
                kind: ScriptObjectKind::DeepSky,
                position: UniversalCoord::from_ly(DVec3::new(26_000.0, 0.0, 0.0)),
                radius_km: 5.0e17,
                abs_mag: -20.9,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
            ScriptObject {
                id: 7,
                name: String::from("M 31"),
                path: String::from("M 31"),
                kind: ScriptObjectKind::DeepSky,
                position: UniversalCoord::from_ly(DVec3::new(2.537e6, 0.0, 0.0)),
                radius_km: 1.0e18,
                abs_mag: -21.5,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
            ScriptObject {
                id: 8,
                name: String::from("M 33"),
                path: String::from("M 33"),
                kind: ScriptObjectKind::DeepSky,
                position: UniversalCoord::from_ly(DVec3::new(2.73e6, 1.0e5, 0.0)),
                radius_km: 3.0e17,
                abs_mag: -18.9,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
            ScriptObject {
                id: 9,
                name: String::from("LMC"),
                path: String::from("LMC"),
                kind: ScriptObjectKind::DeepSky,
                position: UniversalCoord::from_ly(DVec3::new(163_000.0, -50_000.0, 0.0)),
                radius_km: 7.0e16,
                abs_mag: -18.1,
                atmosphere: None,
                marker: None,
                phases: Vec::new(),
            },
        ];

        let mut sim = Simulation::new(J2000);
        // Place observer near Earth (100,000 km away) by default so `distanceto` is non-zero.
        let earth_pos = UniversalCoord::from_au(DVec3::new(1.0, 0.0, 0.0));
        let start_pos = earth_pos.offset_km(DVec3::new(0.0, 0.0, 100_000.0));
        sim.observer_mut().set_position(start_pos);

        Self {
            simulation: sim,
            objects,
            selection_id: Some(2), // Sol/Earth selected by default
            categories: UserCategoryManager::new(),
            render_flags,
            label_flags: BTreeMap::new(),
            star_color: String::from("classic"),
            verbosity: 2,
            window_borders_visible: true,
            view_count: 1,
            active_view: 0,
            constellation_colors: BTreeMap::new(),
            loaded_fragments: Vec::new(),
            printed_messages: Vec::new(),
            flash_messages: Vec::new(),
            log_output: Vec::new(),
            screen_dimensions: (1280, 720),
            gl_state: SafeGlState::default(),
            active_surface: String::new(),
            exit_requested: false,
        }
    }

    /// Find an object by path or case-insensitive short name.
    #[must_use]
    pub fn find_object(&self, query: &str) -> Option<&ScriptObject> {
        self.objects
            .iter()
            .find(|o| o.path.eq_ignore_ascii_case(query) || o.name.eq_ignore_ascii_case(query))
    }

    /// Mutably borrow an object by numeric ID.
    #[must_use]
    pub fn object_mut(&mut self, id: u64) -> Option<&mut ScriptObject> {
        self.objects.iter_mut().find(|o| o.id == id)
    }

    /// Borrow an object by numeric ID.
    #[must_use]
    pub fn object(&self, id: u64) -> Option<&ScriptObject> {
        self.objects.iter().find(|o| o.id == id)
    }

    /// Borrow the currently selected object, if any.
    #[must_use]
    pub fn selected_object(&self) -> Option<&ScriptObject> {
        self.selection_id.and_then(|id| self.object(id))
    }

    /// Select an object by path/name; returns `true` if found.
    pub fn select_by_name(&mut self, query: &str) -> bool {
        if let Some(obj) = self.find_object(query) {
            self.selection_id = Some(obj.id);
            true
        } else {
            false
        }
    }

    /// Start a smooth observer `Goto` toward `target_id` at `distance_km` over `duration_s`.
    pub fn goto_object(&mut self, target_id: u64, distance_km: Option<f64>, duration_s: f64) {
        let Some(target) = self.object(target_id).cloned() else {
            return;
        };
        let distance = distance_km
            .unwrap_or(target.radius_km * 5.0)
            .max(target.radius_km * 1.1);
        let destination = target.position.offset_km(DVec3::new(0.0, 0.0, distance));
        let orient = self.simulation.observer().orientation();
        self.simulation
            .observer_mut()
            .start_goto(destination, orient, duration_s.max(0.0));
    }

    /// Start a smooth observer `gotolonglat` transition toward `target_id`.
    pub fn goto_long_lat(
        &mut self,
        target_id: u64,
        longitude_deg: f64,
        latitude_deg: f64,
        distance_km: f64,
        duration_s: f64,
    ) {
        let Some(target) = self.object(target_id).cloned() else {
            return;
        };
        let lon = longitude_deg.to_radians();
        let lat = latitude_deg.to_radians();
        let dir = DVec3::new(lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin());
        let dest = target.position.offset_km(dir * distance_km.max(1.0));
        let orient = self.simulation.observer().orientation();
        self.simulation
            .observer_mut()
            .start_goto(dest, orient, duration_s.max(0.0));
    }

    /// Load a dynamic catalog fragment (`"ssc"`, `"stc"`, `"dsc"`), recording it if valid.
    pub fn load_fragment(&mut self, catalog_type: &str, fragment: &str) -> bool {
        let valid_type = catalog_type.eq_ignore_ascii_case("ssc")
            || catalog_type.eq_ignore_ascii_case("stc")
            || catalog_type.eq_ignore_ascii_case("dsc");
        if valid_type && !fragment.trim().is_empty() {
            self.loaded_fragments
                .push((catalog_type.to_ascii_lowercase(), fragment.to_owned()));
            true
        } else {
            false
        }
    }

    /// Clear markers from all objects (`unmarkall`).
    pub fn unmark_all(&mut self) {
        for obj in &mut self.objects {
            obj.marker = None;
        }
    }

    /// Set a render flag by case-insensitive Celestia name.
    pub fn set_render_flag(&mut self, name: &str, enabled: bool) {
        self.render_flags.insert(name.to_ascii_lowercase(), enabled);
    }

    /// Query a render flag by case-insensitive name.
    #[must_use]
    pub fn render_flag(&self, name: &str) -> bool {
        self.render_flags
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(false)
    }

    /// Set observer coordinate frame (`Follow`, `SyncOrbit`, `Chase`, `PhaseLock`, `Universal`).
    pub fn set_observer_frame(&mut self, coord_sys: CoordinateSystem) {
        let (target_name, target_pos) = self.selected_object().map_or_else(
            || (String::from("Sol"), UniversalCoord::ZERO),
            |o| (o.path.clone(), o.position),
        );
        match coord_sys {
            CoordinateSystem::Universal => self.simulation.observer_mut().set_free_flight(),
            CoordinateSystem::Ecliptic | CoordinateSystem::Equatorial => {
                self.simulation
                    .observer_mut()
                    .follow(target_name, target_pos);
            }
            CoordinateSystem::BodyFixed => {
                self.simulation
                    .observer_mut()
                    .sync_orbit(target_name, target_pos, DQuat::IDENTITY);
            }
            CoordinateSystem::Chase => {
                self.simulation
                    .observer_mut()
                    .chase(target_name, target_pos, DVec3::X);
            }
            CoordinateSystem::PhaseLock => {
                self.simulation.observer_mut().phase_lock(
                    target_name,
                    target_pos,
                    "Sol",
                    UniversalCoord::ZERO,
                );
            }
        }
    }

    /// Set observer orientation directly from a normalized quaternion.
    pub fn set_observer_orientation(&mut self, q: DQuat) {
        self.simulation
            .observer_mut()
            .set_orientation(q.normalize());
    }

    /// Create or look up a category by name in [`UserCategoryManager`].
    pub fn create_category(
        &mut self,
        name: &str,
        parent: Option<UserCategoryId>,
    ) -> Option<UserCategoryId> {
        let id = match parent {
            Some(p) => self.categories.create(name, p, ""),
            None => self.categories.find_or_add(name, ""),
        };
        id.is_valid().then_some(id)
    }

    /// Convert a [`ScriptObject`] ID into a [`CategoryObject`] reference.
    #[must_use]
    pub fn category_object(&self, object_id: u64) -> Option<CategoryObject> {
        let obj = self.object(object_id)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "catalog numbers fit cleanly in u32"
        )]
        Some(match obj.kind {
            ScriptObjectKind::Star => CategoryObject::Star(obj.id as u32),
            ScriptObjectKind::DeepSky => CategoryObject::Dso(obj.id as u32),
            ScriptObjectKind::Body | ScriptObjectKind::Location => {
                CategoryObject::Body(obj.path.clone())
            }
        })
    }
}
