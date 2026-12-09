//! Legacy `.cel` script command parser and coroutine executor (`FR-039`, `US-S10-01`).
//!
//! Direct Rust port of Celestia v1.7.0 `src/celscript/legacy/cmdparser.cpp`,
//! `command.cpp`, and `test/unit/legacy_cmdparser_test.cpp`.

use std::error::Error;
use std::fmt;

use alestia_astro::Date;
use alestia_engine::{CoordinateSystem, UniversalCoord};
use alestia_util::{AssociativeArray, Parser, R128, TokenType, Value};
use glam::{DQuat, DVec3};

use crate::host::{PrintedMessage, ScriptHost, ScriptMarker};

/// Errors reported by [`parse_cel_script`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CelParseError {
    /// 1-based source line number where the error occurred.
    pub line: usize,
    /// Human-readable error message.
    pub message: String,
}

impl fmt::Display for CelParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl Error for CelParseError {}

/// Single validated legacy `.cel` script command.
#[derive(Clone, Debug, PartialEq)]
pub enum CelCommand {
    /// Pause script execution for `duration` seconds (`wait { duration ... }`).
    Wait {
        /// Wait time in seconds.
        duration: f64,
    },
    /// Display an on-screen HUD message (`print { text "..." ... }`).
    Print {
        /// Text string.
        text: String,
        /// Display duration in seconds.
        duration: f64,
        /// Screen origin (`"bottomleft"`, `"center"`, etc.).
        origin: String,
        /// Row offset.
        row: i32,
        /// Column offset.
        column: i32,
    },
    /// Select a catalog object (`select { object "Sol/Mars" }`).
    Select {
        /// Object path/name.
        object: String,
    },
    /// Center the current selection in the viewport (`center { time ... }`).
    Center {
        /// Transition time in seconds.
        time: f64,
    },
    /// Set observer to follow current selection (`follow {}`).
    Follow,
    /// Set observer to geosynchronous orbit around selection (`synchronous {}`).
    Synchronous,
    /// Set observer to chase frame (`chase {}`).
    Chase,
    /// Set observer to phase-lock frame (`lock {}`).
    Lock,
    /// Smoothly travel to the selected object (`goto { time ... distance ... up [...] }`).
    Goto {
        /// Travel duration in seconds.
        time: f64,
        /// Optional arrival distance in object radii.
        distance_radii: Option<f64>,
        /// Optional camera up-vector hint.
        up: Option<DVec3>,
    },
    /// Travel to planetographic longitude/latitude (`gotolonglat { ... }`).
    GotoLongLat {
        /// Travel duration in seconds.
        time: f64,
        /// Longitude in degrees.
        longitude_deg: f64,
        /// Latitude in degrees.
        latitude_deg: f64,
        /// Optional distance in object radii.
        distance_radii: f64,
        /// Optional camera up-vector hint.
        up: Option<DVec3>,
    },
    /// Travel to an explicit 3D position + orientation (`gotoloc { ... }`).
    GotoLoc {
        /// Travel duration in seconds.
        time: f64,
        /// Target universal position (either relative km or Base64 R128 universal coordinates).
        position: UniversalCoord,
        /// Target orientation quaternion.
        orientation: DQuat,
    },
    /// Translate observer at `velocity` km/s for `duration` seconds (`move { ... }`).
    Move {
        /// Movement duration in seconds.
        duration: f64,
        /// Velocity vector in km/s.
        velocity: DVec3,
    },
    /// Orbit around the selected object (`orbit { axis [...] rate ... duration ... }`).
    Orbit {
        /// Rotation axis.
        axis: DVec3,
        /// Angular speed in degrees/second.
        rate_deg_per_sec: f64,
        /// Duration in seconds.
        duration: f64,
    },
    /// Rotate observer in place (`rotate { axis [...] rate ... duration ... }`).
    Rotate {
        /// Rotation axis.
        axis: DVec3,
        /// Angular speed in degrees/second.
        rate_deg_per_sec: f64,
        /// Duration in seconds.
        duration: f64,
    },
    /// Set observer orientation immediately (`setorientation { angle ... axis [...] | ow/ox/oy/oz }`).
    SetOrientation {
        /// Normalized orientation quaternion.
        orientation: DQuat,
    },
    /// Set simulation time (`time { jd ... | utc "..." }`).
    SetTime {
        /// Julian Date TDB.
        jd: f64,
    },
    /// Set simulation time rate multiplier (`timerate { rate ... }`).
    SetTimeRate {
        /// Time rate multiplier (`0.0` pauses).
        rate: f64,
    },
    /// Load a dynamic catalog fragment (`loadfragment { type "ssc" fragment "..." }`).
    LoadFragment {
        /// Catalog type (`"ssc"`, `"stc"`, `"dsc"`).
        catalog_type: String,
        /// Catalog snippet source.
        fragment: String,
    },
    /// Set HUD telemetry verbosity (`verbosity { level 0..3 }`).
    Verbosity {
        /// Verbosity level (`0..=3`).
        level: u8,
    },
    /// Show or hide split-view window borders (`setwindowbordersvisible { visible ... }`).
    SetWindowBordersVisible {
        /// Visibility flag (defaults to `true` when omitted, matching `windowborder.cel`).
        visible: bool,
    },
    /// Split the active viewport (`splitview { ... }`).
    SplitView,
    /// Close the active viewport (`deleteview {}`).
    DeleteView,
    /// Return to a single viewport (`singleview {}`).
    SingleView,
    /// Toggle render flags (`renderflags { set "..." clear "..." }`).
    RenderFlags {
        /// Flags to enable (`|`-delimited).
        set: Vec<String>,
        /// Flags to disable (`|`-delimited).
        clear: Vec<String>,
    },
    /// Toggle label flags (`labels { set "..." clear "..." }`).
    Labels {
        /// Labels to enable.
        set: Vec<String>,
        /// Labels to disable.
        clear: Vec<String>,
    },
    /// Attach a marker to an object (`mark { object "..." ... }`).
    Mark {
        /// Target object name.
        object: String,
        /// Marker descriptor.
        marker: ScriptMarker,
    },
    /// Remove marker from an object (`unmark { object "..." }`).
    Unmark {
        /// Target object name.
        object: String,
    },
    /// Remove all markers (`unmarkall {}`).
    UnmarkAll,
    /// Set constellation asterism color override (`constellationcolor { ... }`).
    ConstellationColor {
        /// RGB color (`0..=255`).
        rgb: [u8; 3],
        /// Constellation names.
        constellations: Vec<String>,
    },
    /// Request clean exit (`exit {}`).
    Exit,
}

