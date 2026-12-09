//! Comprehensive `.celx` Lua API and safe `celx_gl` coverage integration tests (`US-S10-03`, `US-S10-04`).

#![cfg(feature = "celx")]

use std::sync::{Arc, Mutex};

use alestia_script::{CelxRunner, SandboxLimits, ScriptHost};

fn run_script(code: &str) -> Result<ScriptHost, String> {
    let host = Arc::new(Mutex::new(ScriptHost::with_standard_universe()));
    let mut runner = CelxRunner::new(code, Arc::clone(&host), SandboxLimits::default())
        .map_err(|e| format!("compile failed: {e}"))?;
    let done = runner
        .run_to_completion(0.05, 64)
        .map_err(|e| format!("run failed: {e}"))?;
    if !done {
        return Err(String::from("celx script did not finish within budget"));
    }
    let guard = host
        .lock()
        .map_err(|_| String::from("host mutex poisoned"))?;
    Ok(guard.clone())
}

#[test]
fn celx_math_position_vector_rotation_frame_and_phase_bindings() -> Result<(), String> {
    let host = run_script(
        r#"
        local p1 = celestia:newposition(1000, 2000, 3000)
        local p2 = celestia:newposition(1300, 2400, 3000)
        local d = p1:distanceto(p2)
        assert(d > 499 and d < 501)

        local v = p1:vectorto(p2)
        assert(math.abs(v:getx() - 300) < 1e-3)
        assert(math.abs(v:gety() - 400) < 1e-3)
        assert(math.abs(v:getz()) < 1e-3)
        assert(v:length() > 499 and v:length() < 501)

        local p3 = p1:addvector(v)
        assert(p3:getx() ~= nil and p3:gety() ~= nil and p3:getz() ~= nil)
        assert(p3:distanceto(p2) < 1e-3)

        local va = celestia:newvector(1, 0, 0)
        local vb = celestia:newvector(0, 1, 0)
        local vn = v:normalize()
        assert(vn:length() > 0.99 and vn:length() < 1.01)
        assert(va:dot(vb) == 0)
        local vc = va:cross(vb)
        assert(vc:getz() == 1)
        local vsum = va:add(vb)
        local vsub = vsum:sub(va)
        assert(vsub:gety() == 1)

        local r1 = celestia:newrotation(1, 0, 0, 0)
        local r2 = celestia:newrotation(0.70710678, 0, 0, 0.70710678)
        assert(r1:real() > 0.99)
        local im = r1:imag()
        assert(im:getx() == 0 and im:gety() == 0 and im:getz() == 0)
        local tv = r1:transform(va)
        assert(tv:getx() > 0.99)
        local rs = r1:slerp(r2, 0.5)
        local rm = rs:mul(r1)
        assert(rm:real() > 0.5)

        local earth = celestia:find("Sol/Earth")
        local sol = celestia:find("Sol")
        local systems = {"universal", "ecliptic", "equatorial", "bodyfixed", "lock", "chase"}
        for i = 1, #systems do
            local fr = celestia:newframe(systems[i], earth, sol)
            assert(fr:getcoordinatesystem() ~= nil)
            local ref_obj = fr:getrefobject()
            local target_obj = fr:gettargetobject()
            assert(ref_obj ~= nil and target_obj ~= nil)
            local to_p = fr:to(p1)
            local back_p = fr:from(to_p)
            assert(back_p:getx() ~= nil)
        end

        local phases = earth:phases()
        if phases and phases[1] then
            local t0, t1 = phases[1]:timespan()
            assert(t0 ~= nil and t1 ~= nil)
            local of = phases[1]:orbitframe()
            local bf = phases[1]:bodyframe()
            assert(of:getcoordinatesystem() ~= nil)
            assert(bf:getcoordinatesystem() ~= nil)
        end
        celestia:flash("math_ok")
    "#,
    )?;
    assert_eq!(host.flash_messages, vec!["math_ok"]);
    Ok(())
}

