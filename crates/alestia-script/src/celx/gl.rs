//! Safe `celx_gl` 2D overlay drawing bindings for `.celx` Lua scripts (`FR-041`, `US-S10-04`).
//!
//! Exposes standard Celestia `gl.*` drawing primitives (`Begin`, `End`, `Vertex`, `Color`,
//! `LineWidth`, `PointSize`, `MatrixMode`, `LoadIdentity`, `PushMatrix`, `PopMatrix`,
//! `Translate`, `Rotate`, `Scale`, `Ortho`, `Enable`, `Disable`, `BlendFunc`) backed by
//! [`crate::host::SafeGlState`] with zero raw OpenGL calls or `unsafe` pointers.

use std::sync::{Arc, Mutex};

use glam::{Mat4, Vec3, Vec4};
use piccolo::{Callback, CallbackReturn, Context, Table, Value};

use crate::host::{ScriptHost, ScriptOverlayCommand};

/// Install the safe `gl` global table into `ctx` backed by `host`.
///
/// # Errors
/// Returns a `piccolo::Error` if table registration fails.
#[expect(
    clippy::too_many_lines,
    reason = "registers all cohesive celx_gl 2D overlay bindings in one initialization pass"
)]
pub fn install_celx_gl<'gc>(
    ctx: Context<'gc>,
    host: &Arc<Mutex<ScriptHost>>,
) -> Result<(), piccolo::Error<'gc>> {
    let gl = Table::new(&ctx);

    // OpenGL-compatible symbolic constants (mapped safely to SafeGlState).
    let constants: &[(&str, i64)] = &[
        ("POINTS", 0),
        ("LINES", 1),
        ("LINE_LOOP", 2),
        ("LINE_STRIP", 3),
        ("TRIANGLES", 4),
        ("TRIANGLE_STRIP", 5),
        ("TRIANGLE_FAN", 6),
        ("QUADS", 7),
        ("PROJECTION", 0x1701),
        ("MODELVIEW", 0x1700),
        ("BLEND", 0x0BE2),
        ("TEXTURE_2D", 0x0DE1),
        ("LINE_SMOOTH", 0x0B20),
        ("SRC_ALPHA", 0x0302),
        ("ONE_MINUS_SRC_ALPHA", 0x0303),
        ("ONE", 1),
        ("ZERO", 0),
    ];
    for &(name, val) in constants {
        gl.set(ctx, name, val)?;
    }

    // gl.Begin(mode)
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Begin",
            Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                let mode: i64 = stack.consume(ctx)?;
                if let Ok(mut guard) = h.lock()
                    && let Ok(prim) = u32::try_from(mode)
                {
                    guard.gl_state.active_primitive = Some(prim);
                    guard.gl_state.pending_vertices.clear();
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.End()
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "End",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.flush_primitive();
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Vertex(x, y [, z])
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Vertex",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let x = val_as_f32(stack.get(0)).unwrap_or(0.0);
                let y = val_as_f32(stack.get(1)).unwrap_or(0.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.push_vertex(x, y);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Color(r, g, b [, a])
    {
        let host_ref = Arc::clone(host);
        gl.set(
            ctx,
            "Color",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let red = val_as_f32(stack.get(0)).unwrap_or(1.0);
                let green = val_as_f32(stack.get(1)).unwrap_or(1.0);
                let blue = val_as_f32(stack.get(2)).unwrap_or(1.0);
                let alpha = val_as_f32(stack.get(3)).unwrap_or(1.0);
                stack.clear();
                if let Ok(mut guard) = host_ref.lock() {
                    guard.gl_state.current_color = Vec4::new(red, green, blue, alpha);
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.LineWidth(width)
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "LineWidth",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let width = val_as_f32(stack.get(0)).unwrap_or(1.0).clamp(0.5, 64.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.line_width = width;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.PointSize(size)
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "PointSize",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let size = val_as_f32(stack.get(0)).unwrap_or(1.0).clamp(0.5, 128.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.point_size = size;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.LoadIdentity()
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "LoadIdentity",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.current_matrix = Mat4::IDENTITY;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.PushMatrix()
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "PushMatrix",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    let cur = guard.gl_state.current_matrix;
                    // Bounded stack depth prevents malicious scripts from OOMing the host.
                    if guard.gl_state.matrix_stack.len() < 64 {
                        guard.gl_state.matrix_stack.push(cur);
                    }
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.PopMatrix()
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "PopMatrix",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                stack.clear();
                if let Ok(mut guard) = h.lock()
                    && let Some(prev) = guard.gl_state.matrix_stack.pop()
                {
                    guard.gl_state.current_matrix = prev;
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Translate(x, y [, z])
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Translate",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let x = val_as_f32(stack.get(0)).unwrap_or(0.0);
                let y = val_as_f32(stack.get(1)).unwrap_or(0.0);
                let z = val_as_f32(stack.get(2)).unwrap_or(0.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.current_matrix *= Mat4::from_translation(Vec3::new(x, y, z));
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Rotate(angle_deg, x, y, z)
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Rotate",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let angle_deg = val_as_f32(stack.get(0)).unwrap_or(0.0);
                let ax = val_as_f32(stack.get(1)).unwrap_or(0.0);
                let ay = val_as_f32(stack.get(2)).unwrap_or(0.0);
                let az = val_as_f32(stack.get(3)).unwrap_or(1.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    let axis = Vec3::new(ax, ay, az).try_normalize().unwrap_or(Vec3::Z);
                    guard.gl_state.current_matrix *=
                        Mat4::from_axis_angle(axis, angle_deg.to_radians());
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Scale(x, y [, z])
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Scale",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let sx = val_as_f32(stack.get(0)).unwrap_or(1.0);
                let sy = val_as_f32(stack.get(1)).unwrap_or(1.0);
                let sz = val_as_f32(stack.get(2)).unwrap_or(1.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.current_matrix *= Mat4::from_scale(Vec3::new(sx, sy, sz));
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // gl.Ortho(left, right, bottom, top [, near, far])
    {
        let h = Arc::clone(host);
        gl.set(
            ctx,
            "Ortho",
            Callback::from_fn(&ctx, move |_, _, mut stack| {
                let left = val_as_f32(stack.get(0)).unwrap_or(0.0);
                let right = val_as_f32(stack.get(1)).unwrap_or(1.0);
                let bottom = val_as_f32(stack.get(2)).unwrap_or(0.0);
                let top = val_as_f32(stack.get(3)).unwrap_or(1.0);
                stack.clear();
                if let Ok(mut guard) = h.lock() {
                    guard.gl_state.commands.push(ScriptOverlayCommand::Ortho {
                        left,
                        right,
                        bottom,
                        top,
                    });
                }
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    // Safe no-op state toggles (MatrixMode, Enable, Disable, BlendFunc, TexCoord).
    for noop_name in ["MatrixMode", "Enable", "Disable", "BlendFunc", "TexCoord"] {
        gl.set(
            ctx,
            noop_name,
            Callback::from_fn(&ctx, |_, _, mut stack| {
                stack.clear();
                Ok(CallbackReturn::Return)
            }),
        )?;
    }

    ctx.set_global("gl", gl)?;
    Ok(())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "Lua numeric coordinates map to f32 2D overlay space"
)]
fn val_as_f32(val: Value<'_>) -> Option<f32> {
    match val {
        Value::Number(n) => Some(n as f32),
        Value::Integer(i) => Some(i as f32),
        _ => None,
    }
}