/// Parse a legacy `.cel` script `{ cmd1 { ... } cmd2 { ... } }` into a validated command sequence.
///
/// Matches Celestia's `CommandParser` and `test/unit/legacy_cmdparser_test.cpp`.
///
/// # Errors
/// Returns a non-empty list of [`CelParseError`]s if syntax or command parameters are invalid.
pub fn parse_cel_script(source: &str) -> Result<Vec<CelCommand>, Vec<CelParseError>> {
    let mut parser = Parser::from_str(source);
    let mut errors = Vec::new();
    let mut commands = Vec::new();

    if parser.tokenizer_mut().next_token() != TokenType::BeginGroup {
        errors.push(CelParseError {
            line: parser.tokenizer().line_number(),
            message: String::from("expected '{' at start of .cel script"),
        });
        return Err(errors);
    }

    loop {
        let tok = parser.tokenizer_mut().next_token();
        match tok {
            TokenType::EndGroup => break,
            TokenType::End => {
                errors.push(CelParseError {
                    line: parser.tokenizer().line_number(),
                    message: String::from("unexpected end of file before closing '}'"),
                });
                break;
            }
            TokenType::Name => {
                let line = parser.tokenizer().line_number();
                let cmd_name = parser
                    .tokenizer()
                    .name_value()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let params_val = match parser.read_value() {
                    Ok(v) => v,
                    Err(err) => {
                        errors.push(CelParseError {
                            line,
                            message: format!("failed to parse arguments for '{cmd_name}': {err}"),
                        });
                        break;
                    }
                };
                let Value::Hash(params) = params_val else {
                    errors.push(CelParseError {
                        line,
                        message: format!(
                            "command '{cmd_name}' expects a '{{ ... }}' parameter block"
                        ),
                    });
                    continue;
                };

                match build_command(&cmd_name, &params, line) {
                    Ok(cmd) => commands.push(cmd),
                    Err(err) => errors.push(err),
                }
            }
            other => {
                errors.push(CelParseError {
                    line: parser.tokenizer().line_number(),
                    message: format!("unexpected token {other:?} inside .cel script"),
                });
                break;
            }
        }
    }

    if errors.is_empty() {
        Ok(commands)
    } else {
        Err(errors)
    }
}

