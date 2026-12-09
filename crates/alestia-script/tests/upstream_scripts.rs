//! Automated integration tests executing all 20 upstream Celestia `test/scripts/*.cel*`
//! scenarios, `scripts/mark-lg.celx`, `celx_gl` overlays, and sandbox guards
//! (`US-S10-01`..`US-S10-04`, `FR-039`..`FR-041`).

#[cfg(feature = "celx")]
use std::sync::{Arc, Mutex};

#[cfg(feature = "celx")]
use alestia_script::{CelxError, CelxRunner, SandboxLimits, ScriptOverlayCommand};
use alestia_script::{LegacyScriptRunner, ScriptHost};

fn run_cel(source: &str) -> Result<ScriptHost, String> {
    let mut host = ScriptHost::with_standard_universe();
    let mut runner = LegacyScriptRunner::from_source(source).map_err(|errs| format!("{errs:?}"))?;
    let done = runner.run_to_completion(&mut host, 0.5, 500);
    if !done {
        return Err(String::from(
            "legacy .cel script did not finish within budget",
        ));
    }
    Ok(host)
}

#[cfg(feature = "celx")]
fn run_celx(source: &str) -> Result<ScriptHost, String> {
    let host = Arc::new(Mutex::new(ScriptHost::with_standard_universe()));
    let mut runner = CelxRunner::new(source, Arc::clone(&host), SandboxLimits::default())
        .map_err(|e| e.to_string())?;
    let done = runner
        .run_to_completion(0.5, 500)
        .map_err(|e| e.to_string())?;
    if !done {
        return Err(String::from(".celx script did not finish within budget"));
    }
    let snapshot = host.lock().map_err(|e| e.to_string())?.clone();
    Ok(snapshot)
}

// ============================================================================
// All 8 upstream .cel test scripts (test/scripts/*.cel)
// ============================================================================

#[test]
fn upstream_cel_goto() -> Result<(), String> {
    let script = r#"{
        timerate { rate 0.0 }
        time { jd 2451545 }
        select { object "Sol/Mars" }
        goto {}
        wait { duration 5.0 }
        select { object "Sol/Mars" }
        goto { up [ 0.5 0.5 0.5 ] }
        wait { duration 5.0 }
        select { object "Sol/Earth" }
        gotolonglat { up [ 0.5 0.5 0.5 ] longitude 52.357715 latitude 30.983344 }
    }"#;
    let host = run_cel(script)?;
    assert_eq!(
        host.selected_object().map(|o| o.path.as_str()),
        Some("Sol/Earth")
    );
    assert!((host.simulation.time_jd() - 2_451_545.0).abs() < 1.0e-6);
    Ok(())
}

#[test]
fn upstream_cel_gotoloc() -> Result<(), String> {
    let script = r#"{
        timerate  { rate 0.0 }
        time      { jd 2451545 }
        select    { object "Sol/Mars" }
        center    { }
        follow    { }
        gotoloc   { time 2
                    position [0 106378.1 0]
                    xrot 90
                    yrot 0
                    zrot 0 }
        wait      { duration 5 }
        gotoloc   { time 2
                    x "wJjebddBM3XLDA"
                    y "Z2/b0Q34Pw"
                    z "GShiyVOKuxUI"
                    ow 0.954531
                    ox 0.112769
                    oy -0.272262
                    oz -0.045019 }
    }"#;
    let host = run_cel(script)?;
    assert_eq!(
        host.selected_object().map(|o| o.path.as_str()),
        Some("Sol/Mars")
    );
    Ok(())
}

#[test]
fn upstream_cel_loadfragment() -> Result<(), String> {
    let script = r#"{
        loadfragment { type "ssc" fragment "Modify \"433 Eros:Eros:1898 DQ\" \"Sol\" {UniformRotation {Period 0.01}}" }
    }"#;
    let host = run_cel(script)?;
    assert_eq!(host.loaded_fragments.len(), 1);
    assert_eq!(host.loaded_fragments[0].0, "ssc");
    assert!(host.loaded_fragments[0].1.contains("433 Eros"));
    Ok(())
}