#[test]
fn celx_observer_object_category_and_host_bindings() -> Result<(), String> {
    let host = run_script(
        r##"
        local ver = celestia:version()
        assert(ver ~= nil)
        celestia:print("hello-print", 2.0, -1, 1, 0, 0)
        celestia:pause(true)
        celestia:pause(false)
        local now = celestia:gettime()
        celestia:settime(now + 1.0)
        assert(celestia:gettime() >= now + 0.99)

        celestia:show("planets", "stars", "orbits", "galaxies")
        celestia:hide("orbits")
        local flags = celestia:getrenderflags()
        assert(flags ~= nil)
        celestia:setrenderflags({ planets = true, orbits = false })
        celestia:setconstellationcolor(120, 180, 255)
        local sw, sh = celestia:getscreendimension()
        assert(sw > 0 and sh > 0)

        local earth = celestia:find("Sol/Earth")
        local sol = celestia:find("Sol")
        celestia:select(earth)
        local sel = celestia:getselection()
        assert(sel:name() == "Earth")
        assert(earth:type() ~= nil)
        assert(earth:absmag() ~= nil)
        assert(earth:radius() > 6000)
        local ep = earth:getposition()
        assert(ep:getx() ~= nil)
        earth:setatmosphere({ height = 65, lower = { 0.3, 0.5, 0.9 } })
        earth:mark("#00ff00", "diamond", 10, 0.8, "E")
        earth:unmark()
        earth:mark("#ff0000", "circle", 8, 1.0, "E2")
        celestia:unmarkall()

        local cat = celestia:newcategory("Favorites")
        assert(cat:getname() == "Favorites")
        cat:addobject(earth)
        cat:removeobject(earth)

        local obs = celestia:getobserver()
        obs:setposition(ep)
        local op = obs:getposition()
        assert(op:getx() ~= nil)
        local orient = celestia:newrotation(1, 0, 0, 0)
        obs:setorientation(orient)
        local oq = obs:getorientation()
        assert(oq:real() > 0.99)
        obs:follow(earth)
        obs:synchronous(earth)
        obs:chase(earth)
        obs:lock(earth)
        obs["goto"](obs, earth, 0.0)
        obs:gotodistance(earth, 25000, 0.0)
        obs:gotolonglat(earth, 0.5, 0.25, 20000, 0.0)
        obs:center(sol, 0.0)
        obs:setfov(0.75)
        assert(obs:getfov() > 0.74 and obs:getfov() < 0.76)
        local fr = celestia:newframe("ecliptic", earth, sol)
        obs:setframe(fr)
        assert(obs:getframe():getcoordinatesystem() == "ecliptic")
        obs:setsurface("limit_of_knowledge")
        celestia:flash("host_ok")
    "##,
    )?;
    assert_eq!(host.flash_messages, vec!["host_ok"]);
    Ok(())
}

#[test]
fn celx_gl_all_primitives_transforms_and_state_bindings() -> Result<(), String> {
    let host = run_script(
        r"
        gl.MatrixMode(gl.PROJECTION)
        gl.LoadIdentity()
        gl.Ortho(0, 800, 0, 600)
        gl.MatrixMode(gl.MODELVIEW)
        gl.LoadIdentity()
        gl.Enable(gl.BLEND)
        gl.BlendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA)
        gl.Disable(gl.TEXTURE_2D)
        gl.PointSize(4.0)
        gl.LineWidth(2.0)
        gl.Color(0.5, 0.75, 1.0, 0.9)

        gl.PushMatrix()
        gl.Translate(10, 20, 0)
        gl.Rotate(45, 0, 0, 1)
        gl.Scale(2, 2, 1)

        gl.Begin(gl.POINTS)
            gl.Vertex(1, 2)
        gl.End()

        gl.Begin(gl.LINE_STRIP)
            gl.Vertex(0, 0)
            gl.Vertex(10, 0)
            gl.Vertex(10, 10)
        gl.End()

        gl.Begin(gl.LINE_LOOP)
            gl.Vertex(0, 0)
            gl.Vertex(5, 0)
            gl.Vertex(5, 5)
        gl.End()

        gl.Begin(gl.TRIANGLES)
            gl.Vertex(0, 0)
            gl.Vertex(10, 0)
            gl.Vertex(0, 10)
        gl.End()

        gl.Begin(gl.TRIANGLE_STRIP)
            gl.Vertex(0, 0)
            gl.Vertex(10, 0)
            gl.Vertex(0, 10)
            gl.Vertex(10, 10)
        gl.End()

        gl.Begin(gl.TRIANGLE_FAN)
            gl.Vertex(0, 0)
            gl.Vertex(10, 0)
            gl.Vertex(10, 10)
            gl.Vertex(0, 10)
        gl.End()

        gl.PopMatrix()
    ",
    )?;
    assert!(host.gl_state.commands.len() >= 10);
    Ok(())
}
