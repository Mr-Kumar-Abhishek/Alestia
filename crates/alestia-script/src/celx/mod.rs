//! Sandboxed `.celx` Lua scripting runtime powered by pure-Rust `piccolo`
//! (`FR-040`, `FR-041`, `US-S10-02`..`US-S10-04`).
//!
//! Exposes Celestia's `.celx` API (`celestia`, `observer`, `object`, `position`,
//! `rotation`, `vector`, `frame`, `phase`, `category`, `wait` coroutines, and safe
//! `celx_gl` overlay bindings) inside a memory- and fuel-bounded sandbox with zero
//! filesystem/OS access or raw C pointers.

pub mod gl;

use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex};

use alestia_engine::{Atmosphere, CoordinateSystem, UniversalCoord, UserCategoryId};
use glam::{DQuat, DVec3};
use piccolo::{
    Callback, CallbackReturn, Closure, Context, Executor, ExecutorMode, Fuel, Lua, MetaMethod,
    StashedExecutor, Table, UserData, Value,
};

use crate::host::{PrintedMessage, ScriptHost, ScriptMarker, ScriptObjectKind, ScriptPhase};
use crate::legacy::ScriptStatus;

/// Sandbox execution limits guarding against runaway scripts and OOM attacks (`US-S10-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Maximum Lua VM heap memory in bytes (default `16 MiB`).
    pub max_memory_bytes: usize,
    /// Maximum VM instruction fuel executed per single `tick()` call (default `200_000`).
    pub max_fuel_per_tick: i32,
    /// Maximum cumulative VM instruction fuel across the script's lifetime (default `5_000_000`).
    pub max_total_fuel: u64,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: 16 * 1024 * 1024,
            max_fuel_per_tick: 200_000,
            max_total_fuel: 5_000_000,
        }
    }
}

/// Errors reported while compiling or executing a `.celx` Lua script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CelxError {
    /// Lua syntax / compilation error.
    Compile(String),
    /// Lua runtime error.
    Runtime(String),
    /// Script exceeded memory or instruction-fuel sandbox budget.
    SandboxLimitExceeded(String),
}

impl fmt::Display for CelxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(msg) => write!(f, "celx compile error: {msg}"),
            Self::Runtime(msg) => write!(f, "celx runtime error: {msg}"),
            Self::SandboxLimitExceeded(msg) => write!(f, "celx sandbox limit exceeded: {msg}"),
        }
    }
}

impl Error for CelxError {}

#[derive(Clone, Copy, Debug)]
struct LuaObjectHandle(u64);

#[derive(Clone, Copy, Debug)]
struct LuaPosition(UniversalCoord);

#[derive(Clone, Copy, Debug)]
struct LuaVector(DVec3);

#[derive(Clone, Copy, Debug)]
struct LuaRotation(DQuat);