#[test]
fn upstream_cel_move() -> Result<(), String> {
    let script = r#"{
        timerate { rate 0.0 }
        time { jd 2451545 }
        select { object "Sol/Mars" }
        move { duration 5.0 velocity [543 -543 123] }
    }"#;
    let before = ScriptHost::with_standard_universe()
        .simulation
        .observer()
        .position();
    let host = run_cel(script)?;
    let moved_km = host.simulation.observer().position().distance_km(before);
    let expected_km = (543.0_f64.powi(2) + 543.0_f64.powi(2) + 123.0_f64.powi(2)).sqrt() * 5.0;
    assert!((moved_km - expected_km).abs() < 1.0);
    Ok(())
}

#[test]
fn upstream_cel_orbit() -> Result<(), String> {
    let script = r#"{
        timerate { rate 0.0 }
        time { jd 2451545 }
        select { object "Sol/Mars" }
        goto { }
        orbit { axis [0.5 -0.5 0.5] rate 5 duration 10 }
    }"#;
    let host = run_cel(script)?;
    assert_eq!(
        host.selected_object().map(|o| o.path.as_str()),
        Some("Sol/Mars")
    );
    Ok(())
}

#[test]
fn upstream_cel_setorientation() -> Result<(), String> {
    let script = r#"{
        timerate { rate 0.0 }
        time { jd 2451545 }
        select { object "Sol/Earth" }
        setorientation {
            ow 0.090610
            ox -0.494683
            oy 0.860207
            oz -0.084397
        }
        wait { duration 5.0 }
        setorientation {
            angle 10.0
            axis [0.5 -0.5 0.5]
        }
    }"#;
    let host = run_cel(script)?;
    let q = host.simulation.observer().orientation();
    assert!((q.length() - 1.0).abs() < 1.0e-6);
    Ok(())
}

#[test]
fn upstream_cel_verbosity() -> Result<(), String> {
    let script = r#"{
        select { object "Sol/Mars" }
        follow {}
        gotolonglat { time 5 longitude 0 latitude 0 distance 5.5 }
        wait { duration 5 }
        wait { duration 2 }
        verbosity { level 0 }
        wait { duration 6 }
        verbosity { level 1 }
        wait { duration 4 }
        verbosity { level 2 }
        wait { duration 4 }
        verbosity { level 3 }
        wait { duration 4 }
        verbosity { level 2 }
        print { origin "bottomleft" row -5 column 2 duration 5 text "End of script (default information display mode is set)..." }
        wait { duration 5 }
    }"#;
    let host = run_cel(script)?;
    assert_eq!(host.verbosity, 2);
    assert_eq!(host.printed_messages.len(), 1);
    assert!(host.printed_messages[0].text.contains("End of script"));
    Ok(())
}

#[test]
fn upstream_cel_windowborder() -> Result<(), String> {
    let script = r#"{
        splitview { }
        wait { duration 2 }
        print { origin "bottomleft" row -5 column 2 duration 5 text "Hiding frames..." }
        setwindowbordersvisible { visible false }
        wait { duration 5 }
        print { origin "bottomleft" row -5 column 2 duration 5 text "Showing frames..." }
        setwindowbordersvisible { }
        wait { duration 5 }
        deleteview { }
    }"#;
    let host = run_cel(script)?;
    assert!(host.window_borders_visible);
    assert_eq!(host.view_count, 1);
    assert_eq!(host.printed_messages.len(), 2);
    Ok(())
}

// ============================================================================
// All 12 upstream .celx test scripts (test/scripts/*.celx)
// ============================================================================