fn split_pipe_flags(s: Option<&str>) -> Vec<String> {
    s.map_or_else(Vec::new, |raw| {
        raw.split('|')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    })
}

fn get_vec3(params: &AssociativeArray, key: &str) -> Option<DVec3> {
    let arr = params.get(key)?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    Some(DVec3::new(
        arr[0].as_number()?,
        arr[1].as_number()?,
        arr[2].as_number()?,
    ))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    reason = "color channels are clamped before narrowing and all legacy .cel command parsers live in one dispatch"
)]
fn build_command(
    name: &str,
    params: &AssociativeArray,
    line: usize,
) -> Result<CelCommand, CelParseError> {
    let err = |msg: &str| CelParseError {
        line,
        message: String::from(msg),
    };

    match name {
        "wait" => Ok(CelCommand::Wait {
            duration: params.get_number("duration").unwrap_or(1.0).max(0.0),
        }),
        "print" => Ok(CelCommand::Print {
            text: params.get_string("text").unwrap_or("").to_owned(),
            duration: params.get_number("duration").unwrap_or(5.0).max(0.0),
            origin: params
                .get_string("origin")
                .unwrap_or("bottomleft")
                .to_owned(),
            row: params.get_i64("row").unwrap_or(0) as i32,
            column: params.get_i64("column").unwrap_or(0) as i32,
        }),
        "select" => Ok(CelCommand::Select {
            object: params.get_string("object").unwrap_or("").to_owned(),
        }),
        "center" => Ok(CelCommand::Center {
            time: params.get_number("time").unwrap_or(1.0).max(0.0),
        }),
        "follow" => Ok(CelCommand::Follow),
        "synchronous" => Ok(CelCommand::Synchronous),
        "chase" => Ok(CelCommand::Chase),
        "lock" => Ok(CelCommand::Lock),
        "goto" => Ok(CelCommand::Goto {
            time: params.get_number("time").unwrap_or(1.0).max(0.0),
            distance_radii: params.get_number("distance"),
            up: get_vec3(params, "up"),
        }),
        "gotolonglat" => Ok(CelCommand::GotoLongLat {
            time: params.get_number("time").unwrap_or(1.0).max(0.0),
            longitude_deg: params.get_number("longitude").unwrap_or(0.0),
            latitude_deg: params.get_number("latitude").unwrap_or(0.0),
            distance_radii: params.get_number("distance").unwrap_or(5.0),
            up: get_vec3(params, "up"),
        }),
        "gotoloc" => parse_gotoloc(params, line),
        "move" => Ok(CelCommand::Move {
            duration: params.get_number("duration").unwrap_or(1.0).max(0.0),
            velocity: get_vec3(params, "velocity").unwrap_or(DVec3::ZERO),
        }),
        "orbit" => Ok(CelCommand::Orbit {
            axis: get_vec3(params, "axis").unwrap_or(DVec3::Y),
            rate_deg_per_sec: params.get_number("rate").unwrap_or(0.0),
            duration: params.get_number("duration").unwrap_or(1.0).max(0.0),
        }),
        "rotate" => Ok(CelCommand::Rotate {
            axis: get_vec3(params, "axis").unwrap_or(DVec3::Y),
            rate_deg_per_sec: params.get_number("rate").unwrap_or(0.0),
            duration: params.get_number("duration").unwrap_or(1.0).max(0.0),
        }),
        "setorientation" => parse_setorientation(params, line),
        "time" => parse_time_command(params, line),
        "timerate" => Ok(CelCommand::SetTimeRate {
            rate: params.get_number("rate").unwrap_or(1.0),
        }),
        "loadfragment" => {
            let catalog_type = params
                .get_string("type")
                .ok_or_else(|| err("loadfragment requires 'type'"))?
                .to_owned();
            let fragment = params
                .get_string("fragment")
                .ok_or_else(|| err("loadfragment requires 'fragment'"))?
                .to_owned();
            Ok(CelCommand::LoadFragment {
                catalog_type,
                fragment,
            })
        }
        "verbosity" => {
            let level = params.get_i64("level").unwrap_or(2).clamp(0, 3) as u8;
            Ok(CelCommand::Verbosity { level })
        }
        "setwindowbordersvisible" => Ok(CelCommand::SetWindowBordersVisible {
            visible: params.get_bool("visible").unwrap_or(true),
        }),
        "splitview" => Ok(CelCommand::SplitView),
        "deleteview" => Ok(CelCommand::DeleteView),
        "singleview" => Ok(CelCommand::SingleView),
        "renderflags" => Ok(CelCommand::RenderFlags {
            set: split_pipe_flags(params.get_string("set")),
            clear: split_pipe_flags(params.get_string("clear")),
        }),
        "labels" => Ok(CelCommand::Labels {
            set: split_pipe_flags(params.get_string("set")),
            clear: split_pipe_flags(params.get_string("clear")),
        }),
        "mark" => Ok(CelCommand::Mark {
            object: params.get_string("object").unwrap_or("").to_owned(),
            marker: ScriptMarker {
                color: params.get_string("color").unwrap_or("green").to_owned(),
                symbol: params.get_string("symbol").unwrap_or("diamond").to_owned(),
                size_px: params.get_number("size").unwrap_or(10.0) as f32,
                alpha: params.get_number("alpha").unwrap_or(1.0) as f32,
            },
        }),
        "unmark" => Ok(CelCommand::Unmark {
            object: params.get_string("object").unwrap_or("").to_owned(),
        }),
        "unmarkall" => Ok(CelCommand::UnmarkAll),
        "constellationcolor" => {
            let color = get_vec3(params, "color").unwrap_or(DVec3::ONE);
            let rgb = [
                (color.x.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.y.clamp(0.0, 1.0) * 255.0).round() as u8,
                (color.z.clamp(0.0, 1.0) * 255.0).round() as u8,
            ];
            let constellations = split_pipe_flags(params.get_string("set"));
            Ok(CelCommand::ConstellationColor {
                rgb,
                constellations,
            })
        }
        "exit" => Ok(CelCommand::Exit),
        other => Err(CelParseError {
            line,
            message: format!("unknown .cel command '{other}'"),
        }),
    }
}