#[derive(Clone, Copy, Debug)]
struct LuaFrame {
    coord_sys: CoordinateSystem,
    ref_obj: Option<u64>,
    target_obj: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct LuaPhase(ScriptPhase);

#[derive(Clone, Copy, Debug)]
struct LuaCategory(UserCategoryId);

#[derive(Clone, Debug, Default)]
struct WaitSlot {
    pending_wait: Option<f64>,
}

/// Sandboxed coroutine-driven `.celx` Lua script runner (`FR-040`, `US-S10-02`).
pub struct CelxRunner {
    lua: Lua,
    executor: StashedExecutor,
    host: Arc<Mutex<ScriptHost>>,
    wait_slot: Arc<Mutex<WaitSlot>>,
    wait_remaining: f64,
    limits: SandboxLimits,
    total_fuel_used: u64,
    finished: bool,
}

impl fmt::Debug for CelxRunner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CelxRunner")
            .field("wait_remaining", &self.wait_remaining)
            .field("total_fuel_used", &self.total_fuel_used)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl CelxRunner {
    /// Compile `source` inside a fresh sandboxed `piccolo` Lua VM bound to `host`.
    ///
    /// # Errors
    /// Returns [`CelxError::Compile`] if `source` has invalid Lua syntax.
    pub fn new(
        source: &str,
        host: Arc<Mutex<ScriptHost>>,
        limits: SandboxLimits,
    ) -> Result<Self, CelxError> {
        let mut lua = Lua::core();
        let wait_slot = Arc::new(Mutex::new(WaitSlot::default()));

        let h_install = Arc::clone(&host);
        let w_install = Arc::clone(&wait_slot);
        let src_owned = source.to_owned();

        let executor = lua
            .try_enter(move |ctx| {
                install_celx_environment(ctx, h_install, w_install)?;
                let closure = Closure::load(ctx, Some("script.celx"), src_owned.as_bytes())?;
                let exec = Executor::start(ctx, closure.into(), ());
                Ok(ctx.stash(exec))
            })
            .map_err(|err| CelxError::Compile(err.to_string()))?;

        Ok(Self {
            lua,
            executor,
            host,
            wait_slot,
            wait_remaining: 0.0,
            limits,
            total_fuel_used: 0,
            finished: false,
        })
    }

    /// Return the current Lua VM heap usage in bytes.
    #[must_use]
    pub fn memory_bytes(&self) -> usize {
        self.lua.total_memory()
    }

    /// Return the cumulative VM instruction fuel consumed so far.
    #[must_use]
    pub const fn total_fuel_used(&self) -> u64 {
        self.total_fuel_used
    }

    /// Advance the `.celx` coroutine by `dt_seconds`, respecting `wait(duration)` yields
    /// and enforcing sandbox memory and instruction fuel limits.
    ///
    /// # Errors
    /// Returns [`CelxError::Runtime`] on Lua error or [`CelxError::SandboxLimitExceeded`]
    /// if memory or instruction budgets are exceeded.
    pub fn tick(&mut self, dt_seconds: f64) -> Result<ScriptStatus, CelxError> {
        if self.finished {
            return Ok(ScriptStatus::Finished);
        }

        let dt = dt_seconds.max(0.0);
        if self.wait_remaining > 0.0 {
            if let Ok(mut h) = self.host.lock() {
                h.simulation.tick(dt.min(self.wait_remaining));
            }
            self.wait_remaining -= dt;
            if self.wait_remaining > 1.0e-9 {
                return Ok(ScriptStatus::Running);
            }
            self.wait_remaining = 0.0;
        }

        // Resume suspended coroutine if it previously yielded on `wait(...)`.
        let mode = self.lua.enter(|ctx| ctx.fetch(&self.executor).mode());
        if mode == ExecutorMode::Suspended {
            self.lua
                .try_enter(|ctx| {
                    ctx.fetch(&self.executor)
                        .resume(ctx, ())
                        .map_err(piccolo::Error::from)
                })
                .map_err(|err| CelxError::Runtime(err.to_string()))?;
        } else if mode == ExecutorMode::Stopped {
            self.finished = true;
            return Ok(ScriptStatus::Finished);
        }

        let budget = self.limits.max_fuel_per_tick.max(100);
        let mut fuel = Fuel::with(budget);
        let stepped = self
            .lua
            .enter(|ctx| ctx.fetch(&self.executor).step(ctx, &mut fuel));

        let consumed = u64::try_from((budget - fuel.remaining()).max(1)).unwrap_or(1);
        self.total_fuel_used = self.total_fuel_used.saturating_add(consumed);

        if self.lua.total_memory() > self.limits.max_memory_bytes {
            self.finished = true;
            return Err(CelxError::SandboxLimitExceeded(format!(
                "Lua memory {} exceeds limit {}",
                self.lua.total_memory(),
                self.limits.max_memory_bytes
            )));
        }
        if self.total_fuel_used > self.limits.max_total_fuel {
            self.finished = true;
            return Err(CelxError::SandboxLimitExceeded(format!(
                "Lua instruction fuel {} exceeds limit {}",
                self.total_fuel_used, self.limits.max_total_fuel
            )));
        }

        if !stepped {
            // Fuel exhausted for this tick without yielding — continue next tick.
            return Ok(ScriptStatus::Running);
        }

        let post_mode = self.lua.enter(|ctx| ctx.fetch(&self.executor).mode());
        if post_mode == ExecutorMode::Result {
            let take_res =
                self.lua.try_enter(
                    |ctx| match ctx.fetch(&self.executor).take_result::<()>(ctx) {
                        Ok(Ok(())) => Ok(()),
                        Ok(Err(lua_err)) => Err(lua_err),
                        Err(bad_mode) => Err(piccolo::Error::from(bad_mode)),
                    },
                );
            take_res.map_err(|err| CelxError::Runtime(err.to_string()))?;
        }

        let final_mode = self.lua.enter(|ctx| ctx.fetch(&self.executor).mode());
        match final_mode {
            ExecutorMode::Suspended => {
                if let Ok(mut slot) = self.wait_slot.lock()
                    && let Some(secs) = slot.pending_wait.take()
                {
                    self.wait_remaining = secs.max(0.0);
                }
                Ok(ScriptStatus::Running)
            }
            ExecutorMode::Stopped => {
                self.finished = true;
                Ok(ScriptStatus::Finished)
            }
            _ => Ok(ScriptStatus::Running),
        }
    }

    /// Run the `.celx` script until completion (stepping wait timers by `step_dt`).
    ///
    /// # Errors
    /// Propagates any [`CelxError`] raised during execution.
    pub fn run_to_completion(&mut self, step_dt: f64, max_ticks: usize) -> Result<bool, CelxError> {
        let dt = step_dt.max(1.0e-2);
        for _ in 0..max_ticks {
            if self.tick(dt)? == ScriptStatus::Finished {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn val_as_f64(val: Value<'_>) -> Option<f64> {
    match val {
        Value::Number(n) => Some(n),
        Value::Integer(i) =>
        {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Lua integer to f64 conversion matches Lua 5.4 semantics"
            )]
            Some(i as f64)
        }
        _ => None,
    }
}

fn val_as_string(val: Value<'_>) -> Option<String> {
    match val {
        Value::String(s) => s.to_str().ok().map(str::to_owned),
        _ => None,
    }
}

fn val_to_display(val: Value<'_>) -> String {
    match val {
        Value::Nil => String::from("nil"),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Number(n) => format!("{n}"),
        Value::String(s) => s.to_str().unwrap_or("<bytes>").to_owned(),
        Value::Table(_) => String::from("table"),
        Value::Function(_) => String::from("function"),
        Value::Thread(_) => String::from("thread"),
        Value::UserData(_) => String::from("userdata"),
    }
}

fn make_position_ud<'gc>(
    ctx: Context<'gc>,
    pos: UniversalCoord,
) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaPosition(pos));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    methods.set(
        ctx,
        "getx",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let p = ud.downcast_static::<LuaPosition>()?;
            stack.replace(ctx, p.0.x.to_f64());
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "gety",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let p = ud.downcast_static::<LuaPosition>()?;
            stack.replace(ctx, p.0.y.to_f64());
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "getz",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let p = ud.downcast_static::<LuaPosition>()?;
            stack.replace(ctx, p.0.z.to_f64());
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "distanceto",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let pa = a.downcast_static::<LuaPosition>()?;
            let pb = b.downcast_static::<LuaPosition>()?;
            stack.replace(ctx, pa.0.distance_km(pb.0));
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "vectorto",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let pa = a.downcast_static::<LuaPosition>()?;
            let pb = b.downcast_static::<LuaPosition>()?;
            let delta = pb.0.offset_from_km(pa.0);
            let v = make_vector_ud(ctx, delta)?;
            stack.replace(ctx, v);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "addvector",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let pa = a.downcast_static::<LuaPosition>()?;
            let vb = b.downcast_static::<LuaVector>()?;
            let p = make_position_ud(ctx, pa.0.offset_km(vb.0))?;
            stack.replace(ctx, p);
            Ok(CallbackReturn::Return)
        }),
    )?;

    mt.set(ctx, MetaMethod::Index, methods)?;
    mt.set(
        ctx,
        "__sub",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let pa = a.downcast_static::<LuaPosition>()?;
            let pb = b.downcast_static::<LuaPosition>()?;
            let v = make_vector_ud(ctx, pa.0.offset_from_km(pb.0))?;
            stack.replace(ctx, v);
            Ok(CallbackReturn::Return)
        }),
    )?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

