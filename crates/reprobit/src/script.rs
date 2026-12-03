//! The Lua host add-ons run in, as Blender's add-ons run in Python: Rust
//! decodes, rebuilds and certifies, and a script only proposes. A script runs
//! on Lua 5.4, or on Luau in a build with the `luau` feature, without `io`,
//! `os`, `debug`, `package`, file loaders, bytecode or coroutines, and each
//! call stops on an instruction budget, a memory limit and a timeout.
//!
//! A call runs in a Lua thread whose hook yields once a limit is reached.
//! `pcall` catches errors but not yields, so a script cannot swallow its own
//! stop; that is also why coroutines stay out, since a script's own
//! coroutine would receive the yield.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::thread::ThreadStatus;
use mlua::{FromLua, Function, IntoLuaMulti, Lua, LuaOptions, LuaSerdeExt, StdLib, Value, VmState};

use crate::limits::Stop;

pub(crate) mod api;
#[cfg(test)]
pub(crate) mod fixtures;

/// What one call may spend.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// Most Lua VM instructions; under Luau, most interrupts (calls and loop turns).
    pub(crate) instructions: u64,
    /// Most bytes the Lua state holds.
    pub(crate) memory: usize,
    /// Longest wall-clock time.
    pub(crate) timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            instructions: 200_000_000,
            memory: 256 << 20,
            timeout: Duration::from_secs(30),
        }
    }
}

/// How a call ended without a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Halt {
    /// It reached a limit: `budget`, `memory` or `timeout`.
    Stopped(Stop),
    /// The script failed, with Lua's message.
    Failed(String),
}

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped(stop) => write!(
                f,
                "the add-on stopped at its {} limit",
                serde_json::to_value(stop)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_default()
            ),
            Self::Failed(message) => write!(f, "the add-on failed: {message}"),
        }
    }
}

impl std::error::Error for Halt {}

impl From<mlua::Error> for Halt {
    fn from(error: mlua::Error) -> Self {
        match error {
            mlua::Error::MemoryError(_) => Self::Stopped(Stop::Memory),
            error => Self::Failed(error.to_string()),
        }
    }
}

/// How many instructions pass between two checks of the limits.
#[cfg(not(feature = "luau"))]
const STRIDE: u32 = 1000;

/// A call's spending against its [`Limits`].
#[derive(Debug)]
struct Meter {
    limits: Cell<Limits>,
    started: Cell<Instant>,
    used: Cell<u64>,
    stop: Cell<Option<Stop>>,
}

impl Meter {
    /// Counts `step` more instructions and yields once a limit is reached.
    fn tick(&self, step: u64) -> VmState {
        if self.stop.get().is_some() {
            return VmState::Yield;
        }
        self.used.set(self.used.get().saturating_add(step));
        let limits = self.limits.get();
        let stop = if self.used.get() > limits.instructions {
            Some(Stop::Budget)
        } else if self.started.get().elapsed() > limits.timeout {
            Some(Stop::Timeout)
        } else {
            None
        };
        self.stop.set(stop);
        if stop.is_some() {
            VmState::Yield
        } else {
            VmState::Continue
        }
    }
}

/// One loaded add-on script.
#[derive(Debug)]
pub(crate) struct Script {
    lua: Lua,
    meter: Rc<Meter>,
}

/// Globals the base library defines that reach files or load code.
const REMOVED: [&str; 5] = ["load", "loadstring", "loadfile", "dofile", "require"];

impl Script {
    /// Runs `source`, named `name` in messages, under `limits`.
    pub(crate) fn load(source: &[u8], name: &str, limits: Limits) -> Result<Self, Halt> {
        let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
        let lua = Lua::new_with(libs, LuaOptions::default())?;
        let globals = lua.globals();
        for global in REMOVED {
            globals.raw_remove(global)?;
        }
        let string: mlua::Table = globals.get("string")?;
        string.raw_remove("dump")?;
        api::install(&lua)?;
        let meter = Rc::new(Meter {
            limits: Cell::new(limits),
            started: Cell::new(Instant::now()),
            used: Cell::new(0),
            stop: Cell::new(None),
        });
        #[cfg(feature = "luau")]
        {
            let meter = Rc::clone(&meter);
            lua.set_interrupt(move |_| Ok(meter.tick(1)));
        }
        let chunk = lua
            .load(source)
            .set_name(format!("@{name}"))
            .set_mode(ChunkMode::Text)
            .into_function()?;
        let script = Self { lua, meter };
        script.run(chunk, ())?;
        Ok(script)
    }

    /// Replaces the limits later calls run under, as a lead raises them.
    pub(crate) fn set_limits(&self, limits: Limits) {
        self.meter.limits.set(limits);
    }

    /// Calls the global function `name` with `args` and returns its result as JSON.
    pub(crate) fn call(
        &self,
        name: &str,
        args: impl IntoLuaMulti,
    ) -> Result<serde_json::Value, Halt> {
        let value = self.run(self.function(name)?, args)?;
        Ok(self.lua.from_value(value)?)
    }

    /// Calls the global function `name` with `args` and reads its result as `T`, so the
    /// host takes only the parts of a returned table it asks for.
    pub(crate) fn call_as<T: FromLua>(
        &self,
        name: &str,
        args: impl IntoLuaMulti,
    ) -> Result<T, Halt> {
        let value = self.run(self.function(name)?, args)?;
        Ok(T::from_lua(value, &self.lua)?)
    }

    fn function(&self, name: &str) -> Result<Function, Halt> {
        self.lua
            .globals()
            .get(name)
            .map_err(|_| Halt::Failed(format!("the add-on defines no function `{name}`")))
    }

    /// Runs `function` in a fresh thread whose hook stops it on a limit.
    fn run(&self, function: Function, args: impl IntoLuaMulti) -> Result<Value, Halt> {
        let limits = self.meter.limits.get();
        self.meter.started.set(Instant::now());
        self.meter.used.set(0);
        self.meter.stop.set(None);
        self.lua.set_memory_limit(limits.memory)?;
        let thread = self.lua.create_thread(function)?;
        #[cfg(not(feature = "luau"))]
        {
            let meter = Rc::clone(&self.meter);
            thread.set_hook(
                mlua::HookTriggers::new().every_nth_instruction(STRIDE),
                move |_, _| Ok(meter.tick(u64::from(STRIDE))),
            )?;
        }
        let value = thread.resume::<Value>(args);
        if let Some(stop) = self.meter.stop.get() {
            return Err(Halt::Stopped(stop));
        }
        let value = value?;
        if thread.status() == ThreadStatus::Resumable {
            return Err(Halt::Failed("the add-on yielded".to_owned()));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests;