#[cfg(feature = "celx")]
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "sequentially executes all 12 upstream Celestia .celx test scripts"
)]
fn upstream_celx_all_12_scripts_pass() -> Result<(), String> {
    // 1. StarColorGet.celx
    let h1 = run_celx(
        r#"
        s = celestia:getstarcolor()
        celestia:flash("Star Color = " .. s)
    "#,
    )?;
    assert_eq!(h1.flash_messages, vec!["Star Color = classic"]);

    // 2. StarColorSet_False.celx
    let h2 = run_celx(r#"celestia:setstarcolor("false")"#)?;
    assert_eq!(h2.star_color, "false");

    // 3. StarColorSet_True.celx
    let h3 = run_celx(r#"celestia:setstarcolor("true")"#)?;
    assert_eq!(h3.star_color, "true");

    // 4. absmag.celx
    let h4 = run_celx(
        r#"
        s = celestia:getselection()
        celestia:flash("abs magnitude = " .. s:absmag())
    "#,
    )?;
    assert!(h4.flash_messages[0].starts_with("abs magnitude = "));

    // 5. atmosphere.celx
    let h5 = run_celx(
        r#"
        sel = celestia:find("Sol/Earth")
        t = {}
        t.height = 950
        t.miescaleheight = 130
        t.rayleigh = { 0.00125, 0.00176, 0.00274 }
        t.absorption = { 0.0001, 0.0005, 0.001 }
        t.mieasymmetry = 0
        t.mie = 0
        sel:setatmosphere(t)
    "#,
    )?;
    let earth_atmo = h5
        .find_object("Sol/Earth")
        .and_then(|o| o.atmosphere.as_ref())
        .ok_or("earth atmosphere missing")?;
    assert!((earth_atmo.height_km - 950.0).abs() < 1.0e-3);
    assert_eq!(earth_atmo.mie_scale_height_km, Some(130.0));

    // 6. constellation_color.celx
    let h6 = run_celx(r#"celestia:setconstellationcolor(127, 34, 47, {"scorpius"})"#)?;
    assert_eq!(
        h6.constellation_colors.get("scorpius"),
        Some(&[127, 34, 47])
    );

    // 7. distanceto.celx
    let h7 = run_celx(
        r#"
        s = celestia:getselection()
        p0 = s:getposition()
        p1 = celestia:getobserver():getposition()
        km = p0:distanceto(p1)
        celestia:flash("distance to selection = " .. km .. " km")
    "#,
    )?;
    assert!(h7.flash_messages[0].contains("distance to selection = "));
    let km_str = h7.flash_messages[0]
        .strip_prefix("distance to selection = ")
        .and_then(|s| s.strip_suffix(" km"))
        .ok_or("unexpected distanceto flash format")?;
    let km_val: f64 = km_str
        .parse()
        .map_err(|e: std::num::ParseFloatError| e.to_string())?;
    assert!((km_val - 100_000.0).abs() < 1.0e-3);

    // 8. loadfragment.celx
    let h8 = run_celx(
        r#"
        ssc = [[
Modify "433 Eros:Eros:1898 DQ" "Sol"
{
    UniformRotation
    {
        Period 0.01
    }
}
]]
        if (celestia:loadfragment("ssc", ssc)) then
            print("okay")
        else
            print("not okay")
        end
    "#,
    )?;
    assert_eq!(h8.log_output, vec!["okay"]);
    assert_eq!(h8.loaded_fragments.len(), 1);

    // 9. pause.celx
    let h9 = run_celx(
        r#"
        celestia:print("Toggle pause state", 2, -1, -1, 3, 5 )
        celestia:pause()
        wait(2)
        celestia:print("Toggle pause state", 2, -1, -1, 3, 5 )
        celestia:pause()
        wait(2)
        celestia:print("Pause", 2, -1, -1, 3, 5 )
        celestia:pause(true)
        wait(2)
        celestia:print("Resume", 2, -1, -1, 3, 5 )
        celestia:pause(false)
        wait(2)
        celestia:print("Toggle pause state", 2, -1, -1, 3, 5 )
        celestia:pause()
        wait(2)
        celestia:print("Resume", 2, -1, -1, 3, 5 )
        celestia:pause(false)
        wait(2)
    "#,
    )?;
    assert!(!h9.simulation.is_paused());
    assert_eq!(h9.printed_messages.len(), 6);

    // 10. planet_rings.celx
    let h10 = run_celx(
        r#"
        celestia:hide("planetrings")
        wait(5)
        celestia:show("planetrings")
    "#,
    )?;
    assert!(h10.render_flag("planetrings"));

    // 11. verbosity.celx
    let h11 = run_celx(
        r#"
        actual_renderflags = celestia:getrenderflags()
        sel0 = celestia:getselection()
        obs = celestia:getobserver()
        actual_obspos = obs:getposition()
        sel = celestia:find("Sol/Mars")
        celestia:select(sel)
        obs:follow(sel)
        obs:gotolonglat(sel, 0, 0, 2e4, 5)
        wait(5)
        celestia:verbosity(0)
        wait(4)
        celestia:verbosity(1)
        wait(4)
        celestia:verbosity(2)
        wait(4)
        celestia:verbosity(3)
        wait(4)
        celestia:setrenderflags(actual_renderflags)
        obs:setposition(actual_obspos)
        celestia:select(sel0)
        obs:center(sel0, 3.0)
        wait(3.0)
        obs:follow(sel0)
        celestia:verbosity(2)
        celestia:print("End of script (default information display mode is set)...", 5.0, -1, -1, 3, 5)
        wait(5)
    "#,
    )?;
    assert_eq!(h11.verbosity, 2);
    assert_eq!(
        h11.selected_object().map(|o| o.path.as_str()),
        Some("Sol/Earth")
    );
    assert_eq!(h11.printed_messages.len(), 1);

    // 12. version.celx
    let h12 = run_celx(
        r#"
        print(_VERSION)
        print(_RELEASE)
        print(_LUAJIT_VERSION)
        if type(celestia['version']) == 'function' then
          print(celestia:version())
        else
          print("No celestia:version defined")
        end
    "#,
    )?;
    assert_eq!(h12.log_output.len(), 4);
    assert!(h12.log_output[3].contains("Alestia"));
    Ok(())
}

#[cfg(feature = "celx")]
#[test]
fn upstream_mark_lg_and_celx_gl_overlay_and_sandbox_guards() -> Result<(), String> {
    // 1. Upstream mark-lg.celx Local Group marking workflow
    let h_lg = run_celx(
        r#"
        local big = { "Milky Way", "M 31", "M 33" }
        celestia:unmarkall()
        celestia:setrenderflags { markers = true }
        for dso in celestia:dsos() do
            for _, v in ipairs(big) do
                if dso:name() == v then
                    dso:mark("green", "disk", 10, 1)
                end
            end
        end
        wait(0)
    "#,
    )?;
    assert!(h_lg.render_flag("markers"));
    assert!(
        h_lg.find_object("M 31")
            .and_then(|o| o.marker.as_ref())
            .is_some()
    );
    assert!(
        h_lg.find_object("M 33")
            .and_then(|o| o.marker.as_ref())
            .is_some()
    );

    // 2. Safe celx_gl 2D overlay drawing (FR-041, US-S10-04)
    let h_gl = run_celx(
        r"
        gl.Ortho(0, 1280, 0, 720)
        gl.PushMatrix()
        gl.Translate(100, 50)
        gl.Color(0.2, 0.8, 1.0, 0.9)
        gl.LineWidth(2.5)
        gl.Begin(gl.LINES)
            gl.Vertex(0, 0)
            gl.Vertex(50, 25)
        gl.End()
        gl.Begin(gl.QUADS)
            gl.Vertex(0, 0)
            gl.Vertex(10, 0)
            gl.Vertex(10, 10)
            gl.Vertex(0, 10)
        gl.End()
        gl.PopMatrix()
    ",
    )?;
    // 1 Ortho + 1 Line + 2 Triangles (from Quad) = 4 safe overlay commands.
    assert_eq!(h_gl.gl_state.commands.len(), 4);
    assert!(matches!(
        h_gl.gl_state.commands[0],
        ScriptOverlayCommand::Ortho { .. }
    ));
    assert!(matches!(
        h_gl.gl_state.commands[1],
        ScriptOverlayCommand::Line { .. }
    ));

    // 3. Core Celx math/frame/phase/category types
    let h_types = run_celx(
        r#"
        v1 = celestia:newvector(3, 4, 0)
        v2 = celestia:newvector(0, 0, 5)
        v3 = v1:add(v2)
        assert(math.abs(v3:getz() - 5) < 1e-6)
        assert(math.abs(v1:length() - 5) < 1e-6)
        r = celestia:newrotation(1, 0, 0, 0)
        assert(math.abs(r:real() - 1) < 1e-6)
        earth = celestia:find("Sol/Earth")
        f = celestia:newframe("ecliptic", earth)
        assert(f:getcoordinatesystem() == "ecliptic")
        phases = earth:phases()
        assert(#phases == 1)
        cat = celestia:newcategory("Favorites")
        assert(cat:getname() == "Favorites")
        assert(cat:addobject(earth))
        assert(io == nil and os == nil)
    "#,
    )?;
    assert_eq!(h_types.categories.active().len(), 1);

    // 4. Sandbox fuel limit terminates infinite loops cleanly without hanging or panicking
    let host = Arc::new(Mutex::new(ScriptHost::with_standard_universe()));
    let tight = SandboxLimits {
        max_memory_bytes: 8 * 1024 * 1024,
        max_fuel_per_tick: 1_000,
        max_total_fuel: 5_000,
    };
    let mut runaway =
        CelxRunner::new("while true do end", host, tight).map_err(|e| e.to_string())?;
    let res = runaway.run_to_completion(0.1, 100);
    assert!(matches!(res, Err(CelxError::SandboxLimitExceeded(_))));
    Ok(())
}