fn parse_time_command(params: &AssociativeArray, line: usize) -> Result<CelCommand, CelParseError> {
    if let Some(utc) = params.get_string("utc") {
        let date = Date::parse(utc).ok_or_else(|| CelParseError {
            line,
            message: format!("invalid UTC date '{utc}' in time command"),
        })?;
        return Ok(CelCommand::SetTime {
            jd: alestia_astro::utc_to_tdb(&date),
        });
    }
    if let Some(jd) = params.get_number("jd") {
        if !jd.is_finite() {
            return Err(CelParseError {
                line,
                message: String::from("non-finite 'jd' in time command"),
            });
        }
        return Ok(CelCommand::SetTime { jd });
    }
    Err(CelParseError {
        line,
        message: String::from("time command requires 'jd' or 'utc'"),
    })
}

fn parse_setorientation(
    params: &AssociativeArray,
    line: usize,
) -> Result<CelCommand, CelParseError> {
    let has_quat = params.get_number("ow").is_some()
        || params.get_number("ox").is_some()
        || params.get_number("oy").is_some()
        || params.get_number("oz").is_some();

    if has_quat {
        let ow = params.get_number("ow").unwrap_or(0.0);
        let ox = params.get_number("ox").unwrap_or(0.0);
        let oy = params.get_number("oy").unwrap_or(0.0);
        let oz = params.get_number("oz").unwrap_or(0.0);
        let norm_sq = ow * ow + ox * ox + oy * oy + oz * oz;
        if !norm_sq.is_finite() || norm_sq <= 1.0e-30 {
            return Err(CelParseError {
                line,
                message: String::from("setorientation quaternion must be non-zero"),
            });
        }
        let q = DQuat::from_xyzw(ox, oy, oz, ow).normalize();
        return Ok(CelCommand::SetOrientation { orientation: q });
    }

    if let Some(angle_deg) = params.get_number("angle") {
        let axis = get_vec3(params, "axis").ok_or_else(|| CelParseError {
            line,
            message: String::from("setorientation with 'angle' requires a non-zero 'axis'"),
        })?;
        // Upstream legacy_cmdparser_test.cpp rejects `[0 0 0]` and `[1e-50 0 0]` (norm^2 underflows f64 / f32).
        let len_sq = axis.length_squared();
        if !len_sq.is_finite() || len_sq <= 1.0e-30 {
            return Err(CelParseError {
                line,
                message: String::from("setorientation 'axis' vector must have non-zero length"),
            });
        }
        let unit_axis = axis / len_sq.sqrt();
        let q = DQuat::from_axis_angle(unit_axis, angle_deg.to_radians());
        return Ok(CelCommand::SetOrientation { orientation: q });
    }

    Err(CelParseError {
        line,
        message: String::from(
            "setorientation requires either 'angle'+'axis' or 'ow'/'ox'/'oy'/'oz'",
        ),
    })
}