fn make_vector_ud<'gc>(ctx: Context<'gc>, v: DVec3) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaVector(v));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    methods.set(
        ctx,
        "getx",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            stack.replace(ctx, ud.downcast_static::<LuaVector>()?.0.x);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "gety",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            stack.replace(ctx, ud.downcast_static::<LuaVector>()?.0.y);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "getz",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            stack.replace(ctx, ud.downcast_static::<LuaVector>()?.0.z);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "length",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            stack.replace(ctx, ud.downcast_static::<LuaVector>()?.0.length());
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "normalize",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let n = ud.downcast_static::<LuaVector>()?.0.normalize_or_zero();
            let out = make_vector_ud(ctx, n)?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "dot",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let va = a.downcast_static::<LuaVector>()?.0;
            let vb = b.downcast_static::<LuaVector>()?.0;
            stack.replace(ctx, va.dot(vb));
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "cross",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let va = a.downcast_static::<LuaVector>()?.0;
            let vb = b.downcast_static::<LuaVector>()?.0;
            let out = make_vector_ud(ctx, va.cross(vb))?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;

    methods.set(
        ctx,
        "add",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let out = make_vector_ud(
                ctx,
                a.downcast_static::<LuaVector>()?.0 + b.downcast_static::<LuaVector>()?.0,
            )?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "sub",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let out = make_vector_ud(
                ctx,
                a.downcast_static::<LuaVector>()?.0 - b.downcast_static::<LuaVector>()?.0,
            )?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

fn make_rotation_ud<'gc>(ctx: Context<'gc>, q: DQuat) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaRotation(q.normalize()));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    methods.set(
        ctx,
        "real",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            stack.replace(ctx, ud.downcast_static::<LuaRotation>()?.0.w);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "imag",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let q = ud.downcast_static::<LuaRotation>()?.0;
            let out = make_vector_ud(ctx, DVec3::new(q.x, q.y, q.z))?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "transform",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (r, v): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let q = r.downcast_static::<LuaRotation>()?.0;
            let vec = v.downcast_static::<LuaVector>()?.0;
            let out = make_vector_ud(ctx, q * vec)?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "slerp",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b, t): (UserData<'_>, UserData<'_>, f64) = stack.consume(ctx)?;
            let qa = a.downcast_static::<LuaRotation>()?.0;
            let qb = b.downcast_static::<LuaRotation>()?.0;
            let out = make_rotation_ud(ctx, qa.slerp(qb, t.clamp(0.0, 1.0)))?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;

    methods.set(
        ctx,
        "mul",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (a, b): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
            let qa = a.downcast_static::<LuaRotation>()?.0;
            let qb = b.downcast_static::<LuaRotation>()?.0;
            let out = make_rotation_ud(ctx, qa * qb)?;
            stack.replace(ctx, out);
            Ok(CallbackReturn::Return)
        }),
    )?;

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

fn make_frame_ud<'gc>(
    ctx: Context<'gc>,
    frame: LuaFrame,
    host: Arc<Mutex<ScriptHost>>,
) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, frame);
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    methods.set(
        ctx,
        "getcoordinatesystem",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let f = ud.downcast_static::<LuaFrame>()?;
            let name = match f.coord_sys {
                CoordinateSystem::Universal => "universal",
                CoordinateSystem::Ecliptic => "ecliptic",
                CoordinateSystem::Equatorial => "equatorial",
                CoordinateSystem::BodyFixed => "bodyfixed",
                CoordinateSystem::PhaseLock => "lock",
                CoordinateSystem::Chase => "chase",
            };
            stack.replace(ctx, name);
            Ok(CallbackReturn::Return)
        }),
    )?;
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "getrefobject",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let f = ud.downcast_static::<LuaFrame>()?;
                if let Some(id) = f.ref_obj {
                    let obj = make_object_ud(ctx, id, Arc::clone(&h))?;
                    stack.replace(ctx, obj);
                } else {
                    stack.replace(ctx, Value::Nil);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "gettargetobject",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let f = ud.downcast_static::<LuaFrame>()?;
                if let Some(id) = f.target_obj {
                    let obj = make_object_ud(ctx, id, Arc::clone(&h))?;
                    stack.replace(ctx, obj);
                } else {
                    stack.replace(ctx, Value::Nil);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    methods.set(
        ctx,
        "to",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (_f, val): (UserData<'_>, Value<'_>) = stack.consume(ctx)?;
            stack.replace(ctx, val);
            Ok(CallbackReturn::Return)
        }),
    )?;
    methods.set(
        ctx,
        "from",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let (_f, val): (UserData<'_>, Value<'_>) = stack.consume(ctx)?;
            stack.replace(ctx, val);
            Ok(CallbackReturn::Return)
        }),
    )?;

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

fn make_phase_ud<'gc>(
    ctx: Context<'gc>,
    phase: ScriptPhase,
    host: Arc<Mutex<ScriptHost>>,
) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaPhase(phase));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    methods.set(
        ctx,
        "timespan",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let ud: UserData<'_> = stack.consume(ctx)?;
            let p = ud.downcast_static::<LuaPhase>()?.0;
            stack.replace(ctx, (p.start_jd, p.end_jd));
            Ok(CallbackReturn::Return)
        }),
    )?;
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "orbitframe",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let p = ud.downcast_static::<LuaPhase>()?.0;
                let fr = make_frame_ud(
                    ctx,
                    LuaFrame {
                        coord_sys: p.orbit_frame,
                        ref_obj: None,
                        target_obj: None,
                    },
                    Arc::clone(&h),
                )?;
                stack.replace(ctx, fr);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "bodyframe",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let p = ud.downcast_static::<LuaPhase>()?.0;
                let fr = make_frame_ud(
                    ctx,
                    LuaFrame {
                        coord_sys: p.body_frame,
                        ref_obj: None,
                        target_obj: None,
                    },
                    Arc::clone(&h),
                )?;
                stack.replace(ctx, fr);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

fn make_category_ud<'gc>(
    ctx: Context<'gc>,
    cat_id: UserCategoryId,
    host: Arc<Mutex<ScriptHost>>,
) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaCategory(cat_id));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "getname",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let cid = ud.downcast_static::<LuaCategory>()?.0;
                let name = h
                    .lock()
                    .ok()
                    .and_then(|g| g.categories.get(cid).map(|c| c.name().to_owned()))
                    .unwrap_or_default();
                stack.replace(ctx, name);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "addobject",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let (cat_ud, obj_ud): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
                let cid = cat_ud.downcast_static::<LuaCategory>()?.0;
                let oid = obj_ud.downcast_static::<LuaObjectHandle>()?.0;
                let ok = h.lock().ok().is_some_and(|mut g| {
                    g.category_object(oid)
                        .is_some_and(|co| g.categories.add_object(co, cid))
                });
                stack.replace(ctx, ok);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "removeobject",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let (cat_ud, obj_ud): (UserData<'_>, UserData<'_>) = stack.consume(ctx)?;
                let cid = cat_ud.downcast_static::<LuaCategory>()?.0;
                let oid = obj_ud.downcast_static::<LuaObjectHandle>()?.0;
                let ok = h.lock().ok().is_some_and(|mut g| {
                    g.category_object(oid)
                        .is_some_and(|co| g.categories.remove_object(&co, cid))
                });
                stack.replace(ctx, ok);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