fn parse_gotoloc(params: &AssociativeArray, line: usize) -> Result<CelCommand, CelParseError> {
    let time = params.get_number("time").unwrap_or(1.0).max(0.0);

    let position = if let (Some(bx), Some(by), Some(bz)) = (
        params.get_string("x"),
        params.get_string("y"),
        params.get_string("z"),
    ) {
        let rx = R128::decode_base64(bx).ok_or_else(|| CelParseError {
            line,
            message: format!("invalid Base64 R128 'x' in gotoloc: '{bx}'"),
        })?;
        let ry = R128::decode_base64(by).ok_or_else(|| CelParseError {
            line,
            message: format!("invalid Base64 R128 'y' in gotoloc: '{by}'"),
        })?;
        let rz = R128::decode_base64(bz).ok_or_else(|| CelParseError {
            line,
            message: format!("invalid Base64 R128 'z' in gotoloc: '{bz}'"),
        })?;
        UniversalCoord::new(rx, ry, rz)
    } else if let Some(pos_km) = get_vec3(params, "position") {
        UniversalCoord::from_km(pos_km)
    } else {
        UniversalCoord::ZERO
    };

    let orientation = if params.get_number("ow").is_some()
        || params.get_number("ox").is_some()
        || params.get_number("oy").is_some()
        || params.get_number("oz").is_some()
    {
        let ow = params.get_number("ow").unwrap_or(1.0);
        let ox = params.get_number("ox").unwrap_or(0.0);
        let oy = params.get_number("oy").unwrap_or(0.0);
        let oz = params.get_number("oz").unwrap_or(0.0);
        DQuat::from_xyzw(ox, oy, oz, ow).normalize()
    } else {
        let xr = params.get_number("xrot").unwrap_or(0.0).to_radians();
        let yr = params.get_number("yrot").unwrap_or(0.0).to_radians();
        let zr = params.get_number("zrot").unwrap_or(0.0).to_radians();
        DQuat::from_euler(glam::EulerRot::XYZ, xr, yr, zr)
    };

    Ok(CelCommand::GotoLoc {
        time,
        position,
        orientation,
    })
}

/// Execution status returned by script runners on each tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptStatus {
    /// Script is still active (waiting or executing timed transitions).
    Running,
    /// Script completed cleanly.
    Finished,
}

/// Coroutine-style tickable executor for legacy `.cel` scripts (`FR-039`, `US-S10-01`).
#[derive(Clone, Debug)]
pub struct LegacyScriptRunner {
    commands: Vec<CelCommand>,
    pc: usize,
    active_timer: f64,
    active_move_vel: Option<DVec3>,
    active_orbit: Option<(DVec3, f64)>,
}

impl LegacyScriptRunner {
    /// Parse a `.cel` source string and prepare a tickable [`LegacyScriptRunner`].
    ///
    /// # Errors
    /// Returns [`CelParseError`]s if parsing fails.
    pub fn from_source(source: &str) -> Result<Self, Vec<CelParseError>> {
        let commands = parse_cel_script(source)?;
        Ok(Self::new(commands))
    }

    /// Construct a runner from pre-parsed commands.
    #[must_use]
    pub const fn new(commands: Vec<CelCommand>) -> Self {
        Self {
            commands,
            pc: 0,
            active_timer: 0.0,
            active_move_vel: None,
            active_orbit: None,
        }
    }