#[expect(
    clippy::too_many_lines,
    reason = "registers all cohesive Celestia object userdata methods in one place"
)]
fn make_object_ud<'gc>(
    ctx: Context<'gc>,
    object_id: u64,
    host: Arc<Mutex<ScriptHost>>,
) -> Result<Value<'gc>, piccolo::Error<'gc>> {
    let ud = UserData::new_static(&ctx, LuaObjectHandle(object_id));
    let mt = Table::new(&ctx);
    let methods = Table::new(&ctx);

    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "name",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let name = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| o.name.clone()))
                    .unwrap_or_default();
                stack.replace(ctx, name);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "type",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let kind = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| o.kind.as_celx_str()))
                    .unwrap_or("null");
                stack.replace(ctx, kind);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "absmag",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let mag = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| f64::from(o.abs_mag)))
                    .unwrap_or(0.0);
                stack.replace(ctx, mag);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "radius",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let radius = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| o.radius_km))
                    .unwrap_or(0.0);
                stack.replace(ctx, radius);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "getposition",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let pos = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| o.position))
                    .unwrap_or(UniversalCoord::ZERO);
                let val = make_position_ud(ctx, pos)?;
                stack.replace(ctx, val);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "setatmosphere",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let (ud, tbl): (UserData<'_>, Table<'_>) = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let atmo = parse_lua_atmosphere(ctx, tbl);
                if let Ok(mut guard) = h.lock()
                    && let Some(obj) = guard.object_mut(id)
                {
                    obj.atmosphere = Some(atmo);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "mark",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let id = match stack.get(0) {
                    Value::UserData(ud) => ud.downcast_static::<LuaObjectHandle>()?.0,
                    _ => {
                        stack.clear();
                        return Ok(CallbackReturn::Return);
                    }
                };
                let color = val_as_string(stack.get(1)).unwrap_or_else(|| String::from("green"));
                let symbol = val_as_string(stack.get(2)).unwrap_or_else(|| String::from("diamond"));
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "marker size and alpha fit cleanly in f32"
                )]
                let size_px = val_as_f64(stack.get(3)).unwrap_or(10.0) as f32;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "marker alpha fits cleanly in f32"
                )]
                let alpha = val_as_f64(stack.get(4)).unwrap_or(1.0) as f32;
                stack.clear();
                if let Ok(mut guard) = h.lock()
                    && let Some(obj) = guard.object_mut(id)
                {
                    obj.marker = Some(ScriptMarker {
                        color,
                        symbol,
                        size_px,
                        alpha,
                    });
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "unmark",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                if let Ok(mut guard) = h.lock()
                    && let Some(obj) = guard.object_mut(id)
                {
                    obj.marker = None;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        methods.set(
            ctx,
            "phases",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let ud: UserData<'_> = stack.consume(ctx)?;
                let id = ud.downcast_static::<LuaObjectHandle>()?.0;
                let phases = h
                    .lock()
                    .ok()
                    .and_then(|g| g.object(id).map(|o| o.phases.clone()))
                    .unwrap_or_default();
                let list = Table::new(&ctx);
                for (idx, ph) in phases.into_iter().enumerate() {
                    let ph_ud = make_phase_ud(ctx, ph, Arc::clone(&h))?;
                    #[expect(
                        clippy::cast_possible_wrap,
                        reason = "phase table length is small and fits i64"
                    )]
                    list.set(ctx, (idx + 1) as i64, ph_ud)?;
                }
                stack.replace(ctx, list);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    mt.set(ctx, MetaMethod::Index, methods)?;
    ud.set_metatable(&ctx, Some(mt));
    Ok(ud.into())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "atmosphere parameters are f32 matching alestia-engine::Atmosphere"
)]
fn parse_lua_atmosphere<'gc>(ctx: Context<'gc>, tbl: Table<'gc>) -> Atmosphere {
    let read_rgb = |key: &'static str| -> Option<[f32; 3]> {
        if let Value::Table(arr) = tbl.get(ctx, key) {
            let r = val_as_f64(arr.get(ctx, 1_i64))? as f32;
            let g = val_as_f64(arr.get(ctx, 2_i64))? as f32;
            let b = val_as_f64(arr.get(ctx, 3_i64))? as f32;
            Some([r, g, b])
        } else {
            None
        }
    };

    Atmosphere {
        height_km: val_as_f64(tbl.get(ctx, "height")).unwrap_or(60.0) as f32,
        mie_coeff: val_as_f64(tbl.get(ctx, "mie")).map(|v| v as f32),
        mie_asymmetry: val_as_f64(tbl.get(ctx, "mieasymmetry")).map(|v| v as f32),
        mie_scale_height_km: val_as_f64(tbl.get(ctx, "miescaleheight")).map(|v| v as f32),
        rayleigh_coeff: read_rgb("rayleigh"),
        rayleigh_scale_height_km: val_as_f64(tbl.get(ctx, "rayleighscaleheight")).map(|v| v as f32),
        absorption_coeff: read_rgb("absorption"),
        ..Atmosphere::default()
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "registers all cohesive Celestia observer methods in one place"
)]
fn make_observer_table<'gc>(
    ctx: Context<'gc>,
    host: Arc<Mutex<ScriptHost>>,
) -> Result<Table<'gc>, piccolo::Error<'gc>> {
    let obs = Table::new(&ctx);

    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "getposition",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                stack.clear();
                let pos = h
                    .lock()
                    .ok()
                    .map_or(UniversalCoord::ZERO, |g| g.simulation.observer().position());
                let val = make_position_ud(ctx, pos)?;
                stack.replace(ctx, val);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "setposition",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(p) = ud.downcast_static::<LuaPosition>()
                    && let Ok(mut g) = h.lock()
                {
                    g.simulation.observer_mut().set_position(p.0);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "getorientation",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                stack.clear();
                let q = h
                    .lock()
                    .ok()
                    .map_or(DQuat::IDENTITY, |g| g.simulation.observer().orientation());
                let val = make_rotation_ud(ctx, q)?;
                stack.replace(ctx, val);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "setorientation",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(r) = ud.downcast_static::<LuaRotation>()
                    && let Ok(mut g) = h.lock()
                {
                    g.set_observer_orientation(r.0);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "follow",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                    && let Ok(mut g) = h.lock()
                {
                    g.selection_id = Some(obj.0);
                    g.set_observer_frame(CoordinateSystem::Ecliptic);
                } else if let Ok(mut g) = h.lock() {
                    g.set_observer_frame(CoordinateSystem::Ecliptic);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "synchronous",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.set_observer_frame(CoordinateSystem::BodyFixed);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "chase",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.set_observer_frame(CoordinateSystem::Chase);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "lock",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.set_observer_frame(CoordinateSystem::PhaseLock);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "goto",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                {
                    let dur = val_as_f64(stack.get(2)).unwrap_or(5.0);
                    if let Ok(mut g) = h.lock() {
                        g.goto_object(obj.0, None, dur);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "gotodistance",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                {
                    let dist_km = val_as_f64(stack.get(2)).unwrap_or(10_000.0);
                    let dur = val_as_f64(stack.get(3)).unwrap_or(5.0);
                    if let Ok(mut g) = h.lock() {
                        g.goto_object(obj.0, Some(dist_km), dur);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "gotolonglat",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                {
                    let lon = val_as_f64(stack.get(2)).unwrap_or(0.0);
                    let lat = val_as_f64(stack.get(3)).unwrap_or(0.0);
                    let dist = val_as_f64(stack.get(4)).unwrap_or(20_000.0);
                    let dur = val_as_f64(stack.get(5)).unwrap_or(5.0);
                    if let Ok(mut g) = h.lock() {
                        g.goto_long_lat(obj.0, lon, lat, dist, dur);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "center",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                {
                    let dur = val_as_f64(stack.get(2)).unwrap_or(1.0);
                    if let Ok(mut g) = h.lock()
                        && let Some(target) = g.object(obj.0).cloned()
                    {
                        let obs_pos = g.simulation.observer().position();
                        let dir = target
                            .position
                            .offset_from_km(obs_pos)
                            .try_normalize()
                            .unwrap_or(-DVec3::Z);
                        let q = DQuat::from_rotation_arc(-DVec3::Z, dir);
                        g.simulation.observer_mut().start_goto(obs_pos, q, dur);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "getfov",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                stack.clear();
                let fov = h.lock().ok().map_or(45.0_f64.to_radians(), |g| {
                    f64::from(g.simulation.observer().fov_rad())
                });
                stack.replace(ctx, fov);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "setfov",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "observer FOV is stored as f32 radians"
                )]
                if let Some(fov) = val_as_f64(stack.get(1))
                    && let Ok(mut g) = h.lock()
                {
                    g.simulation.observer_mut().set_fov_rad(fov as f32);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "getframe",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                stack.clear();
                let coord_sys = h.lock().ok().map_or(CoordinateSystem::Universal, |g| {
                    g.simulation.observer().frame().coord_sys
                });
                let fr = make_frame_ud(
                    ctx,
                    LuaFrame {
                        coord_sys,
                        ref_obj: None,
                        target_obj: None,
                    },
                    Arc::clone(&h),
                )?;
                stack.replace(ctx, fr);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "setframe",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(fr) = ud.downcast_static::<LuaFrame>()
                    && let Ok(mut g) = h.lock()
                {
                    g.set_observer_frame(fr.coord_sys);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        obs.set(
            ctx,
            "setsurface",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Some(s) = val_as_string(stack.get(1))
                    && let Ok(mut g) = h.lock()
                {
                    g.active_surface = s;
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    Ok(obs)
}

#[expect(
    clippy::too_many_lines,
    reason = "registers all cohesive global celestia.* API bindings in one initialization pass"
)]
fn install_celx_environment<'gc>(
    ctx: Context<'gc>,
    host: Arc<Mutex<ScriptHost>>,
    wait_slot: Arc<Mutex<WaitSlot>>,
) -> Result<(), piccolo::Error<'gc>> {
    // Version globals checked by upstream `version.celx`.
    ctx.set_global("_VERSION", "Lua 5.4 (Alestia/piccolo)")?;
    ctx.set_global("_RELEASE", "Alestia 0.1.0")?;
    ctx.set_global("_LUAJIT_VERSION", Value::Nil)?;

    // Sandboxed print(...) captures output into ScriptHost::log_output.
    {
        let h = Arc::clone(&host);
        ctx.set_global(
            "print",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let mut parts = Vec::with_capacity(stack.len());
                for i in 0..stack.len() {
                    parts.push(val_to_display(stack.get(i)));
                }
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.log_output.push(parts.join("\t"));
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // Coroutine wait(seconds) yields control back to CelxRunner::tick.
    {
        let ws = Arc::clone(&wait_slot);
        ctx.set_global(
            "wait",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let secs = val_as_f64(stack.get(0)).unwrap_or(0.0).max(0.0);
                stack.clear();
                if let Ok(mut slot) = ws.lock() {
                    slot.pending_wait = Some(secs);
                }
                Ok(CallbackReturn::Yield {
                    to_thread: None,
                    then: None,
                })
            }),
        )?;
    }

    let celestia = Table::new(&ctx);

    celestia.set(
        ctx,
        "version",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            stack.replace(ctx, "Alestia 0.1.0 (Celestia 1.7.0 compatible)");
            Ok(CallbackReturn::Return)
        }),
    )?;

    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "flash",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let msg = val_as_string(stack.get(1)).unwrap_or_default();
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.flash_messages.push(msg);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "print",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let text = val_as_string(stack.get(1)).unwrap_or_default();
                let duration = val_as_f64(stack.get(2)).unwrap_or(5.0);
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "screen grid row/column indices fit cleanly in i32"
                )]
                let row = val_as_f64(stack.get(5)).unwrap_or(0.0) as i32;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "screen grid row/column indices fit cleanly in i32"
                )]
                let column = val_as_f64(stack.get(6)).unwrap_or(0.0) as i32;
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.printed_messages.push(PrintedMessage {
                        text,
                        duration,
                        origin: String::from("bottomleft"),
                        row,
                        column,
                    });
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "find",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let name = val_as_string(stack.get(1)).unwrap_or_default();
                let found_id = h
                    .lock()
                    .ok()
                    .and_then(|g| g.find_object(&name).map(|o| o.id));
                if let Some(id) = found_id {
                    let obj = make_object_ud(ctx, id, Arc::clone(&h))?;
                    stack.replace(ctx, obj);
                } else {
                    stack.replace(ctx, Value::Nil);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "select",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::UserData(ud) = stack.get(1)
                    && let Ok(obj) = ud.downcast_static::<LuaObjectHandle>()
                    && let Ok(mut g) = h.lock()
                {
                    g.selection_id = Some(obj.0);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "getselection",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let sel_id = h.lock().ok().and_then(|g| g.selection_id);
                if let Some(id) = sel_id {
                    let obj = make_object_ud(ctx, id, Arc::clone(&h))?;
                    stack.replace(ctx, obj);
                } else {
                    stack.replace(ctx, Value::Nil);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "getobserver",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let obs = make_observer_table(ctx, Arc::clone(&h))?;
                stack.replace(ctx, obs);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "pause",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let arg = stack.get(1);
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    let next = match arg {
                        Value::Boolean(b) => b,
                        _ => !g.simulation.is_paused(),
                    };
                    g.simulation.set_paused(next);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "gettime",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let jd = h.lock().ok().map_or(0.0, |g| g.simulation.time_jd());
                stack.replace(ctx, jd);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "settime",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Some(jd) = val_as_f64(stack.get(1))
                    && let Ok(mut g) = h.lock()
                {
                    g.simulation.set_time_jd(jd);
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "getstarcolor",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let color = h
                    .lock()
                    .ok()
                    .map_or_else(String::new, |g| g.star_color.clone());
                stack.replace(ctx, color);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "setstarcolor",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let val = match stack.get(1) {
                    Value::Boolean(b) => b.to_string(),
                    other => val_as_string(other).unwrap_or_default(),
                };
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.star_color = val;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "show",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                for i in 1..stack.len() {
                    if let Some(flag) = val_as_string(stack.get(i))
                        && let Ok(mut g) = h.lock()
                    {
                        g.set_render_flag(&flag, true);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "hide",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                for i in 1..stack.len() {
                    if let Some(flag) = val_as_string(stack.get(i))
                        && let Ok(mut g) = h.lock()
                    {
                        g.set_render_flag(&flag, false);
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "getrenderflags",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let tbl = Table::new(&ctx);
                if let Ok(g) = h.lock() {
                    for (k, &v) in &g.render_flags {
                        tbl.set(ctx, ctx.intern(k.as_bytes()), v)?;
                    }
                }
                stack.replace(ctx, tbl);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "setrenderflags",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                if let Value::Table(tbl) = stack.get(1)
                    && let Ok(mut g) = h.lock()
                {
                    for (k, v) in tbl.iter() {
                        if let Some(name) = val_as_string(k)
                            && let Value::Boolean(b) = v
                        {
                            g.set_render_flag(&name, b);
                        }
                    }
                }
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "setconstellationcolor",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped 0..=255 RGB channel values fit cleanly in u8"
                )]
                let r = val_as_f64(stack.get(1)).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped 0..=255 RGB channel values fit cleanly in u8"
                )]
                let g_ch = val_as_f64(stack.get(2)).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped 0..=255 RGB channel values fit cleanly in u8"
                )]
                let b = val_as_f64(stack.get(3)).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                let mut names = Vec::new();
                if let Value::Table(tbl) = stack.get(4) {
                    for (_, v) in tbl.iter() {
                        if let Some(s) = val_as_string(v) {
                            names.push(s.to_ascii_lowercase());
                        }
                    }
                }
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    for name in names {
                        g.constellation_colors.insert(name, [r, g_ch, b]);
                    }
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "loadfragment",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let kind = val_as_string(stack.get(1)).unwrap_or_default();
                let frag = val_as_string(stack.get(2)).unwrap_or_default();
                let ok = h
                    .lock()
                    .ok()
                    .is_some_and(|mut g| g.load_fragment(&kind, &frag));
                stack.replace(ctx, ok);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "verbosity",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                if let Some(lvl) = val_as_f64(stack.get(1)) {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "verbosity level clamped to 0..=3 fits in u8"
                    )]
                    let clamped = lvl.clamp(0.0, 3.0) as u8;
                    if let Ok(mut g) = h.lock() {
                        g.verbosity = clamped;
                    }
                    stack.clear();
                } else {
                    let cur = h.lock().ok().map_or(2_i64, |g| i64::from(g.verbosity));
                    stack.replace(ctx, cur);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "unmarkall",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut g) = h.lock() {
                    g.unmark_all();
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "dsos",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                stack.clear();
                let ids: Vec<u64> = h
                    .lock()
                    .ok()
                    .map(|g| {
                        g.objects
                            .iter()
                            .filter(|o| o.kind == ScriptObjectKind::DeepSky)
                            .map(|o| o.id)
                            .collect()
                    })
                    .unwrap_or_default();
                let cursor = Arc::new(Mutex::new(0_usize));
                let h_iter = Arc::clone(&h);
                let iter_fn = Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                    stack.clear();
                    let next_id = cursor.lock().ok().and_then(|mut idx| {
                        let id = ids.get(*idx).copied();
                        if id.is_some() {
                            *idx += 1;
                        }
                        id
                    });
                    if let Some(id) = next_id {
                        let obj = make_object_ud(ctx, id, Arc::clone(&h_iter))?;
                        stack.replace(ctx, obj);
                    } else {
                        stack.replace(ctx, Value::Nil);
                    }
                    Ok(CallbackReturn::Return)
                });
                stack.replace(ctx, iter_fn);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "getscreendimension",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let (w, ht) = h.lock().ok().map_or((1280_i64, 720_i64), |g| {
                    (
                        i64::from(g.screen_dimensions.0),
                        i64::from(g.screen_dimensions.1),
                    )
                });
                stack.replace(ctx, (w, ht));
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    celestia.set(
        ctx,
        "newvector",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let x = val_as_f64(stack.get(1)).unwrap_or(0.0);
            let y = val_as_f64(stack.get(2)).unwrap_or(0.0);
            let z = val_as_f64(stack.get(3)).unwrap_or(0.0);
            let v = make_vector_ud(ctx, DVec3::new(x, y, z))?;
            stack.replace(ctx, v);
            Ok(CallbackReturn::Return)
        }),
    )?;
    celestia.set(
        ctx,
        "newposition",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let x = val_as_f64(stack.get(1)).unwrap_or(0.0);
            let y = val_as_f64(stack.get(2)).unwrap_or(0.0);
            let z = val_as_f64(stack.get(3)).unwrap_or(0.0);
            let p = make_position_ud(ctx, UniversalCoord::from_km(DVec3::new(x, y, z)))?;
            stack.replace(ctx, p);
            Ok(CallbackReturn::Return)
        }),
    )?;
    celestia.set(
        ctx,
        "newrotation",
        Callback::from_fn(&ctx, |ctx, _, mut stack| {
            let w = val_as_f64(stack.get(1)).unwrap_or(1.0);
            let x = val_as_f64(stack.get(2)).unwrap_or(0.0);
            let y = val_as_f64(stack.get(3)).unwrap_or(0.0);
            let z = val_as_f64(stack.get(4)).unwrap_or(0.0);
            let r = make_rotation_ud(ctx, DQuat::from_xyzw(x, y, z, w))?;
            stack.replace(ctx, r);
            Ok(CallbackReturn::Return)
        }),
    )?;
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "newframe",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let sys_name = val_as_string(stack.get(1)).unwrap_or_default();
                let coord_sys = match sys_name.to_ascii_lowercase().as_str() {
                    "ecliptic" => CoordinateSystem::Ecliptic,
                    "equatorial" => CoordinateSystem::Equatorial,
                    "bodyfixed" => CoordinateSystem::BodyFixed,
                    "lock" | "phaselock" => CoordinateSystem::PhaseLock,
                    "chase" => CoordinateSystem::Chase,
                    _ => CoordinateSystem::Universal,
                };
                let ref_obj = match stack.get(2) {
                    Value::UserData(ud) => {
                        ud.downcast_static::<LuaObjectHandle>().ok().map(|o| o.0)
                    }
                    _ => None,
                };
                let target_obj = match stack.get(3) {
                    Value::UserData(ud) => {
                        ud.downcast_static::<LuaObjectHandle>().ok().map(|o| o.0)
                    }
                    _ => None,
                };
                let fr = make_frame_ud(
                    ctx,
                    LuaFrame {
                        coord_sys,
                        ref_obj,
                        target_obj,
                    },
                    Arc::clone(&h),
                )?;
                stack.replace(ctx, fr);
                Ok(CallbackReturn::Return)
            }),
        )?;
    }
    {
        let h = Arc::clone(&host);
        celestia.set(
            ctx,
            "newcategory",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let name = val_as_string(stack.get(1)).unwrap_or_default();
                let cid = h
                    .lock()
                    .ok()
                    .and_then(|mut g| g.create_category(&name, None));
                if let Some(id) = cid {
                    let cat = make_category_ud(ctx, id, Arc::clone(&h))?;
                    stack.replace(ctx, cat);
                } else {
                    stack.replace(ctx, Value::Nil);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    ctx.set_global("celestia", celestia)?;
    gl::install_celx_gl(ctx, host)?;
    Ok(())
}