    /// Number of commands in this script.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Return `true` if the script contains zero commands.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Advance the `.cel` script by `dt_seconds`, applying instantaneous and timed
    /// commands against `host`.
    pub fn tick(&mut self, host: &mut ScriptHost, dt_seconds: f64) -> ScriptStatus {
        let mut remaining_dt = dt_seconds.max(0.0);

        loop {
            if self.active_timer > 0.0 {
                let step = remaining_dt.min(self.active_timer);
                if step > 0.0 {
                    if let Some(vel) = self.active_move_vel {
                        let cur = host.simulation.observer().position();
                        host.simulation
                            .observer_mut()
                            .set_position(cur.offset_km(vel * step));
                    }
                    if let Some((axis, rate_deg)) = self.active_orbit {
                        let unit = axis.try_normalize().unwrap_or(DVec3::Y);
                        let dq = DQuat::from_axis_angle(unit, (rate_deg * step).to_radians());
                        let cur_q = host.simulation.observer().orientation();
                        host.simulation
                            .observer_mut()
                            .set_orientation((dq * cur_q).normalize());
                    }
                    host.simulation.tick(step);
                    self.active_timer -= step;
                    remaining_dt -= step;
                }
                if self.active_timer > 1.0e-9 {
                    return ScriptStatus::Running;
                }
                self.active_timer = 0.0;
                self.active_move_vel = None;
                self.active_orbit = None;
            }

            let Some(cmd) = self.commands.get(self.pc).cloned() else {
                return ScriptStatus::Finished;
            };
            self.pc += 1;

            self.execute_one(&cmd, host);
            if host.exit_requested {
                return ScriptStatus::Finished;
            }
        }
    }

    /// Run a `.cel` script completely to termination using fixed `step_dt` increments.
    pub fn run_to_completion(
        &mut self,
        host: &mut ScriptHost,
        step_dt: f64,
        max_steps: usize,
    ) -> bool {
        let dt = step_dt.max(1.0e-3);
        for _ in 0..max_steps {
            if self.tick(host, dt) == ScriptStatus::Finished {
                return true;
            }
        }
        false
    }

    #[expect(
        clippy::too_many_lines,
        reason = "dispatches all legacy .cel runtime commands in one flat state-machine match"
    )]
    fn execute_one(&mut self, cmd: &CelCommand, host: &mut ScriptHost) {
        match cmd {
            CelCommand::Wait { duration } => {
                self.active_timer = *duration;
            }
            CelCommand::Print {
                text,
                duration,
                origin,
                row,
                column,
            } => {
                host.printed_messages.push(PrintedMessage {
                    text: text.clone(),
                    duration: *duration,
                    origin: origin.clone(),
                    row: *row,
                    column: *column,
                });
            }
            CelCommand::Select { object } => {
                host.select_by_name(object);
            }
            CelCommand::Center { time } => {
                if let Some(target) = host.selected_object().cloned() {
                    let obs_pos = host.simulation.observer().position();
                    let to_target = target.position.offset_from_km(obs_pos);
                    if let Some(dir) = to_target.try_normalize() {
                        let q = DQuat::from_rotation_arc(-DVec3::Z, dir);
                        host.simulation.observer_mut().start_goto(obs_pos, q, *time);
                    }
                }
            }
            CelCommand::Follow => host.set_observer_frame(CoordinateSystem::Ecliptic),
            CelCommand::Synchronous => host.set_observer_frame(CoordinateSystem::BodyFixed),
            CelCommand::Chase => host.set_observer_frame(CoordinateSystem::Chase),
            CelCommand::Lock => host.set_observer_frame(CoordinateSystem::PhaseLock),
            CelCommand::Goto {
                time,
                distance_radii,
                ..
            } => {
                if let Some(sel) = host.selected_object().cloned() {
                    let dist = distance_radii.map(|r| r * sel.radius_km);
                    host.goto_object(sel.id, dist, *time);
                }
            }
            CelCommand::GotoLongLat {
                time,
                longitude_deg,
                latitude_deg,
                distance_radii,
                ..
            } => {
                if let Some(sel) = host.selected_object().cloned() {
                    host.goto_long_lat(
                        sel.id,
                        *longitude_deg,
                        *latitude_deg,
                        *distance_radii * sel.radius_km,
                        *time,
                    );
                }
            }
            CelCommand::GotoLoc {
                time,
                position,
                orientation,
            } => {
                host.simulation
                    .observer_mut()
                    .start_goto(*position, *orientation, *time);
            }
            CelCommand::Move { duration, velocity } => {
                self.active_timer = *duration;
                self.active_move_vel = Some(*velocity);
            }
            CelCommand::Orbit {
                axis,
                rate_deg_per_sec,
                duration,
            }
            | CelCommand::Rotate {
                axis,
                rate_deg_per_sec,
                duration,
            } => {
                self.active_timer = *duration;
                self.active_orbit = Some((*axis, *rate_deg_per_sec));
            }
            CelCommand::SetOrientation { orientation } => {
                host.set_observer_orientation(*orientation);
            }
            CelCommand::SetTime { jd } => {
                host.simulation.set_time_jd(*jd);
            }
            CelCommand::SetTimeRate { rate } => {
                host.simulation.set_time_scale(*rate);
            }
            CelCommand::LoadFragment {
                catalog_type,
                fragment,
            } => {
                host.load_fragment(catalog_type, fragment);
            }
            CelCommand::Verbosity { level } => {
                host.verbosity = *level;
            }
            CelCommand::SetWindowBordersVisible { visible } => {
                host.window_borders_visible = *visible;
            }
            CelCommand::SplitView => {
                host.view_count += 1;
            }
            CelCommand::DeleteView => {
                host.view_count = host.view_count.saturating_sub(1).max(1);
                host.active_view = host.active_view.min(host.view_count - 1);
            }
            CelCommand::SingleView => {
                host.view_count = 1;
                host.active_view = 0;
            }
            CelCommand::RenderFlags { set, clear } => {
                for f in set {
                    host.set_render_flag(f, true);
                }
                for f in clear {
                    host.set_render_flag(f, false);
                }
            }
            CelCommand::Labels { set, clear } => {
                for f in set {
                    host.label_flags.insert(f.clone(), true);
                }
                for f in clear {
                    host.label_flags.insert(f.clone(), false);
                }
            }
            CelCommand::Mark { object, marker } => {
                if let Some(obj) = host.find_object(object).map(|o| o.id)
                    && let Some(target) = host.object_mut(obj)
                {
                    target.marker = Some(marker.clone());
                }
            }
            CelCommand::Unmark { object } => {
                if let Some(obj) = host.find_object(object).map(|o| o.id)
                    && let Some(target) = host.object_mut(obj)
                {
                    target.marker = None;
                }
            }
            CelCommand::UnmarkAll => host.unmark_all(),
            CelCommand::ConstellationColor {
                rgb,
                constellations,
            } => {
                for name in constellations {
                    host.constellation_colors.insert(name.clone(), *rgb);
                }
            }
            CelCommand::Exit => host.exit_requested = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parses_successfully(source: &str) -> bool {
        matches!(parse_cel_script(source), Ok(seq) if seq.len() == 1)
    }

    /// Direct port of `test/unit/legacy_cmdparser_test.cpp`:
    /// "Time command validates UTC dates"
    #[test]
    fn time_command_validates_utc_dates() {
        assert!(parses_successfully(
            r#"{ time { utc "2000-01-01T12:00:00" } }"#
        ));
        assert!(!parses_successfully(r#"{ time { utc "not-a-date" } }"#));
        assert!(!parses_successfully(
            r#"{ time { utc "2000-13-01T12:00:00" } }"#
        ));
        assert!(!parses_successfully(
            r#"{ time { utc "2000-01-01T12:00:00junk" } }"#
        ));
    }

    /// Direct port of `test/unit/legacy_cmdparser_test.cpp`:
    /// "Setorientation rejects invalid rotations"
    #[test]
    fn setorientation_rejects_invalid_rotations() {
        assert!(parses_successfully(
            r#"{ setorientation { angle 10 axis [1 0 0] } }"#
        ));
        assert!(parses_successfully(r#"{ setorientation { ow 1 } }"#));
        assert!(!parses_successfully(r#"{ setorientation { angle 10 } }"#));
        assert!(!parses_successfully(
            r#"{ setorientation { angle 10 axis [0 0 0] } }"#
        ));
        assert!(!parses_successfully(
            r#"{ setorientation { angle 10 axis [1e-50 0 0] } }"#
        ));
        assert!(!parses_successfully(r#"{ setorientation { } }"#));
    }
}
